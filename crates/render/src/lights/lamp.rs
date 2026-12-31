//! Single lights: points on them, and how densely those are chosen.

use super::setting;
use super::tree::{narrowness, Glow};
use crate::sky::SunDisc;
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
/// the direction `c`. That is `flat` if it stands low.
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
        let round = |c: V3, r2: f32, near: f32, flat: f32| {
            Target([[c.x, c.y, c.z, 0.0, 0.0, 0.0, 0.0, 0.0], [0.0; 8], [l.emit.x, l.emit.y, l.emit.z, 1.0, r2, near, flat, 0.0]])
        };
        match l.shape {
            LightShape::Rect { c, u, v } => flat(c, u, v, u.cross(v).norm(), 4.0 * u.cross(v).len(), 0.0),
            LightShape::Disc { c, n, r } => {
                let (a, b) = n.basis();
                flat(c, a * r, b * r, n, PI * r * r, 1.0)
            }
            LightShape::Sphere { c, r } => round(c, r * r, 1.0, 1.0),
            LightShape::Sun { dir, angle } => round(dir, angle.sin().powi(2), 0.0, flatness(dir)),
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
        bent: 0.0,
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
    }
}

/// Aim from eight places `p` at the points `(u, v)` of a light each.
#[inline(always)]
pub fn aim(at: [&Target; LANES], p: V3x8, uv: (Fx8, Fx8)) -> Aims {
    aim_by(|k| columns8(at.map(|t| &t.0[k])), p, uv)
}

/// The same for one light.
#[inline(always)]
pub fn aim_at_one(t: &Target, p: V3x8, uv: (Fx8, Fx8)) -> Aims {
    aim_by(|k| t.0[k].map(Fx8::splat), p, uv)
}

/// Aim at the point of a light that stands for all of it in the middle of a lobe around the
/// directions `d` that fills the solid angle `lobe`: the nearest one if that is narrow, and
/// the light's own middle if it is wide.
#[inline(always)]
pub fn aim_near(t: &Target, p: V3x8, d: V3x8, lobe: Fx8) -> Aims {
    let row = |k: usize| t.0[k].map(Fx8::splat);
    let [cx, cy, cz, area, nx, ny, nz, _] = row(0);
    let [ex, ey, ez, curved, r2, near, ..] = row(2);
    let (c, one) = (V3x8::new(cx, cy, cz), Fx8::one());
    if r2.gt(Fx8::zero()).any() {
        let to = c - p * near;
        let far2 = to.len2();
        let (axis, sin2) = (to / far2.sqrt(), r2 / far2);
        let gap = cone_gap(sin2);
        // Turned from there towards the axis until it lies in the cone.
        let cos = d.dot(axis);
        let across = (d - axis * cos).norm();
        let rim = axis * gap.inv() + across * sin2.min(one).sqrt();
        let d = V3x8::select(cos.ge(gap.inv()), d, rim);
        let d = V3x8::mix(axis, d, gap * TAU / (gap * TAU + lobe)).norm();
        let outside = near.eq(Fx8::zero()) | far2.gt(r2 * 1.0001);
        let dist = near.gt(Fx8::zero()).select((far2 - r2).max(Fx8::zero()).sqrt(), Fx8::splat(f32::INFINITY));
        return Aims { d, dist, radiance: V3x8::new(ex, ey, ez), pdf: outside.select((gap * TAU).recip(), Fx8::zero()) };
    }
    let [ux, uy, uz, _, vx, vy, vz, _] = row(1);
    let (n, u, v) = (V3x8::new(nx, ny, nz), V3x8::new(ux, uy, uz), V3x8::new(vx, vy, vz));
    let to = c - p;
    // Where a way leads past it one follows it far out.
    let (toward, far) = (d.dot(n), to.len2().sqrt() * 8.0);
    let way = to.dot(n) / toward;
    let way = (toward.lt(Fx8::splat(-1e-4)) & way.lt(far)).select(way, far);
    let q = d * way - to;
    let (x, y) = (q.dot(u) / u.len2(), q.dot(v) / v.len2());
    let k = (x.sq() + y.sq()).sqrt().max(one).recip();
    let disc = curved.gt(Fx8::zero());
    let share = share_of(area, to, n, lobe);
    on_face(&row, p, (disc.select(x * k, x.clamp(-1.0, 1.0)) * share, disc.select(y * k, y.clamp(-1.0, 1.0)) * share))
}

