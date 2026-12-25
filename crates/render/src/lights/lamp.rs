//! Single lights: points on them, and how densely those are chosen.

use super::tree::{narrowness, Glow};
use em_base::simd::columns8;
use em_base::{Fx8, V3x8, LANES, V3};
use em_scene::{Light, LightShape};
use std::f32::consts::{PI, TAU};

/// The ways from eight places to a point on a light each.
pub struct Aims {
    pub d: V3x8,
    /// Distance; infinite for the sun.
    pub dist: Fx8,
    pub radiance: V3x8,
    /// Density of such points over solid angle; zero where the light does not
    /// shine this way.
    pub pdf: Fx8,
}

/// What it takes to aim at a light, in rows that load in one go.
///
/// A flat light is a panel or a disc: points on it lie at `c + u x + v y`,
/// with `x` and `y` from -1 to 1 or on the unit disc, and its radiance falls
/// off as `middle - edge (x^2 + y^2)`. Of a round light only the cone matters
/// that it fills, from here for a ball at `c`, from everywhere for the sun in
/// the direction `c`.
#[repr(align(32))]
pub struct Target([[f32; 8]; 3]);

impl Target {
    pub fn new(l: &Light) -> Target {
        let flat = |c: V3, u: V3, v: V3, n: V3, area: f32, disc: f32| {
            let middle = l.profile(0.0, 0.0);
            let edge = middle - l.profile(1.0, 0.0);
            Target([
                [c.x, c.y, c.z, area, n.x, n.y, n.z, narrowness(l.focus)],
                [u.x, u.y, u.z, middle, v.x, v.y, v.z, edge],
                [l.emit.x, l.emit.y, l.emit.z, disc, 0.0, 0.0, 0.0, 0.0],
            ])
        };
        let round = |c: V3, r2: f32, near: f32| {
            Target([[c.x, c.y, c.z, 0.0, 0.0, 0.0, 0.0, 0.0], [0.0; 8], [l.emit.x, l.emit.y, l.emit.z, 1.0, r2, near, 0.0, 0.0]])
        };
        match l.shape {
            LightShape::Rect { c, u, v } => flat(c, u, v, u.cross(v).norm(), 4.0 * u.cross(v).len(), 0.0),
            LightShape::Disc { c, n, r } => {
                let (a, b) = n.basis();
                flat(c, a * r, b * r, n, PI * r * r, 1.0)
            }
            LightShape::Sphere { c, r } => round(c, r * r, 1.0),
            LightShape::Sun { dir, angle } => round(dir, angle.sin().powi(2), 0.0),
            // Not a light of its own: an `Opening` stands for it.
            LightShape::Portal { c, .. } => flat(c, V3::ZERO, V3::ZERO, V3::ZERO, 0.0, 0.0),
        }
    }
}

/// Radiance of a focused light at cosine `c` from its axis, relative to that
/// on the axis.
pub(crate) fn beam(focus: f32, c: f32) -> f32 {
    if focus <= 0.0 {
        1.0
    } else {
        c.max(0.0).powf(narrowness(focus))
    }
}

/// The light from some distance.
pub fn glow(l: &Light) -> Glow {
    let lum = l.emit.luma();
    let flat = |c: V3, r: f32, n: V3, area: f32| Glow {
        c,
        r,
        far: false,
        n,
        both: false,
        focus: l.focus,
        power: lum * area,
        near2: area * 0.1,
        tint: l.emit / lum.max(1e-20),
    };
    match l.shape {
        LightShape::Rect { c, u, v } => flat(c, (u.len2() + v.len2()).sqrt(), u.cross(v).norm(), 4.0 * u.cross(v).len()),
        LightShape::Disc { c, n, r } => flat(c, r, n, PI * r * r),
        LightShape::Sphere { c, r } => Glow { near2: r * r, ..flat(c, r, V3::ZERO, PI * r * r) },
        LightShape::Sun { dir, angle } => Glow { far: true, near2: 1.0, ..flat(dir, angle, V3::ZERO, PI * angle * angle) },
        // Not a light of its own: an `Opening` stands for it.
        LightShape::Portal { c, .. } => flat(c, 0.0, V3::ZERO, 0.0),
    }
}

