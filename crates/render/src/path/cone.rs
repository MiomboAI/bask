//! Lamps seen by way of drops, glass and other mirrors and lenses.
//!
//! A drop shows everything around it within a few pixels, and a lamp in it is
//! a spark far smaller than one: paths strike it by chance, hardly ever. But
//! a pixel is made of many rays, and they part where the drop bends them. One
//! path knows how its neighbours run, so it knows how likely one of them is
//! to end on the lamp, and asks for it in their place. Both ways of finding
//! light share what they find: small lamps are left to asking, wide ones,
//! whose edges should stay sharp, to paths that end there.

use super::surface::Faces;
use super::{Chain, Paths, Tracer, LANES};
use crate::bodies::{Crossing, Inside};
use crate::frame::Settings;
use crate::neighbours::{Bend, Curve, Neighbours, PEAK, REACH};
use em_base::{Fx8, Mx8, V3x8, V3};
use em_scene::Camera;
use em_shade::Bsdf;
use std::array::from_fn;

/// Standard deviations of what rays of a pixel start from: places in it, in
/// half pixels, and in the pupil, in radii of that.
const FILM: f32 = 0.82;
const PUPIL: f32 = 0.5;
/// Density per steradian of neighbours so close together that lamps are left
/// to paths, and the lowest that is used: where they go all over the place,
/// first order says little.
const CLOSE: f32 = 2e4;
const APART: f32 = 10.0;

/// Share of a pixel's spread that is taken for that of the neighbours. Paths
/// vary in all of it already, so whatever is asked for gets blurred once more
/// by this much. Shrinks with more samples, so the picture still converges to
/// the exact one.
fn again(set: &Settings) -> f32 {
    if set.exact {
        0.3
    } else {
        0.8 * (set.spp as f32 / 16.0).powf(-0.25).clamp(0.4, 1.2)
    }
}

/// Density of a direction that nobody else could have found.
pub(super) const SURE: f32 = 1e18;

/// Whether the neighbours of a path are known where it last set out.
#[derive(Copy, Clone, PartialEq)]
pub(super) enum Beside {
    /// It is still on its way from the lens.
    Lens,
    /// As `Paths::neighbours` has them.
    Known,
    Unknown,
}

/// What eight paths see by way of a mirror or a clear surface.
pub(super) struct Cone {
    /// Lanes that ask for lamps, on the side where there is nothing but air:
    /// that of the reflection if `back` is set.
    pub lanes: Mx8,
    back: Mx8,
    /// Share of the light from there that the surface sends on.
    share: V3x8,
    /// The path on that side, two directions across it, and how dense its
    /// neighbours are around it, per steradian.
    d: V3x8,
    across: (V3x8, V3x8),
    pub density: Fx8,
    /// Lanes whose neighbours are known, and those after the surface: sent
    /// back and let across.
    known: Mx8,
    after: [Neighbours<V3x8>; 2],
}

/// Lane by lane one or the other.
fn select(m: Mx8, a: &Neighbours<V3x8>, b: &Neighbours<V3x8>) -> Neighbours<V3x8> {
    let pick = |a: &[V3x8; 4], b: &[V3x8; 4]| from_fn(|k| V3x8::select(m, a[k], b[k]));
    Neighbours { dp: pick(&a.dp, &b.dp), dd: pick(&a.dd, &b.dd) }
}

impl Cone {
    /// Density of the direction of paths that go on, across the surface where
    /// `crossed` is set, to weigh against that of asking.
    pub fn going(&self, crossed: Mx8) -> Fx8 {
        (self.lanes & (self.back ^ crossed)).select(self.density, Fx8::splat(SURE))
    }

    /// The paths `idx` that are set in `lanes` go on, across the surface where
    /// `crossed` is set.
    pub fn store(&self, p: &mut Paths, idx: &[u32; LANES], lanes: Mx8, crossed: Mx8) {
        let on = select(crossed, &self.after[1], &self.after[0]);
        let lanes = lanes & self.known;
        for k in 0..4 {
            on.dp[k].store_at(&mut p.neighbours.dp[k], idx, lanes);
            on.dd[k].store_at(&mut p.neighbours.dd[k], idx, lanes);
        }
        lanes.each().for_each(|l| p.beside[idx[l] as usize] = Beside::Known);
    }

    /// Covariance of the directions of neighbours, as seen from `dist` away,
    /// and the root of its determinant.
    fn spread(&self, dist: Fx8) -> ([Fx8; 3], Fx8) {
        let near = dist.recip();
        let [back, across] = &self.after;
        let mut sum = [Fx8::splat(1e-12), Fx8::zero(), Fx8::splat(1e-12)];
        for k in 0..4 {
            let v = V3x8::select(self.back, back.dd[k] + back.dp[k] * near, across.dd[k] + across.dp[k] * near);
            let (x, y) = (v.dot(self.across.0), v.dot(self.across.1));
            sum = [sum[0] + x * x, sum[1] + x * y, sum[2] + y * y];
        }
        let [xx, xy, yy] = sum;
        (sum, (xx * yy - xy * xy).max(xx * yy * 1e-4).sqrt())
    }

    /// How many neighbours per steradian see what lies `dist` away in
    /// direction `d`, times what the surface sends on of it.
    pub fn eval(&self, d: V3x8, dist: Fx8) -> V3x8 {
        let ([xx, xy, yy], size) = self.spread(dist);
        let closer = (size * (APART / PEAK)).max(Fx8::one());
        let (x, y) = (d.dot(self.across.0), d.dot(self.across.1));
        let e = (x * x * yy - x * y * xy * 2.0 + y * y * xx) / (size * size) * closer;
        let there = d.dot(self.d).gt(Fx8::zero()) & e.lt(Fx8::splat(REACH));
        let density = (Fx8::one() - e / REACH).sq() * PEAK / size * closer;
        self.share * there.select(density, Fx8::zero())
    }
}