/// How much of a lobe that fills the solid angle `lobe` a flat light would fill whose
/// middle is `to` away, if it filled as much as it can: 1 if that is all.
#[inline(always)]
pub fn share_of(area: Fx8, to: V3x8, n: V3x8, lobe: Fx8) -> Fx8 {
    let far2 = to.len2().max(Fx8::splat(1e-8));
    let fills = area * to.dot(n).abs() / (far2 * far2.sqrt());
    fills / (fills + lobe).max(Fx8::splat(1e-12))
}

/// Aim at the points `(x, y)` of flat lights, as `Target` counts them.
#[inline(always)]
fn on_face(row: &impl Fn(usize) -> [Fx8; 8], p: V3x8, (x, y): (Fx8, Fx8)) -> Aims {
    let [cx, cy, cz, area, nx, ny, nz, narrow] = row(0);
    let [ux, uy, uz, middle, vx, vy, vz, edge] = row(1);
    let [ex, ey, ez, ..] = row(2);
    let to = V3x8::new(cx, cy, cz) + V3x8::new(ux, uy, uz) * x + V3x8::new(vx, vy, vz) * y - p;
    let far2 = to.len2().max(Fx8::splat(1e-8));
    let dist = far2.sqrt();
    let d = to / dist;
    let lean = -d.dot(V3x8::new(nx, ny, nz));
    let mut shine = middle - edge * (x.sq() + y.sq());
    if narrow.gt(Fx8::zero()).any() {
        shine *= lean.max(Fx8::splat(1e-6)).powf(narrow);
    }
    let pdf = lean.gt(Fx8::splat(1e-4)).select(far2 / (area * lean), Fx8::zero());
    Aims { d, dist, radiance: V3x8::new(ex, ey, ez) * shine, pdf }
}

#[inline(always)]
fn aim_by(row: impl Fn(usize) -> [Fx8; 8], p: V3x8, (u, v): (Fx8, Fx8)) -> Aims {
    let [cx, cy, cz, ..] = row(0);
    let [ex, ey, ez, curved, r2, near, flat, _] = row(2);
    let (c, emit) = (V3x8::new(cx, cy, cz), V3x8::new(ex, ey, ez));
    let zero = Fx8::zero();
    let round = r2.gt(zero);
    let (sin, cos) = if curved.gt(zero).any() { (v * TAU).sin_cos() } else { (zero, zero) };

    let mut out = Aims { d: V3x8::zero(), dist: zero, radiance: V3x8::zero(), pdf: zero };
    if !round.all() {
        let (disc, s) = (curved.gt(zero), u.sqrt());
        let (x, y) = (disc.select(s * cos, u * 2.0 - 1.0), disc.select(s * sin, v * 2.0 - 1.0));
        out = on_face(&row, p, (x, y));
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
        let mut d = (a * (off * cos) + b * (off * sin) + axis * down.inv()).norm();
        if flat.lt(Fx8::one()).any() {
            let up = upright(axis);
            d = (d - up * ((d - axis).dot(up) * flat.inv())).norm();
        }
        let ball = near.gt(zero);
        let dist = far * down.inv() - (r2 - far2 * off2).max(zero).sqrt();
        let outside = !ball | far2.gt(r2 * 1.0001);
        out.d = V3x8::select(round, d, out.d);
        out.dist = round.select(ball.select(dist, Fx8::splat(f32::INFINITY)), out.dist);
        out.radiance = V3x8::select(round, emit, out.radiance);
        out.pdf = round.select(outside.select((gap * flat * TAU).recip(), zero), out.pdf);
    }
    out
}

/// Radiance, and density of `aim`, where a ray from `p` meets a light after `t`.
#[inline(always)]
pub fn met(l: &Light, p: V3, d: V3, t: f32, disc: Option<&SunDisc>) -> (V3, f32) {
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
            let (light, pdf) = sunny(l, V3x8::splat(d), disc);
            return (light.lane(0), pdf.lane(0));
        }
    };
    if cos <= 1e-4 {
        return (V3::ZERO, 0.0);
    }
    (l.emit * (shine * beam(l.focus, cos)), t * t / (area * cos))
}

