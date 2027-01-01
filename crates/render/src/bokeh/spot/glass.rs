//! Lens glass evaluation for bokeh discs: tracing film points back to the pupil,
//! Fresnel diffraction rings, and surface marks.
//!
//! Each disc builds `Glass` once with aberration bounds, axial-dispersion flag, and
//! flat interior diffraction depth. `shine` shades still discs, `FilmPacket::shine_between`
//! reuses film invariants across moving-trail instants, `locate` computes occlusion
//! pupil positions and lit masks without lens marks, and `pupil` / `pupil_inside` /
//! `pupil_between` trace only green for bounds and ray origins.

use super::{Spot, GRAIN};
use crate::bokeh::uneven::Uneven;
use crate::lens::{open, Lens, Marks};
use em_base::{Fx8, Mx8, V3x8, V3};
use em_scene::Camera;

/// What a lens does to the light of one thing, worked out once for all of its disc.
pub(in crate::bokeh) struct Glass<'a> {
    pub(in crate::bokeh) lens: Lens<'a>,
    pub(super) marks: Marks,
    lamp: Uneven,
    worst: f32,
    blur: (f32, f32),
    own: f32,
    soft: f32,
    beyond: f32,
    ax_same: bool,
    chroma_slack: f32,
    pub(super) flat_ring: f32,
    pub(super) flat_bent: V3,
}

#[derive(Copy, Clone)]
pub(in crate::bokeh) struct Seen { pub share: V3x8, pub x: Fx8, pub y: Fx8, pub inside: Fx8 }

#[derive(Copy, Clone)]
pub(in crate::bokeh) struct FilmPacket { hx: Fx8, hy: Fx8, h2: Fx8, fx: Fx8, fy: Fx8, whole: Option<Fx8> }

#[derive(Copy, Clone)]
struct DiscAt { ideal: (f32, f32), blur: (f32, f32), area: f32, soft: f32, beyond: f32 }

#[inline(always)]
fn pupil_inv_area(lens: &Lens, h2: Fx8) -> Fx8 {
    let h = h2.sqrt();
    let (lo, hi) = (h.least(), h.most());
    if hi - lo < 1e-4 { Fx8::splat(1.0 / lens.area(0.5 * (lo + hi))) }
    else if hi - lo > 0.03 { Fx8::from_array(h.to_array().map(|h| 1.0 / lens.area(h))) }
    else { ((h - lo) * (1.0 / (hi - lo))).mix(Fx8::splat(1.0 / lens.area(lo)), Fx8::splat(1.0 / lens.area(hi))) }
}

#[inline(always)]
fn film_at(cam: &Camera, hx: Fx8, hy: Fx8) -> FilmPacket {
    let h2 = hx * hx + hy * hy;
    let bend = h2 * cam.distortion + 1.0;
    FilmPacket { hx, hy, h2, fx: hx * bend, fy: hy * bend, whole: None }
}

/// Evaluate RGB pupil inside distances, spreads, and Fresnel-bent aperture weight from green `(gi, gs)`.
#[inline(always)]
fn rgb_bent(glass: &Glass, at: FilmPacket, q: (Fx8, Fx8), (blur, soft_s): ((f32, f32), f32), (gi, gs): (Fx8, Fx8)) -> (V3x8, V3x8, Fx8) {
    let (lens, soft) = (&glass.lens, Fx8::splat(soft_s));
    let (ins, spr, min_in) = if glass.ax_same {
        (V3x8::new(gi, gi, gi), V3x8::new(gs, gs, gs), gi)
    } else {
        let ch = |c: usize| { let (x, y, s) = lens.trace_back(c, q, blur, at.h2, soft); (lens.inside(x, y, at.hx, at.hy), s) };
        let ((ri, rs), (bi, bs)) = (ch(0), ch(2));
        (V3x8::new(ri, gi, bi), V3x8::new(rs, gs, bs), gi.min(ri).min(bi))
    };
    let bent = if min_in.ge(Fx8::splat(glass.flat_ring.max(soft_s + 1e-4))).all() {
        V3x8::splat(glass.flat_bent)
    } else {
        let ov = if min_in.ge(Fx8::splat(soft_s + 1e-4)).all() { V3x8::one() }
            else if glass.ax_same { let o = open(gi, soft); V3x8::new(o, o, o) }
            else { V3x8::new(open(ins.x, soft), open(ins.y, soft), open(ins.z, soft)) };
        glass.marks.bent(ins, ov)
    };
    (bent, spr, min_in)
}

