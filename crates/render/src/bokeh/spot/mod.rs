//! The image of a small thing at one instant: where it projects on the film, how
//! wide its blur disc is, and where lines between the pupil and its face pass.
//!
//! Submodules separate lens-glass evaluation (`glass`) and batched occlusion ray
//! generation (`rays`) from the per-instant geometry held here.

mod glass;
mod rays;

pub(in crate::bokeh) use glass::{FilmPacket, Glass, Seen};
pub(in crate::bokeh) use rays::{points_base, push_trail_rays, shared_disc, PixelGen, Samples8, SightPrep};

use super::hidden::MORE;
use super::parts::Part;
use super::uneven::Uneven;
use super::{When, SMALL};
use crate::camera::stretch;
use crate::lens::Lens;
use crate::matter::{Between, Goal, Sight};
use crate::prepare::Prepared;
use em_base::hash::combine;
use em_base::{v3, Aabb, Fx8, Mx8, V3x8, Xf, LANES, V3};
use em_field::Machine;
use em_geo::{Hit, Rays};
use em_scene::{Camera, Light, LightShape, Scene};
use std::f32::consts::PI;
use std::ops::Range;

/// Pixels between the places on the film where neighbouring points of a lamp show
/// up to which every line may go to the same points in all pixels, and from which
/// on they have to be anywhere.
const CLOSE: [f32; 2] = [1.5, 3.0];
/// Radius of the disc that a pixel is as good as.
pub(super) const GRAIN: f32 = 0.6;
/// The sun stands as good as infinitely far away, cm.
const AWAY: f32 = 1e7;

/// How a point of the world shows on the film at one instant.
#[derive(Clone)]
pub(crate) struct Image {
    /// Its place, in half-widths of the picture.
    pub x: f32,
    pub y: f32,
    /// A lens that does not bend the picture would show it here, and light
    /// through the rim of the pupil so far away from there. What there is
    /// around that place looks at most this much larger.
    pub(super) ideal: (f32, f32),
    pub blur: (f32, f32),
    pub larger: f32,
    /// Size of a cm there, and of a square cm that faces the lens.
    pub scale: f32,
    square: f32,
    pub(super) eye: Xf,
    /// Half-axes of the pupil, cm.
    pub(super) pupil: (f32, f32),
    pub(in crate::bokeh) s: f32,
    /// Distances to the point and to what is in focus.
    depth: f32,
    focus: f32,
}

impl Image {
    /// Nothing for what is behind the lens or almost touches it, nor for what lies
    /// so far aside that a lens which draws things in to its middle never shows it.
    pub fn of(cam: &Camera, p: V3, s: f32) -> Option<Image> {
        let eye = cam.xf[0].lerp(&cam.xf[1], s);
        let q = eye.inverse().point(p);
        let depth = -q.z;
        if depth < cam.focal * 0.2 {
            return None;
        }
        let scale = 1.0 / (depth * cam.half_width());
        let focus = cam.focus[0] + (cam.focus[1] - cam.focus[0]) * s;
        let spread = (1.0 / focus - 1.0 / depth) / cam.half_width();
        let (rx, ry) = cam.pupil_axes();
        let blur = (rx * spread, ry * spread);
        let square = scale * scale * q.len() / depth;
        let ideal = (q.x * scale, q.y * scale);
        let aside = ideal.0.powi(2) + ideal.1.powi(2);
        if -cam.distortion * aside > 4.0 / 27.0 {
            return None;
        }
        let k = stretch(cam.distortion, Fx8::splat(aside)).lane(0);
        let (x, y) = (ideal.0 * k, ideal.1 * k);
        let larger = 1.0 / (3.0 * cam.distortion.min(0.0) * (x * x + y * y) + 1.0).max(0.1);
        Some(Image { x, y, ideal, blur, larger, scale, square, eye, pupil: (rx, ry), s, depth, focus })
    }

    /// How far the point is from the lens, cm.
    pub fn away(&self) -> f32 {
        self.depth * (1.0 + (self.ideal.0.powi(2) + self.ideal.1.powi(2)) / (self.depth * self.scale).powi(2)).sqrt()
    }

    /// How far it is on the film from this point to another.
    pub fn way(&self, to: &Image) -> f32 {
        (self.x - to.x).hypot(self.y - to.y)
    }
}

#[derive(Clone)]
pub(in crate::bokeh) struct Spot {
    pub(in crate::bokeh) image: Image,
    /// Centre and half-axes of the face that the thing turns to the lens.
    pub(super) face: [V3; 3],
    pub goal: Goal,
    /// Area of its image, were it sharp, and the radius of a disc like that.
    pub(super) area: f32,
    pub(in crate::bokeh) own: f32,
    /// What it sends to the lens, and the share of the light from behind it
    /// that it keeps out.
    pub light: V3,
    pub cover: f32,
    pub when: When,
    /// Another one for every frame.
    pub seed: u32,
    /// How its light is spread over the pupil.
    pub uneven: Uneven,
    /// The share of the lens's errors that its disc shows, and whether that is no
    /// larger than what makes it.
    pub(super) flaws: f32,
    in_focus: bool,
    /// Nothing stands between it and the lens.
    pub open: bool,
}

/// Centre and two half-axes of the face a lamp turns towards `eye`, and its
/// area; nothing for lights without a body.
fn face(shape: &LightShape, eye: V3) -> Option<([V3; 3], f32)> {
    Some(match *shape {
        LightShape::Rect { c, u, v } => {
            let n = u.cross(v);
            ([c, u, v], 4.0 * n.dot((c - eye).norm()).abs())
        }
        LightShape::Disc { c, n, r } => {
            let (a, b) = n.basis();
            ([c, a * r, b * r], PI * r * r * n.dot((c - eye).norm()).abs())
        }
        LightShape::Sphere { c, r } => {
            let (a, b) = (c - eye).norm().basis();
            ([c, a * r, b * r], PI * r * r)
        }
        LightShape::Sun { .. } => return None,
    })
}