/// Radiance of the sun `l` in eight directions, and density of `aim`.
/// When `disc` is present, its wavelength-dependent limb darkening and vertical
/// atmospheric extinction shade the disc rather than returning one flat colour.
pub fn sunny(l: &Light, d: V3x8, disc: Option<&SunDisc>) -> (V3x8, Fx8) {
    let LightShape::Sun { dir, angle } = l.shape else { return (V3x8::zero(), Fx8::zero()) };
    let gap = cone_gap(Fx8::splat(angle.sin().powi(2)));
    let off = d - V3x8::splat(dir);
    let mut far2 = off.len2();
    if dir.y < setting::LOW {
        let rise = off.dot(upright(V3x8::splat(dir)));
        far2 += setting::unbent(rise, d.y, dir.y).sq() - rise.sq();
    }
    let lim = gap * 2.0;
    let seen = far2.le(lim);
    let pdf = (gap * (flatness(dir) * TAU)).recip();
    let emit = match disc {
        Some(disc) if seen.any() => {
            let mu = (Fx8::one() - far2 / lim).max(Fx8::zero()).sqrt();
            disc.radiance(d.y, mu)
        }
        _ => V3x8::splat(l.emit),
    };
    (V3x8::select(seen, emit, V3x8::zero()), seen.select(pdf, Fx8::zero()))
}

/// How high the sun in the direction `dir` looks against its width.
fn flatness(dir: V3) -> f32 {
    if dir.y < setting::LOW { setting::flatness(Fx8::splat(dir.y)).lane(0) } else { 1.0 }
}

/// The direction in which height grows, at right angles to `d`.
#[inline(always)]
fn upright(d: V3x8) -> V3x8 {
    (V3x8::splat(V3::Y) - d * d.y).norm()
}