/// The neighbours of rays from the camera, which start on the pupil in
/// direction `d` at the shutter times `s`.
fn from_lens(cam: &Camera, set: &Settings, d: V3x8, s: Fx8) -> Neighbours<V3x8> {
    let m = &cam.xf[0];
    let [right, up, back] = [m.x, m.y, m.z].map(V3x8::splat);
    let across = |v: V3x8| v - d * v.dot(d);
    let (x, y, cos) = (across(right), across(up), -d.dot(back));
    let again = again(set);
    let film = cos * (again * FILM * cam.half_pixel(set.w));
    let (rx, ry) = if cam.panorama { (0.0, 0.0) } else { cam.pupil_axes() };
    let (rx, ry) = (again * PUPIL * rx, again * PUPIL * ry);
    // All that start on the pupil meet again where the picture is sharp.
    let sharp = s.mix(Fx8::splat(cam.focus[0]), Fx8::splat(cam.focus[1])) / cos.max(Fx8::splat(0.1));
    Neighbours {
        dp: [V3x8::zero(), V3x8::zero(), right * rx, up * ry],
        dd: [x * film, y * film, x * (Fx8::splat(-rx) / sharp), y * (Fx8::splat(-ry) / sharp)],
    }
}

impl Tracer<'_> {
    /// Neighbours of the paths `idx` where these have come to the points `at`,
    /// as far as they are known.
    fn neighbours(&self, p: &Paths, idx: &[u32; LANES], at: V3x8) -> Neighbours<V3x8> {
        let kept = |v: &[Vec<V3>; 4]| from_fn(|k| V3x8::load_at(&v[k], idx));
        let mut near = Neighbours { dp: kept(&p.neighbours.dp), dd: kept(&p.neighbours.dd) };
        let fresh = Mx8::from_bits((0..LANES).fold(0, |m, l| m | ((p.beside[idx[l] as usize] == Beside::Lens) as u32) << l));
        if fresh.any() {
            let lens = from_lens(&self.r.scene.camera, self.set, V3x8::load_at(&p.d, idx), Fx8::load_at(&p.s, idx));
            near = select(fresh, &lens, &near);
        }
        near.pass((at - V3x8::load_at(&p.from, idx)).len());
        near
    }

    /// Radius of the patch that pixels see around the points `at`, where the
    /// paths `idx` have come from the lens, because of its blur; and what it
    /// would be if all were sharp. No blur where neighbours are not known.
    pub(super) fn patch(&self, p: &Paths, idx: &[u32; LANES], at: V3x8) -> (Fx8, Fx8) {
        let near = self.neighbours(p, idx, at);
        let known = Mx8::from_bits((0..LANES).fold(0, |m, l| m | ((p.beside[idx[l] as usize] != Beside::Unknown) as u32) << l));
        let size = |k: usize, part: f32| (near.dp[k].len2() * near.dp[k + 1].len2()).sqrt().sqrt() * (1.0 / (again(self.set) * part));
        (known.select(size(2, PUPIL), Fx8::zero()), size(0, FILM))
    }

    /// What the paths `idx` see by way of `f`, a perfect mirror in `lanes`.
    pub(super) fn cone(&self, p: &Paths, idx: &[u32; LANES], f: &Faces, over: &Crossing, bsdf: &Bsdf, lanes: Mx8, thin: bool) -> Option<Cone> {
        let is = |f: &dyn Fn(usize) -> bool| Mx8::from_bits((0..LANES).fold(0, |m, l| m | (f(l) as u32) << l));
        let beside = |l: usize| p.beside[idx[l] as usize];
        let known = lanes & is(&|l| p.chain[idx[l] as usize] == Chain::Seen && beside(l) != Beside::Unknown);
        if !known.any() {
            return None;
        }
        let d = V3x8::load_at(&p.d, idx);
        let mut near = self.neighbours(p, idx, f.at.p);
        near.land(d, f.ng, (-d.dot(f.ng)).max(Fx8::splat(0.02)).recip());

        let (n, one) = (bsdf.normal(), Fx8::one());
        let (ways, slopes) = f.at.turns();
        let c = Curve { n, ways, slopes: slopes.map(|v| v * f.outside.select(one, -one)) };
        let (eta, cos) = (over.eta.recip(), d.dot(n));
        let deep = one - eta.sq() * (one - cos.sq());
        let bends = [Bend::mirror(cos), Bend::lens(eta, cos, -deep.max(Fx8::splat(1e-6)).sqrt())];
        let back = is(&|l| p.inside[idx[l] as usize] == Inside::AIR);
        let ahead = is(&|l| over.far[l] == Inside::AIR) & deep.gt(Fx8::zero()) & Mx8::splat(!thin);
        let d = V3x8::select(back, bends[0].apply(d, n), bends[1].apply(d, n));
        let (sent, across) = bsdf.mirror_shares();
        let mut cone = Cone {
            lanes: known & (back | ahead),
            back,
            share: V3x8::select(back, sent, across),
            d,
            across: d.basis(),
            density: one,
            known,
            after: bends.map(|b| near.turn(V3x8::load_at(&p.d, idx), &c, &b)),
        };
        cone.density = (cone.spread(Fx8::splat(f32::INFINITY)).1.recip() * PEAK).max(Fx8::splat(APART));
        cone.lanes = cone.lanes & cone.density.lt(Fx8::splat(CLOSE));
        Some(cone)
    }
}