impl Spot {
    fn new(image: Image, face: [V3; 3], area: f32) -> Spot {
        let area = area * image.square;
        Spot { image, face, goal: Goal::Place, area, own: (area / PI).sqrt(), light: V3::ZERO, cover: 0.0, when: When::ONCE, seed: 0, uneven: Uneven::default(), flaws: 1.0, in_focus: false, open: false }
    }

    /// Item number `item` at shutter time `s`, if it is a lamp with a body.
    pub fn of_lamp(scene: &Scene, item: usize, s: f32) -> Option<Spot> {
        Spot::of_part(scene, item, &Part::WHOLE, s)
    }

    /// The same for a part of it, whose disc is so soft that it goes on evenly in those
    /// of the parts around it.
    pub fn of_part(scene: &Scene, item: usize, part: &Part, s: f32) -> Option<Spot> {
        let (cam, it) = (&scene.camera, &scene.items[item]);
        // Lights are given where they stand when the shutter opens.
        let moved = it.xf[0].lerp(&it.xf[1], s) * it.xf[0].inverse();
        let eye = moved.inverse().point(cam.xf[0].lerp(&cam.xf[1], s).o);
        let lamp = it.light?;
        let shape = &scene.lights[lamp as usize].shape;
        let ([c, u, v], area) = face(shape, eye)?;
        let (c, u, v) = (c + u * part.at.0 + v * part.at.1, u * part.size.0, v * part.size.1);
        let face = [moved.point(c), moved.vector(u), moved.vector(v)];
        let whole = Spot { goal: Goal::Lamp(lamp), ..Spot::new(Image::of(cam, face[0], s)?, face, area * part.size.0 * part.size.1) };
        if part.size == Part::WHOLE.size {
            return Some(whole);
        }
        let side = if matches!(shape, LightShape::Rect { .. }) { 2.0 * whole.half().0.max(whole.half().1) * whole.least_blur() } else { whole.area.sqrt() };
        Some(Spot { own: Part::EVEN * side, ..whole })
    }

    /// The half-axes of its image, in radii of its blur.
    pub fn half(&self) -> (f32, f32) {
        let (_, d, _) = self.sight();
        let long = |a: V3| (a - d * a.dot(d)).len() * self.image.square.sqrt() / self.least_blur();
        (long(self.face[1]), long(self.face[2]))
    }

    /// The sun as `cam` sees it at shutter time `s`.
    pub fn of_sun(cam: &Camera, sun: &Light, s: f32) -> Option<Spot> {
        let LightShape::Sun { dir, angle } = sun.shape else { return None };
        let c = cam.xf[0].lerp(&cam.xf[1], s).o + dir * AWAY;
        let ((a, b), r) = (dir.basis(), AWAY * angle.tan());
        Some(Spot { goal: Goal::Sun, ..Spot::new(Image::of(cam, c, s)?, [c, a * r, b * r], PI * r * r) })
    }

    /// Something of `area` square cm around `c`.
    pub fn of_speck(image: Image, c: V3, area: f32) -> Spot {
        Spot::new(image, [c, V3::ZERO, V3::ZERO], area)
    }

    /// As it is drawn in a picture with pixels of this size.
    pub fn eased(mut self, lens: &Lens, pixel: f32) -> Spot {
        self.flaws = self.shown(lens);
        let ((shift, rest), own) = (self.hidden(lens), self.radius(pixel));
        self.in_focus = own > SMALL * self.least_blur();
        let wide = |b: f32| {
            let (b, own) = (b + shift, own.hypot(rest));
            if own > SMALL * b.abs() { ((b * b + own * own) / (1.0 + SMALL * SMALL)).sqrt().copysign(b) } else { b }
        };
        self.image.blur = (wide(self.image.blur.0), wide(self.image.blur.1));
        self
    }

    fn shown(&self, lens: &Lens) -> f32 {
        lens.shown(self.least_blur().copysign(self.image.blur.0), self.image.x.powi(2) + self.image.y.powi(2))
    }

    fn hidden(&self, lens: &Lens) -> (f32, f32) {
        let (shift, rest) = lens.near_focus(self.image.x.powi(2) + self.image.y.powi(2));
        let left = 1.0 - self.shown(lens);
        (left * shift, left * rest)
    }

    pub fn least_blur(&self) -> f32 {
        self.image.blur.0.abs().min(self.image.blur.1.abs())
    }

    fn radius(&self, pixel: f32) -> f32 {
        self.own.hypot(GRAIN * pixel)
    }

    /// Is the image so small against its blur, a pixel, or its shutter motion that
    /// most paths would miss it? Rectangular lamps larger than a few pixels keep their
    /// shape in path tracing unless blurred.
    pub fn is_lost(&self, lens: &Lens, pixel: f32, way: f32, round: bool) -> bool {
        let turned = self.image.depth / (self.face[0] - self.image.eye.o).len();
        let size = self.face[1].len().max(self.face[2].len()) * self.image.scale * turned;
        let (shift, rest) = self.hidden(lens);
        let motion = if round || size <= 2.5 * pixel { 0.5 * way } else { 0.0 };
        size < SMALL * (self.least_blur() + shift).hypot(rest).hypot(GRAIN * pixel).hypot(motion)
    }

    /// From the middle of the lens to the thing: start, direction, distance.
    pub fn sight(&self) -> (V3, V3, f32) {
        let to = self.face[0] - self.image.eye.o;
        (self.image.eye.o, to.norm(), to.len())
    }

    /// How far it may come between two instants, half-widths of the picture,
    /// for its disc to leave an even trail: the less, the sharper its edge.
    pub fn stride(&self, pixel: f32) -> f32 {
        self.least_blur() * (0.06 + self.soft(pixel)).min(0.8)
    }