impl FilmPacket {
    #[inline(always)]
    pub fn new(glass: &Glass, cam: &Camera, hx: Fx8, hy: Fx8) -> FilmPacket {
        let mut p = film_at(cam, hx, hy);
        p.whole = Some(pupil_inv_area(&glass.lens, p.h2));
        p
    }

    #[inline(always)]
    pub fn shine_between(&self, a: &Spot, b: &Spot, t: f32, glass: &Glass, fixed_soft: Option<(f32, f32)>, pixel: f32) -> (V3x8, Fx8) {
        let m = |u: f32, v: f32| u + (v - u) * t;
        let (ideal, blur) = ((m(a.image.ideal.0, b.image.ideal.0), m(a.image.ideal.1, b.image.ideal.1)), (m(a.image.blur.0, b.image.blur.0), m(a.image.blur.1, b.image.blur.1)));
        let (soft, beyond) = fixed_soft.unwrap_or_else(|| { let least = blur.0.abs().min(blur.1.abs()); (m(a.own, b.own).hypot(GRAIN * pixel) / least, glass.lens.beyond(least)) });
        let seen = shine_core(glass, *self, DiscAt { ideal, blur, area: m(a.area, b.area), soft, beyond });
        (seen.share * V3x8::splat(a.light.mix(b.light, t)), seen.inside)
    }
}

#[inline(always)]
fn shine_core(glass: &Glass, at: FilmPacket, disc: DiscAt) -> Seen {
    let (lens, q, soft, w) = (&glass.lens, (at.fx - disc.ideal.0, at.fy - disc.ideal.1), Fx8::splat(disc.soft), glass.worst * 1.5);
    let r2 = (q.0 / (disc.blur.0.abs() + w).max(1e-9)).sq() + (q.1 / (disc.blur.1.abs() + w).max(1e-9)).sq();
    let lim = 1.0 + disc.soft + disc.beyond + 0.05;
    if r2.gt(Fx8::splat(lim * lim)).all() { return Seen { share: V3x8::zero(), x: Fx8::zero(), y: Fx8::zero(), inside: Fx8::one() - r2.sqrt() }; }
    let (gx, gy, gs) = lens.trace_back(1, q, disc.blur, at.h2, soft);
    let gi = lens.inside(gx, gy, at.hx, at.hy);
    if gi.lt(Fx8::splat(-(disc.soft + disc.beyond + glass.chroma_slack))).all() { return Seen { share: V3x8::zero(), x: gx, y: gy, inside: gi }; }
    let (bent, spr, min_in) = rgb_bent(glass, at, q, (disc.blur, disc.soft), (gi, gs));
    if !bent.max_comp().gt(Fx8::zero()).any() { return Seen { share: V3x8::zero(), x: gx, y: gy, inside: min_in }; }
    let (area, eps, nearer) = (Fx8::splat(disc.area) * at.whole.unwrap_or_else(|| pupil_inv_area(lens, at.h2)), Fx8::splat(1e-12), (soft * soft + 1.0).recip());
    let density = V3x8::new(area / spr.x.max(eps), area / spr.y.max(eps), area / spr.z.max(eps));
    let share = bent * density * glass.marks.at(lens, (gx, gy), (at.hx, at.hy)) * glass.lamp.at(gx * nearer, gy * nearer);
    Seen { share, x: gx, y: gy, inside: min_in }
}