/// Aim from eight places `p` at the points `(u, v)` of a light each.
#[inline(always)]
pub fn aim(at: [&Target; LANES], p: V3x8, (u, v): (Fx8, Fx8)) -> Aims {
    let row = |k: usize| columns8(at.map(|t| &t.0[k]));
    let [cx, cy, cz, area, nx, ny, nz, narrow] = row(0);
    let [ex, ey, ez, curved, r2, near, ..] = row(2);
    let (c, emit) = (V3x8::new(cx, cy, cz), V3x8::new(ex, ey, ez));
    let zero = Fx8::zero();
    let round = r2.gt(zero);
    let (sin, cos) = if curved.gt(zero).any() { (v * TAU).sin_cos() } else { (zero, zero) };

    let mut out = Aims { d: V3x8::zero(), dist: zero, radiance: V3x8::zero(), pdf: zero };
    if !round.all() {
        let [ux, uy, uz, middle, vx, vy, vz, edge] = row(1);
        let (disc, s) = (curved.gt(zero), u.sqrt());
        let (x, y) = (disc.select(s * cos, u * 2.0 - 1.0), disc.select(s * sin, v * 2.0 - 1.0));
        let to = c + V3x8::new(ux, uy, uz) * x + V3x8::new(vx, vy, vz) * y - p;
        let far2 = to.len2().max(Fx8::splat(1e-8));
        let dist = far2.sqrt();
        let d = to / dist;
        let lean = -d.dot(V3x8::new(nx, ny, nz));
        let mut shine = middle - edge * (x.sq() + y.sq());
        if narrow.gt(zero).any() {
            shine *= lean.max(Fx8::splat(1e-6)).powf(narrow);
        }
        let pdf = lean.gt(Fx8::splat(1e-4)).select(far2 / (area * lean), zero);
        out = Aims { d, dist, radiance: emit * shine, pdf };
    }
    if round.any() {
        let to = c - p * near;
        let far2 = to.len2();
        let (far, gap) = (far2.sqrt(), cone_gap(r2 / far2));
        // Height above the base of the cone, and distance from its axis.
        let down = u * gap;
        let off2 = down * (Fx8::splat(2.0) - down);
        let off = off2.sqrt();
        let axis = to / far;
        let (a, b) = axis.basis();
        let d = (a * (off * cos) + b * (off * sin) + axis * down.inv()).norm();
        let ball = near.gt(zero);
        let dist = far * down.inv() - (r2 - far2 * off2).max(zero).sqrt();
        let outside = !ball | far2.gt(r2 * 1.0001);
        out.d = V3x8::select(round, d, out.d);
        out.dist = round.select(ball.select(dist, Fx8::splat(f32::INFINITY)), out.dist);
        out.radiance = V3x8::select(round, emit, out.radiance);
        out.pdf = round.select(outside.select((gap * TAU).recip(), zero), out.pdf);
    }
    out
}

/// Radiance, and density of `aim`, where a ray from `p` meets a light after `t`.
#[inline(always)]
pub fn met(l: &Light, p: V3, d: V3, t: f32) -> (V3, f32) {
    let (cos, area, shine) = match l.shape {
        LightShape::Rect { c, u, v } => {
            let (n, w) = (u.cross(v), p + d * t - c);
            (-d.dot(n) / n.len(), 4.0 * n.len(), l.profile(w.dot(u) / u.len2(), w.dot(v) / v.len2()))
        }
        LightShape::Disc { c, n, r } => (-d.dot(n), PI * r * r, l.profile((p + d * t - c).len() / r, 0.0)),
        LightShape::Sphere { c, r } => {
            let gap = cone_gap(Fx8::splat(r * r / (c - p).len2().max(r * r))).lane(0);
            return (l.emit, 1.0 / (TAU * gap));
        }
        LightShape::Sun { .. } => {
            let (light, pdf) = sunny(l, V3x8::splat(d));
            return (light.lane(0), pdf.lane(0));
        }
        LightShape::Portal { .. } => return (V3::ZERO, 0.0),
    };
    if cos <= 1e-4 {
        return (V3::ZERO, 0.0);
    }
    (l.emit * (shine * beam(l.focus, cos)), t * t / (area * cos))
}

/// Radiance of the sun `l` in eight directions, and density of `aim`.
pub fn sunny(l: &Light, d: V3x8) -> (V3x8, Fx8) {
    let LightShape::Sun { dir, angle } = l.shape else { return (V3x8::zero(), Fx8::zero()) };
    let gap = cone_gap(Fx8::splat(angle.sin().powi(2)));
    let seen = d.dot(V3x8::splat(dir)).ge(gap.inv());
    (V3x8::select(seen, V3x8::splat(l.emit), V3x8::zero()), seen.select((gap * TAU).recip(), Fx8::zero()))
}

/// One minus the cosine of an angle, given the square of its sine. The solid
/// angle of such a cone is `TAU` times that. Stable for the tiny angles of the
/// sun and of distant lamps.
#[inline(always)]
fn cone_gap(sin2: Fx8) -> Fx8 {
    sin2 / (sin2.inv().max(Fx8::zero()).sqrt() + 1.0)
}