    /// How far on the film its disc and the rim of that get on until `other`.
    pub fn way(&self, other: &Spot) -> f32 {
        self.image.way(&other.image) + (self.reach() - other.reach()).abs()
    }

    /// Radius of the disc on the film.
    pub fn reach(&self) -> f32 {
        self.image.blur.0.abs().max(self.image.blur.1.abs())
    }

    /// The patch of the pupil that sees it from one place, in pupil radii.
    pub fn soft(&self, pixel: f32) -> f32 {
        self.radius(pixel) / self.least_blur()
    }

    /// Share of the pupil that sees it from the middle of its disc.
    pub fn density(&self) -> f32 {
        self.area / (PI * self.image.blur.0 * self.image.blur.1).abs()
    }

    /// Radius of its disc, and that of its image were it sharp, in pixels.
    pub fn radii(&self, pixel: f32) -> (f32, f32) {
        ((self.image.blur.0 * self.image.blur.1).abs().sqrt() / pixel, self.own / pixel)
    }

    /// Where something solid stands in the way of `many` lines from all over the pupil.
    pub fn nearer(&self, r: &Prepared, many: usize) -> Vec<f32> {
        let ((rx, ry), beyond) = (self.image.pupil, self.image.depth / self.image.focus);
        let from = |i: usize| {
            let (far, (sin, cos)) = (((i as f32 + 0.5) / many as f32).sqrt(), (i as f32 * 2.399_963).sin_cos());
            self.image.eye.point(v3(rx * cos, ry * sin, 0.0) * far)
        };
        let eight = |first: usize| {
            let o = V3x8::from_lanes(|l| from(first + l));
            let to = V3x8::splat(self.face[0]) - o;
            let long = to.len();
            let hits = r.matter.meet(Rays { o, d: to * long.recip(), tmin: Fx8::zero(), tmax: long * 0.9999 }, Fx8::splat(self.image.s));
            let share = |(hit, long): (Hit, f32)| r.matter.blocks(&hit, self.goal).then_some(hit.t / long);
            hits.into_iter().zip(long.to_array()).filter_map(share)
        };
        (0..many).step_by(LANES).flat_map(eight).map(|at| (1.0 - at * beyond).abs() / (1.0 - at)).collect()
    }

    /// How far from its place there may be light.
    pub fn bounds(&self, lens: &Lens, pixel: f32) -> f32 {
        (self.reach() + lens.worst()) * (1.0 + self.soft(pixel) + lens.beyond(self.least_blur())) * self.image.larger
    }

    /// Tight disc radius on the film (excluding lens error padding), for bounding
    /// shutter overlap during occlusion sampling of moving lamps.
    pub fn disc_reach(&self, pixel: f32) -> f32 {
        self.reach() * (1.0 + 0.5 * self.soft(pixel)) * self.image.larger
    }

    /// Linearly interpolate all fields between two keyframes along a moving trail.
    #[inline(always)]
    pub fn lerp_full(&self, other: &Spot, t: f32) -> Spot {
        let m = |a: f32, b: f32| a + (b - a) * t;
        let (a, b) = (&self.image, &other.image);
        let s = m(a.s, b.s);
        let image = Image {
            x: m(a.x, b.x), y: m(a.y, b.y),
            ideal: (m(a.ideal.0, b.ideal.0), m(a.ideal.1, b.ideal.1)),
            blur: (m(a.blur.0, b.blur.0), m(a.blur.1, b.blur.1)),
            larger: m(a.larger, b.larger), scale: m(a.scale, b.scale), square: m(a.square, b.square),
            eye: a.eye.lerp(&b.eye, t), s, depth: m(a.depth, b.depth), focus: m(a.focus, b.focus), ..*a
        };
        Spot {
            image, face: [0, 1, 2].map(|k| self.face[k].mix(other.face[k], t)),
            area: m(self.area, other.area), own: m(self.own, other.own), light: self.light.mix(other.light, t),
            cover: m(self.cover, other.cover), when: When { s, at: (0.5, 0.5), rank: 0, of: 0, turn: None },
            flaws: m(self.flaws, other.flaws), ..self.clone()
        }
    }

    /// Rows of a `w` by `h` picture that may show it.
    pub fn rows(&self, w: usize, h: usize, lens: &Lens) -> Range<usize> {
        let pixel = 2.0 / w as f32;
        let (mid, far) = (h as f32 / w as f32 - self.image.y, self.bounds(lens, pixel));
        let row = |y: f32| ((y / pixel).max(0.0) as usize).min(h);
        row(mid - far - pixel)..row(mid + far + pixel)
    }

    /// Where it may be found on the film from left to right, at this height.
    pub fn across(&self, y: f32, glass: &Glass, pixel: f32) -> Option<Range<f32>> {
        let (far, dy) = (self.bounds(&glass.lens, pixel), y - self.image.y);
        (dy.abs() <= far).then(|| {
            let dx = (far * far - dy * dy).max(0.0).sqrt();
            self.image.x - dx..self.image.x + dx
        })
    }

    /// Where something that hardly moves is on the whole at the instants `all`.
    pub fn middle(all: &[Spot]) -> Spot {
        let mean = |of: fn(&Image) -> f32| all.iter().map(|s| of(&s.image)).sum::<f32>() / all.len() as f32;
        let image = Image { x: mean(|i| i.x), y: mean(|i| i.y), ideal: (mean(|i| i.ideal.0), mean(|i| i.ideal.1)), blur: (mean(|i| i.blur.0), mean(|i| i.blur.1)), ..all[0].image };
        Spot { image, when: When::ONCE, ..all[0].clone() }
    }

    /// How far away from where the `middle` has them its pupil points for a pixel are.
    pub fn aside(&self, middle: &Spot, pixel: f32) -> (f32, f32) {
        let off = |at: f32, own: f32, mid: f32, blur: f32| ((at - 0.5) * pixel - (own - mid)) / blur;
        let ((x, y), own, mid, blur) = (self.when.at, self.image.ideal, middle.image.ideal, middle.image.blur);
        // Rows are counted downwards.
        (off(x, own.0, mid.0, blur.0), off(1.0 - y, own.1, mid.1, blur.1))
    }