impl Spot {
    /// The lens as its disc shows it.
    pub fn glass<'a>(&self, lens: &Lens<'a>, pixel: f32) -> Glass<'a> {
        let ((bx, by), soft, lens) = (self.image.blur, self.soft(pixel), lens.with_errors(self.flaws));
        let (worst, beyond) = (lens.worst(), lens.beyond(self.least_blur()));
        let (ax_same, chroma_slack) = if worst == 0.0 { (true, 0.0) } else {
            let qb = (Fx8::splat(bx.abs().max(1e-4).copysign(bx)), Fx8::zero());
            let [(rx, _, rs), (gx, _, gs), (bx_, _, bs)] = [0, 1, 2].map(|c| lens.trace_back(c, qb, (bx, by), Fx8::zero(), Fx8::zero()));
            if rx.lane(0) == gx.lane(0) && bx_.lane(0) == gx.lane(0) && rs.lane(0) == gs.lane(0) && bs.lane(0) == gs.lane(0) { (true, 0.0) }
            else { (false, ((rx.lane(0) - gx.lane(0)).abs().max((bx_.lane(0) - gx.lane(0)).abs()) * 4.0 * (1.0 + soft + beyond) + 0.02).min(0.6)) }
        };
        let marks = lens.marks((bx * by).abs().sqrt(), soft);
        let at_ring = |d: f32| marks.bent(V3x8::splat(V3::splat(d)), V3x8::one()).lane(0);
        let flat_bent = at_ring(2.0);
        let flat_ring = [0.0f32, 0.12, 0.25, 0.4, 0.55, 0.7, 0.85, 0.95].into_iter()
            .find(|&d| (0..4).all(|k| at_ring((d + k as f32 * 0.08).min(0.95)) == flat_bent) && at_ring((d + 0.01).min(0.95)) == flat_bent && at_ring(0.95) == flat_bent)
            .map_or(f32::INFINITY, |d| if d == 0.0 { 0.0 } else { d + 1e-3 });
        Glass { marks, lamp: self.uneven.behind(soft), lens, worst, blur: (bx, by), own: self.own, soft, beyond, ax_same, chroma_slack, flat_ring, flat_bent }
    }

    #[inline(always)]
    fn soft_beyond(&self, glass: &Glass, pixel: f32) -> (f32, f32) {
        if self.image.blur == glass.blur && self.own == glass.own { (glass.soft, glass.beyond) } else { (self.soft(pixel), glass.lens.beyond(self.least_blur())) }
    }

    #[inline(always)]
    pub fn shine(&self, glass: &Glass, cam: &Camera, hx: Fx8, hy: Fx8, pixel: f32) -> Seen {
        let (soft, beyond) = self.soft_beyond(glass, pixel);
        shine_core(glass, film_at(cam, hx, hy), DiscAt { ideal: self.image.ideal, blur: self.image.blur, area: self.area, soft, beyond })
    }

    #[inline(always)]
    pub fn pupil(&self, glass: &Glass, cam: &Camera, hx: Fx8, hy: Fx8, pixel: f32) -> Seen {
        let at = film_at(cam, hx, hy);
        let (gx, gy, _) = glass.lens.trace_back(1, (at.fx - self.image.ideal.0, at.fy - self.image.ideal.1), self.image.blur, at.h2, Fx8::splat(self.soft_beyond(glass, pixel).0));
        Seen { share: V3x8::zero(), x: gx, y: gy, inside: Fx8::zero() }
    }

    #[inline(always)]
    pub fn pupil_inside(&self, glass: &Glass, cam: &Camera, hx: Fx8, hy: Fx8, pixel: f32) -> Seen {
        let c = self.pupil(glass, cam, hx, hy, pixel);
        Seen { inside: glass.lens.inside(c.x, c.y, hx, hy) - glass.chroma_slack, ..c }
    }

    #[inline(always)]
    pub fn pupil_between(a: &Spot, b: &Spot, t: f32, glass: &Glass, cam: &Camera, (hx, hy): (f32, f32), pixel: f32) -> (f32, f32) {
        let (at, m) = (film_at(cam, Fx8::splat(hx), Fx8::splat(hy)), |u: f32, v: f32| u + (v - u) * t);
        let (blur, own) = ((m(a.image.blur.0, b.image.blur.0), m(a.image.blur.1, b.image.blur.1)), m(a.own, b.own));
        let soft = if blur == glass.blur && own == glass.own { glass.soft } else { own.hypot(GRAIN * pixel) / blur.0.abs().min(blur.1.abs()) };
        let (gx, gy, _) = glass.lens.trace_back(1, (at.fx - m(a.image.ideal.0, b.image.ideal.0), at.fy - m(a.image.ideal.1, b.image.ideal.1)), blur, at.h2, Fx8::splat(soft));
        (gx.lane(0), gy.lane(0))
    }

    #[inline(always)]
    pub fn locate(&self, glass: &Glass, cam: &Camera, hx: Fx8, hy: Fx8, pixel: f32) -> (Seen, Mx8) {
        let (lens, at, (soft_s, beyond)) = (&glass.lens, film_at(cam, hx, hy), self.soft_beyond(glass, pixel));
        let q = (at.fx - self.image.ideal.0, at.fy - self.image.ideal.1);
        let (gx, gy, _) = lens.trace_back(1, q, self.image.blur, at.h2, Fx8::splat(soft_s));
        let (gi, slack) = (lens.inside(gx, gy, hx, hy), glass.chroma_slack);
        let (inside, lit) = if (gi.ge(Fx8::splat(-(soft_s + beyond + slack))) & gi.le(Fx8::splat(slack))).any() {
            let (bent, _, min_in) = rgb_bent(glass, at, q, (self.image.blur, soft_s), (gi, Fx8::one()));
            (min_in, bent.max_comp().gt(Fx8::zero()))
        } else {
            (gi.gt(Fx8::zero()).select(gi - slack, gi + slack), gi.gt(Fx8::zero()))
        };
        (Seen { share: V3x8::zero(), x: gx, y: gy, inside }, lit)
    }
}