/// One minus the cosine of an angle, given the square of its sine. The solid
/// angle of such a cone is `TAU` times that. Stable for the tiny angles of the
/// sun and of distant lamps.
#[inline(always)]
fn cone_gap(sin2: Fx8) -> Fx8 {
    sin2 / (sin2.inv().max(Fx8::zero()).sqrt() + 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    /// Rays aimed at a low sun meet it all over, and it fills as much of the sky as
    /// their density says.
    #[test]
    fn low_suns_are_hit_where_they_are_seen() {
        let (dir, angle) = (v3(0.3, 0.012, -1.0).norm(), 0.004_65f32);
        let sun = Light::new(LightShape::Sun { dir, angle }, V3::ONE);
        let target = Target::new(&sun);
        let line = |f: fn(f32) -> f32| Fx8::from_array(std::array::from_fn(|l| f(l as f32)));
        let (mut seen, mut pdf) = (0.0, 0.0);
        for i in 0..200 {
            let u = (line(|l| l * 0.125) + i as f32 * 0.618_034).fract();
            let v = (line(|l| l * 0.381_966) + i as f32 * 0.754_878).fract();
            let aims = aim([&target; LANES], V3x8::zero(), (u, v));
            let (light, density) = sunny(&sun, aims.d, None);
            seen += light.x.sum() / (200 * LANES) as f32;
            pdf = aims.pdf.lane(0);
            assert!((aims.pdf / density.max(aims.pdf * 0.5) - 1.0).abs().sum() < 8.0);
        }
        assert!(seen > 0.97, "{seen}");
        // Count what is seen of it on a grid.
        let up = (V3::Y - dir * dir.y).norm();
        let side = dir.cross(up);
        let step = angle / 100.0;
        let mut area = 0.0;
        for (i, j) in (-120..120).flat_map(|j| (-120..120).step_by(LANES).map(move |i| (i, j))) {
            let x = line(|l| l) + i as f32;
            let d = (V3x8::splat(dir + up * (j as f32 * step)) + V3x8::splat(side) * (x * step)).norm();
            area += sunny(&sun, d, None).0.x.sum() * step * step;
        }
        assert!((area * pdf - 1.0).abs() < 0.03, "{}", area * pdf);
    }

    /// A low sun in haze is darker and redder towards its foot and its rim;
    /// the moon shows vertical reddening near the horizon without solar limb
    /// darkening.
    #[test]
    fn low_sun_disc_reddens_and_darkens_towards_foot_and_rim() {
        use crate::env::SUN_ANGLE;
        use crate::sky::Dome;
        use em_scene::Sky;
        // At 2 degrees in haze, both red and green survive so both darkening
        // and reddening towards foot and rim are directly measurable.
        let el = 2.0f32.to_radians();
        let dir = v3(0.0, el.sin(), -el.cos());
        let dome = Dome::new(&Sky { sun: dir, haze: 2.5, ..Sky::default() });
        let sun = Light::new(LightShape::Sun { dir, angle: SUN_ANGLE }, dome.direct() / (PI * SUN_ANGLE.sin().powi(2)));
        let up = (V3::Y - dir * dir.y).norm();
        let side = dir.cross(up);
        let at = |u: f32, v: f32| {
            let d = (dir + side * (u * SUN_ANGLE) + up * (v * SUN_ANGLE * flatness(dir))).norm();
            sunny(&sun, V3x8::splat(d), Some(dome.sun_disc())).0.lane(0)
        };
        let (centre, top, foot, rim) = (at(0.0, 0.0), at(0.0, 0.75), at(0.0, -0.75), at(0.95, 0.0));
        assert!(foot.luma() < 0.6 * top.luma(), "foot {foot:?} vs top {top:?}");
        assert!(foot.y > 0.0 && top.y > 0.0 && foot.x / foot.y > top.x / top.y * 1.15, "foot {foot:?} vs top {top:?}");
        // Horizontal rim is darker and redder than centre due to solar limb darkening.
        assert!(rim.luma() < 0.65 * centre.luma(), "rim {rim:?} vs centre {centre:?}");
        assert!(rim.x / rim.y > centre.x / centre.y * 1.05, "rim {rim:?} vs centre {centre:?}");
        // Very near the horizon, foot darkening steepens further.
        let low_el = 0.7f32.to_radians();
        let low_dir = v3(0.0, low_el.sin(), -low_el.cos());
        let low_dome = Dome::new(&Sky { sun: low_dir, haze: 2.5, ..Sky::default() });
        let low_sun = Light::new(LightShape::Sun { dir: low_dir, angle: SUN_ANGLE }, low_dome.direct() / (PI * SUN_ANGLE.sin().powi(2)));
        let low_up = (V3::Y - low_dir * low_dir.y).norm();
        let low_at = |v: f32| sunny(&low_sun, V3x8::splat((low_dir + low_up * (v * SUN_ANGLE * flatness(low_dir))).norm()), Some(low_dome.sun_disc())).0.lane(0);
        assert!(low_at(-0.75).luma() < 0.2 * low_at(0.75).luma());
        // High sun integrates to the direct illuminance.
        let high_dir = v3(0.0, 0.5, -(1.0 - 0.25f32).sqrt());
        let high = Dome::new(&Sky { sun: high_dir, haze: 1.0, ..Sky::default() });
        let hsun = Light::new(LightShape::Sun { dir: high_dir, angle: SUN_ANGLE }, high.direct() / (PI * SUN_ANGLE.sin().powi(2)));
        let hup = (V3::Y - high_dir * high_dir.y).norm();
        let hside = high_dir.cross(hup);
        let step = SUN_ANGLE / 40.0;
        let mut flux = V3::ZERO;
        for j in -44..=44 {
            for i in -44..=44 {
                let d = (high_dir + hside * (i as f32 * step) + hup * (j as f32 * step)).norm();
                flux += sunny(&hsun, V3x8::splat(d), Some(high.sun_disc())).0.lane(0) * (step * step);
            }
        }
        assert!((flux - high.direct()).len() < 0.015 * high.direct().len(), "{flux:?} vs {:?}", high.direct());
        // Full moon has uniform horizontal brightness (no solar limb darkening).
        let moon = Dome::new(&Sky { sun: high_dir, moon: true, haze: 1.0, ..Sky::default() });
        let msun = Light::new(LightShape::Sun { dir: high_dir, angle: SUN_ANGLE }, moon.direct() / (PI * SUN_ANGLE.sin().powi(2)));
        let mc = sunny(&msun, V3x8::splat(high_dir), Some(moon.sun_disc())).0.lane(0);
        let mr = sunny(&msun, V3x8::splat((high_dir + hside * (0.95 * SUN_ANGLE)).norm()), Some(moon.sun_disc())).0.lane(0);
        assert!((mc.luma() / mr.luma() - 1.0).abs() < 0.01, "moon {mc:?} vs {mr:?}");
    }
}