    /// From the pupil to the thing, `end` away from its centre.
    fn line(&self, start: V3, end: V3) -> (V3, V3) {
        let o = if end == V3::ZERO { start } else { start + end * self.slip() };
        (o, self.face[0] + end - o)
    }

    pub(super) fn slip(&self) -> f32 {
        if self.in_focus { 0.0 } else { self.image.focus / (self.image.focus - self.image.depth) }
    }

    /// Where lines to it from pupil points in these ranges lie at fraction `at` along their way.
    pub fn section(&self, points: [[f32; 2]; 2], at: f32) -> Aabb {
        let ((rx, ry), eye) = (self.image.pupil, &self.image.eye);
        let [(x, wide), (y, high)] = points.map(|[a, b]| ((a + b) * 0.5, (b - a) * 0.5));
        let [c, u, v] = self.face;
        let end = v3(u.x.hypot(v.x), u.y.hypot(v.y), u.z.hypot(v.z));
        let mid = eye.point(v3(x * rx, y * ry, 0.0)).mix(c, at);
        let start = eye.x.map(f32::abs) * (wide * rx) + eye.y.map(f32::abs) * (high * ry);
        let half = start * (1.0 - at) + end * (self.slip() * (1.0 - at) + at).abs();
        Aabb::new(mid - half, mid + half)
    }

    /// Range along the ray where edges of occluders blur over less than `wide` pixels.
    pub fn sharp(&self, wide: f32, pixel: f32) -> Option<[f32; 2]> {
        let (blur, slip) = (self.image.blur, self.slip());
        let step = pixel * (self.image.pupil.0 / blur.0).abs().max((self.image.pupil.1 / blur.1).abs());
        let away = wide * step / self.face[1].len().min(self.face[2].len()).max(1e-9);
        let at = |away: f32| (away - slip) / (away - slip + 1.0);
        (slip < away).then(|| [if slip < -away { at(-away) } else { 0.0 }, at(away)])
    }

    /// Is every line to it the same?
    pub fn is_point(&self) -> bool {
        self.face[1] == V3::ZERO
    }

    /// How much to shift shared lamp points per pixel so individual points never show on a large lamp.
    pub fn spread_loose(&self, pixel: f32) -> f32 {
        let apart = 2.0 * (self.area / MORE as f32).sqrt() / pixel;
        ((apart - CLOSE[0]) / (CLOSE[1] - CLOSE[0])).clamp(0.0, 1.0)
    }

    /// Ranges along both axes of the pupil points through which `lit` lanes look at it.
    pub fn points(&self, c: &Seen, lit: Mx8, pixel: f32) -> [[f32; 2]; 2] {
        let range = |v: Fx8, blur: f32| {
            let more = 0.5 * self.side(pixel) / blur.abs();
            [lit.select(v, Fx8::splat(f32::INFINITY)).least() - more, lit.select(v, Fx8::splat(f32::NEG_INFINITY)).most() + more]
        };
        [range(c.x, self.image.blur.0), range(c.y, self.image.blur.1)]
    }

    pub(super) fn side(&self, pixel: f32) -> f32 {
        pixel / (self.when.of.max(1) as f32).sqrt()
    }

    /// Centre line of sight from lane `l` of `c` to a point speck.
    pub fn center_sight(&self, c: &Seen, l: usize, seed: u32) -> Sight {
        let (rx, ry) = self.image.pupil;
        let (o, to) = self.line(self.image.eye.point(v3(c.x.lane(l) * rx, c.y.lane(l) * ry, 0.0)), V3::ZERO);
        let dist = to.len();
        let d = if dist > 0.0 { to * (1.0 / dist) } else { V3::Z };
        let s = if self.when.turn.is_some() { 0.5 } else { self.image.s };
        Sight { lens: true, ..Sight::to_light(o, d, dist, self.goal, s, combine(seed, 0)) }
    }

    /// Dim lines of sight in place against what is `there`.
    pub fn dim(&self, r: &Prepared, there: &Between, sights: &mut [Sight], m: &mut Machine) {
        let mut all: Vec<&mut Sight> = sights.iter_mut().collect();
        r.matter.dim_by(there, m, &mut all);
        if self.goal == Goal::Sun {
            r.dim_sun(m, &mut all);
        }
        if !r.clouds.is_empty() {
            sights.iter_mut().for_each(|s| r.clouds.dim(s));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bokeh::{instants, Bokeh};
    use crate::camera;
    use em_base::sampler::{evenly, Sampler8};
    use em_base::{Ix8, LANES};
    use em_scene::{Item, Make, Material};
    use rays::POINTS;
    use std::f32::consts::TAU;
    use std::sync::Arc;

    impl Spot {
        fn spread_at(seed: u32, own: [f32; 2], loose: f32, i: u32, shared: bool) -> [f32; 5] {
            let [s, px, py, far, turn] = evenly(seed, i);
            if !shared {
                return [s, px, py, far, turn];
            }
            let [.., within, around] = evenly(POINTS, i);
            let mix = |fixed: f32, own: f32| (fixed + loose * own).fract();
            [s, px, py, mix(within, own[0]), mix(around, own[1])]
        }

        fn sight_to(&self, c: &Seen, l: usize, seed: u32, spread: Option<(u32, bool, [f32; 2], f32)>, pixel: f32) -> Sight {
            let (rx, ry) = self.image.pupil;
            let [s, px, py, far, turn] = spread.map_or([0.5, 0.5, 0.5, 0.0, 0.0], |(i, shared, own, loose)| Spot::spread_at(seed, own, loose, i, shared));
            let (of, side) = (self.when.of as f32, self.side(pixel));
            let s = if self.when.turn.is_some() { s } else if self.when.of == 0 { self.image.s } else { self.image.s + (s - 0.5) / of };
            let x = c.x.lane(l) + (px - 0.5) * side / self.image.blur.0;
            let y = c.y.lane(l) + (py - 0.5) * side / self.image.blur.1;
            let (sin, cos) = (turn * TAU).sin_cos();
            let (o, to) = self.line(self.image.eye.point(v3(x * rx, y * ry, 0.0)), (self.face[1] * cos + self.face[2] * sin) * far.sqrt());
            let dist = to.len();
            let d = if dist > 0.0 { to * (1.0 / dist) } else { V3::Z };
            Sight { lens: true, ..Sight::to_light(o, d, dist, self.goal, s, combine(seed, spread.map_or(0, |s| s.0))) }
        }
    }

    fn scene(c: V3, r: f32, fstop: f32) -> Scene {
        scene_with(LightShape::Sphere { c, r }, fstop)
    }

    fn scene_with(shape: LightShape, fstop: f32) -> Scene {
        let camera = Camera { xf: [Xf::ID; 2], fstop, focal: 85.0, ..Camera::default() };
        let light = Light::new(shape, V3::ONE);
        let item = Item {
            shape: Arc::new(em_geo::Shape::new(em_geo::shapes::sphere(1.0, 8))),
            xf: [Xf::ID; 2],
            materials: vec![Arc::new(Material::default())],
            id: 1,
            light: Some(0),
            no_shadow: false,
            off_camera: false,
        };
        let camera = Camera { make: Make { polish: 0.0, dust: 0.0, fade: 0.0, coma: 0.0, slanted: [0.0; 2], ..Make::default() }, ..camera };
        Scene { items: vec![item], lights: vec![light], camera, ..Scene::default() }
    }

    fn found(sc: &Scene, w: usize, h: usize, x: f32, y: f32) -> f32 {
        let meets = |o: V3, d: V3| match sc.lights[0].shape {
            LightShape::Sphere { c, r } => (c - o - d * (c - o).dot(d)).len2() < r * r,
            LightShape::Rect { c, u, v } => {
                let n = u.cross(v);
                let p = o + d * ((c - o).dot(n) / d.dot(n)) - c;
                p.dot(u).abs() < u.len2() && p.dot(v).abs() < v.len2()
            }
            _ => unreachable!(),
        };
        let lens = Lens::new(&sc.camera);
        let (mut hit, mut all) = (0.0, 0.0);
        for i in 0..20_000 {
            let index = Ix8::from_array(std::array::from_fn(|l| i * 8 + l as i32));
            let q = Sampler8 { seed: Ix8::splat(5), index };
            let ray = camera::rays(&sc.camera, &lens, w, h, (Fx8::splat(x), Fx8::splat(y)), &q);
            for l in 0..LANES {
                let (o, d, t) = (ray.o.lane(l), ray.d.lane(l), ray.weight.to_array()[l]);
                all += t;
                if meets(o, d) {
                    hit += t;
                }
            }
        }
        hit / all
    }

    #[test]
    fn drawn_lamps_are_as_bright_as_found_ones() {
        let (w, h) = (960, 540);
        for (c, r, fstop) in [
            (v3(8.0, 3.0, -400.0), 2.0, 1.8),
            (v3(-120.0, 50.0, -700.0), 1.5, 2.8),
            (v3(-3.0, 1.0, -45.0), 0.1, 2.0),
            (v3(-20.0, 5.0, -300.0), 2.0, 2.8),
        ] {
            let sc = scene(c, r, fstop);
            assert!(Bokeh::new(&sc, None, w).draws(0), "{c:?} should be drawn");
            let spot = Spot::of_lamp(&sc, 0, 0.5).unwrap();
            let glass = spot.glass(&Lens::new(&sc.camera), 2.0 / w as f32);
            for k in [0.0, 0.5, 0.8, 0.97] {
                let (x, y) = (spot.image.x + spot.image.blur.0 * k * 0.6, spot.image.y - spot.image.blur.1 * k * 0.8);
                let (px, py) = ((x + 1.0) * w as f32 * 0.5, h as f32 * 0.5 - y * w as f32 * 0.5);
                let want = found(&sc, w, h, px - 0.5, py - 0.5);
                let got = spot.shine(&glass, &sc.camera, Fx8::splat(x), Fx8::splat(y), 2.0 / w as f32).share.lane(0).y;
                assert!((got / want - 1.0).abs() < 0.1, "{c:?} at {k}: {got} for {want}");
            }
        }
    }

    #[test]
    fn large_lamps_are_as_bright_in_parts_as_found_ones() {
        let (w, h) = (960, 540);
        let pixel = 2.0 / w as f32;
        let window = |u: V3, v: V3| LightShape::Rect { c: v3(-30.0, 20.0, -400.0), u, v };
        for shape in [
            window(v3(2.5, 0.0, 0.0), v3(0.0, 9.0, 0.0)),
            window(v3(4.0, 0.0, -11.0), v3(0.0, 13.0, 0.0)),
            LightShape::Sphere { c: v3(8.0, 3.0, -400.0), r: 7.0 },
            LightShape::Sphere { c: v3(8.0, 3.0, -400.0), r: 17.0 },
        ] {
            let sc = scene_with(shape.clone(), 1.8);
            let bokeh = Bokeh::new(&sc, None, w);
            assert!(bokeh.darkens(0) && !bokeh.draws(0) && bokeh.lamps[0].1.len() > 1, "{shape:?} should be in parts");
            let lens = Lens::new(&sc.camera);
            let whole = Spot::of_lamp(&sc, 0, 0.5).unwrap();
            let all: Vec<Spot> = bokeh.lamps[0].1.iter().map(|p| Spot::of_part(&sc, 0, p, 0.5).unwrap().eased(&lens, pixel)).collect();
            let glass: Vec<Glass> = all.iter().map(|s| s.glass(&lens, pixel)).collect();
            let at = |x: f32, y: f32| all.iter().zip(&glass).map(|(s, g)| s.shine(g, &sc.camera, Fx8::splat(x), Fx8::splat(y), pixel).share.lane(0).y).sum::<f32>();
            let (wide, high) = whole.half();
            let place = |k: f32, turn: f32| (whole.image.x + (wide + 1.0) * whole.reach() * k * turn.cos(), whole.image.y + (high + 1.0) * whole.reach() * k * turn.sin());
            let most = at(whole.image.x, whole.image.y);
            for (k, turn) in [(0.0, 0.0), (0.3, 1.0), (0.5, 0.0), (0.5, 1.6), (0.7, 2.5), (0.7, 3.1), (0.9, 4.7)] {
                let (x, y) = place(k, turn);
                let want = found(&sc, w, h, (x + 1.0) / pixel - 0.5, h as f32 * 0.5 - y / pixel - 0.5);
                let got = at(x, y);
                assert!((got - want).abs() < 0.06 * most, "{shape:?} at {k} {turn}: {got} for {want}, {most} in the middle");
            }
            if wide.min(high) > 1.8 {
                let even: Vec<f32> = (0..200).map(|i| place(0.25 * (i as f32 / 200.0).sqrt(), i as f32 * 2.4)).map(|(x, y)| at(x, y)).collect();
                let (low, high) = (even.iter().fold(9.0f32, |a, b| a.min(*b)), even.iter().fold(0.0f32, |a, b| a.max(*b)));
                assert!(high / low < 1.02 && (high - 1.0).abs() < 0.03, "{shape:?}: {low} to {high}");
            }
        }
    }

    #[test]
    fn drawn_suns_are_as_bright_as_found_ones() {
        let (w, h) = (960, 540);
        let light = Light::new(LightShape::Sun { dir: v3(0.08, 0.05, -1.0).norm(), angle: 0.004_65 }, V3::ONE);
        let camera = |fstop: f32| Camera { xf: [Xf::ID; 2], fstop, focal: 85.0, make: Make { fade: 0.0, ..Make::default() }, ..Camera::default() };
        let sc = Scene { camera: camera(2.0), ..Scene::default() };
        assert!(Bokeh::new(&sc, Some(light.clone()), w).draws_sun());
        assert!(!Bokeh::new(&Scene { camera: camera(22.0), ..Scene::default() }, Some(light.clone()), w).draws_sun());
        let spot = Spot::of_sun(&sc.camera, &light, 0.5).unwrap();
        let glass = spot.glass(&Lens::new(&sc.camera), 2.0 / w as f32);
        let far = 1e6;
        let LightShape::Sun { dir, angle } = light.shape else { unreachable!() };
        let ball = Scene { lights: vec![Light::new(LightShape::Sphere { c: dir * far, r: angle * far }, V3::ONE)], ..sc.clone() };
        for k in [0.0, 0.6, 0.95] {
            let (x, y) = (spot.image.x + spot.image.blur.0 * k * 0.6, spot.image.y - spot.image.blur.1 * k * 0.8);
            let (px, py) = ((x + 1.0) * w as f32 * 0.5, h as f32 * 0.5 - y * w as f32 * 0.5);
            let want = found(&ball, w, h, px - 0.5, py - 0.5);
            let got = spot.shine(&glass, &sc.camera, Fx8::splat(x), Fx8::splat(y), 2.0 / w as f32).share.lane(0).y;
            assert!((got / want - 1.0).abs() < 0.1, "at {k}: {got} for {want}");
        }
    }

    #[test]
    fn lines_are_spread_evenly_over_a_lamp() {
        let (pixel, lines) = (2.0 / 960.0, MORE * 3);
        for k in 0..24 {
            let r = 0.05 * 1.2f32.powi(k);
            let spot = Spot::of_lamp(&scene(v3(1.0, 1.0, -160.0), r, 2.0), 0, 0.5).unwrap();
            let loose = spot.spread_loose(pixel);
            let mut wrong = 0.0;
            for seed in 0..100 {
                let [.., f0, t0] = evenly(seed, 0);
                let all: Vec<_> = (0..lines as u32).map(|i| Spot::spread_at(seed, [f0, t0], loose, i, true)).map(|p| ((p[4] * TAU).cos() * p[3].sqrt(), (p[4] * TAU).sin() * p[3].sqrt())).collect();
                for turn in 0..8 {
                    let (sin, cos) = (turn as f32 * 0.7).sin_cos();
                    let share = all.iter().filter(|(x, y)| x * cos + y * sin < 0.3).count() as f32 / lines as f32;
                    wrong += (share - 0.688).powi(2) / 800.0;
                }
            }
            assert!(wrong.sqrt() < 0.016, "{r}: {}", wrong.sqrt());
        }
    }

    #[test]
    fn lamps_almost_in_focus_are_as_large_and_bright_as_found_ones() {
        let (w, h) = (960, 540);
        let pixel = 2.0 / w as f32;
        for (c, r, fstop, wrong) in [(v3(12.0, 4.0, -125.0), 0.12, 2.8, 0.02), (v3(-9.0, 5.0, -101.0), 0.012, 4.0, 0.2), (v3(1.0, 1.0, -160.0), 0.3, 5.6, 0.02)] {
            let sc = scene(c, r, fstop);
            assert!(Bokeh::new(&sc, None, w).draws(0), "{c:?} should be drawn");
            let lens = Lens::new(&sc.camera);
            let spot = Spot::of_lamp(&sc, 0, 0.5).unwrap().eased(&lens, pixel);
            let drawn = spot.glass(&lens, pixel);
            let (mx, my) = ((spot.image.x + 1.0) / pixel, h as f32 * 0.5 - spot.image.y / pixel);
            let far = (spot.reach() / pixel) as i32 + 6;
            let (mut got, mut want) = ((0.0, 0.0), (0.0, 0.0));
            for (i, j) in (-far..=far).flat_map(|j| (-far..=far).map(move |i| (i, j))) {
                let (px, py) = ((mx as i32 + i) as f32, (my as i32 + j) as f32);
                let d2 = (px + 0.5 - mx).powi(2) + (py + 0.5 - my).powi(2);
                let at = |(x, y): (f32, f32)| {
                    let (x, y) = (Fx8::splat((px + x) * pixel - 1.0), Fx8::splat((h as f32 * 0.5 - py - y) * pixel));
                    spot.shine(&drawn, &sc.camera, x, y, pixel).share.lane(0).y
                };
                let whens = instants();
                let a = whens.iter().map(|w| at(w.at)).sum::<f32>() / whens.len() as f32;
                let b = found(&sc, w, h, px, py);
                (got.0, got.1, want.0, want.1) = (got.0 + a, got.1 + a * d2, want.0 + b, want.1 + b * d2);
            }
            let [size, wanted] = [got, want].map(|s| (s.1 / s.0).sqrt());
            assert!((got.0 / want.0 - 1.0).abs() < 0.08, "{c:?}: light {} for {}", got.0, want.0);
            assert!((size / wanted - 1.0).abs() < wrong, "{c:?}: size {size} for {wanted}");
        }
    }

    #[test]
    fn a_disc_never_jumps_on_its_way_out_of_focus() {
        let pixel = 2.0 / 1280.0;
        let shape = |depth: f32| {
            let mut sc = scene(v3(0.3, 0.2, -depth), 0.05, 1.4);
            sc.camera.focus = [200.0; 2];
            let lens = Lens::new(&sc.camera);
            let spot = Spot::of_lamp(&sc, 0, 0.5).unwrap().eased(&lens, pixel);
            let glass = spot.glass(&lens, pixel);
            let at = |k: f32| spot.shine(&glass, &sc.camera, Fx8::splat(spot.image.x + k * spot.reach()), Fx8::splat(spot.image.y), pixel).share.lane(0);
            let mean = |from: f32, to: f32| (0..96).map(|i| at(from + (to - from) * (i as f32 + 0.5) / 96.0)).fold(V3::ZERO, |a, b| a + b) / 96.0;
            let (middle, ring, rim) = (mean(-0.3, 0.3), mean(0.6, 0.85), mean(0.9, 1.1));
            [middle.y / ring.y, rim.x / rim.y, rim.z / rim.y]
        };
        for side in [-1.0, 1.0] {
            let depth = |i: i32| 1.0 / (0.005 - side * 3e-4 * 1.02f32.powi(i));
            let all: Vec<_> = (0..=118).map(|i| shape(depth(i))).collect();
            for (i, s) in all.windows(3).enumerate() {
                for k in 0..3 {
                    let bend = s[2][k] / s[1][k] - s[1][k] / s[0][k];
                    assert!(bend.abs() < 0.05, "{} cm: {s:?}", depth(i as i32));
                }
            }
        }
        assert!(shape(420.0)[0] > 1.1 && shape(150.0)[0] < 0.95, "{:?} {:?}", shape(420.0), shape(150.0));
    }

    #[test]
    fn lines_to_all_parts_of_a_lamp_meet_in_focus() {
        for c in [v3(40.0, -20.0, -400.0), v3(-3.0, 1.0, -45.0)] {
            let sc = scene(c, 0.02 * c.len(), 1.8);
            let spot = Spot::of_lamp(&sc, 0, 0.5).unwrap();
            let there = |end: V3| {
                let (o, to) = spot.line(v3(1.1, -0.7, 0.0), end);
                assert!((o + to - spot.face[0] - end).len() < 1e-3);
                o + to * ((-sc.camera.focus[0] - o.z) / to.z)
            };
            let spread = |e: V3| (there(e) - there(V3::ZERO)).len() / e.len();
            assert!([spot.face[1], spot.face[2], spot.face[1] * -0.5].iter().all(|e| spread(*e) < 0.01), "{c:?}");
        }
    }

    #[test]
    fn lamps_in_focus_are_left_to_the_paths() {
        assert!(!Bokeh::new(&scene(v3(0.0, 0.0, -103.0), 1.0, 1.8), None, 960).draws(0));
        assert!(!Bokeh::new(&scene(v3(0.0, 0.0, -400.0), 2.0, 16.0), None, 960).draws(0));
    }

    #[test]
    fn locate_and_circular_span_match_shine() {
        let (w, h) = (960, 540);
        let pixel = 2.0 / w as f32;
        for (c, r, fstop) in [(v3(8.0, 3.0, -400.0), 1.5, 1.4), (v3(-160.0, 70.0, -500.0), 2.0, 1.8), (v3(-3.0, 1.0, -45.0), 0.1, 2.0)] {
            let sc = scene(c, r, fstop);
            let lens = Lens::new(&sc.camera);
            let spot = Spot::of_lamp(&sc, 0, 0.5).unwrap().eased(&lens, pixel);
            let glass = spot.glass(&lens, pixel);
            let far = spot.bounds(&glass.lens, pixel);
            for row in spot.rows(w, h, &lens).step_by(3) {
                let y = h as f32 / w as f32 - (row as f32 + 0.5) * pixel;
                let span = spot.across(y, &glass, pixel);
                let x0 = ((spot.image.x - far + 1.0) / pixel).floor().max(0.0) as usize;
                let x1 = ((spot.image.x + far + 1.0) / pixel).ceil().min(w as f32) as usize;
                for x in (x0..x1).step_by(LANES) {
                    let hx = Fx8::from_array(std::array::from_fn(|l| (x + l) as f32 + 0.5)) * pixel - 1.0;
                    let hy = Fx8::splat(y);
                    let shone = spot.shine(&glass, &sc.camera, hx, hy, pixel);
                    let (loc, lit) = spot.locate(&glass, &sc.camera, hx, hy, pixel);
                    let shone_lit = shone.share.max_comp().gt(Fx8::zero());
                    assert_eq!(lit.bits(), shone_lit.bits(), "{c:?} row {row} x {x}");
                    for l in shone_lit.each() {
                        assert!((loc.x.lane(l) - shone.x.lane(l)).abs() < 1e-6);
                        assert!((loc.y.lane(l) - shone.y.lane(l)).abs() < 1e-6);
                        let px = hx.lane(l);
                        assert!(span.as_ref().is_some_and(|r| px >= r.start - pixel && px <= r.end + pixel), "{c:?} row {row} px {px} not in {span:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn sight_prep_matches_sight_to() {
        let pixel = 2.0 / 960.0;
        let sc = scene(v3(12.0, -5.0, -300.0), 1.5, 1.8);
        let lens = Lens::new(&sc.camera);
        let spot = Spot::of_lamp(&sc, 0, 0.5).unwrap().eased(&lens, pixel);
        let seen = [Seen { share: V3x8::zero(), x: Fx8::splat(0.35), y: Fx8::splat(-0.42), inside: Fx8::splat(0.2) }];
        let prep = SightPrep::new(std::slice::from_ref(&spot), pixel);
        let base_o = prep.origins(&seen, 0);
        let (sdisc, pbase) = (shared_disc(), points_base());
        for loose in [0.0, 0.65] {
            let seed = 0x1234_5678;
            let [.., f0, t0] = evenly(seed, 0);
            let gen = PixelGen::new(seed, loose);
            let mut batch = Vec::new();
            for shared in [false, true] {
                for i0 in [0u32, 8, 152, 1016, 1024] {
                    batch.clear();
                    prep.push_rays(base_o, gen.samples8(i0, shared, sdisc, pbase), LANES, &mut batch);
                    for k in 0..LANES {
                        let i = i0 + k as u32;
                        let want = spot.sight_to(&seen[0], 0, seed, Some((i, shared, [f0, t0], loose)), pixel);
                        assert!((batch[k].ray.o - want.ray.o).len() < 1e-4, "simd loose={loose} shared={shared} i={i}");
                        assert!((batch[k].ray.d - want.ray.d).len() < 1e-5, "simd loose={loose} shared={shared} i={i}");
                        assert!((batch[k].ray.tmax - want.ray.tmax).abs() < 1e-3);
                        assert!((batch[k].s - want.s).abs() < 1e-6);
                        assert_eq!(batch[k].seed, want.seed);
                    }
                }
            }
        }
    }

    #[test]
    fn trail_key_and_film_packet_match_lerp() {
        let (w, _h) = (960, 540);
        let pixel = 2.0 / w as f32;
        let (c0, c1, r) = (v3(-30.0, 2.0, -300.0), v3(30.0, 5.0, -310.0), 1.5);
        let mut sc = scene(c0, r, 1.8);
        sc.camera.flaws = 1.0;
        sc.items[0].xf = [Xf::ID, Xf::translate(c1 - c0)];
        let lens = Lens::new(&sc.camera);
        let mut a = Spot::of_lamp(&sc, 0, 0.0).unwrap().eased(&lens, pixel);
        let mut b = Spot::of_lamp(&sc, 0, 1.0).unwrap().eased(&lens, pixel);
        (a.light, b.light) = (V3::splat(4.0), V3::splat(5.0));
        let glass = a.glass(&lens, pixel);
        let seed = 0x9e37_79b9;
        let gen = PixelGen::new(seed, 0.0);
        let (sdisc, pbase) = (shared_disc(), points_base());
        for t in [0.0f32, 0.27, 0.63, 1.0] {
            let full = a.lerp_full(&b, t);
            let seen = Seen { share: V3x8::zero(), x: Fx8::splat(0.25), y: Fx8::splat(-0.3), inside: Fx8::splat(0.4) };
            let [.., f0, t0] = evenly(seed, 0);
            let want = full.sight_to(&seen, 0, seed, Some((17, true, [f0, t0], 0.0)), pixel);
            let mut batch = Vec::new();
            push_trail_rays((&a, &b), (Fx8::splat(t), Fx8::splat(full.image.s)), (Fx8::splat(0.25), Fx8::splat(-0.3)), gen.samples8(16, true, sdisc, pbase), (pixel, LANES), &mut batch);
            assert!((batch[1].ray.o - want.ray.o).len() < 1e-3);
            assert!((batch[1].ray.d - want.ray.d).len() < 1e-4);
            assert!((batch[1].ray.tmax - want.ray.tmax).abs() < 1e-2);
            assert_eq!(batch[1].seed, want.seed);

            let hx = Fx8::from_array(std::array::from_fn(|l| full.image.x + (l as f32 - 3.5) * pixel * 4.0));
            let hy = Fx8::splat(full.image.y);
            let pkt = FilmPacket::new(&glass, &sc.camera, hx, hy);
            let (got_light, got_in) = pkt.shine_between(&a, &b, t, &glass, None, pixel);
            let want_seen = full.shine(&glass, &sc.camera, hx, hy, pixel);
            assert!((got_light - want_seen.share * V3x8::splat(full.light)).len().most() < 1e-4);
            assert!((got_in - want_seen.inside).abs().most() < 1e-5);
        }
        for (depth, fstop) in [(-400.0, 1.4), (-200.0, 2.8), (-115.0, 4.0)] {
            let mut sc = scene(v3(0.0, 0.0, depth), 0.1, fstop);
            sc.camera.flaws = 1.0;
            let lens = Lens::new(&sc.camera);
            let g = Spot::of_lamp(&sc, 0, 0.5).unwrap().eased(&lens, pixel).glass(&lens, pixel);
            if g.flat_ring.is_finite() {
                for k in 0..32 {
                    let v = V3x8::splat(V3::splat(g.flat_ring + k as f32 * 0.03));
                    assert_eq!(g.marks.bent(v, V3x8::one()).lane(0), g.flat_bent);
                }
            }
        }
    }
}
