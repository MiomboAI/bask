//! The image of a small thing at one instant: which places on the film see it
//! through which part of the pupil.

use super::{When, SMALL};
use crate::camera::stretch;
use crate::frame::Overlay;
use crate::lens::Lens;
use crate::matter::{Goal, Sight};
use crate::prepare::Prepared;
use em_base::hash::combine;
use em_base::sampler::evenly;
use em_base::{v3, Fx8, V3x8, Xf, LANES, V3};
use em_field::Machine;
use em_scene::{Camera, Light, LightShape, Scene};
use std::f32::consts::{PI, TAU};
use std::ops::Range;

/// Rays by which eight pixels find out whether something stands before a lamp, over
/// all instants, and those that tell how much where they do not agree, along the
/// edge of a leaf. Of every instant there are at least so many.
const RAYS: usize = 32;
const MORE: usize = 160;
/// Where less of a lamp than this can be seen, so many again.
const LITTLE: f32 = 0.12;
const MOST: usize = 576;
const FEWEST: usize = 2;
/// What is to be seen of a lamp behind twigs in places counts by how much it is
/// more than this part of it: less would be found by some pixels and not by others.
const SLIVER: f32 = 0.03;
/// Pixels between the places on the film where neighbouring points of a lamp show
/// up to which every line may go to the same points in all pixels, and from which
/// on they have to be anywhere.
const CLOSE: [f32; 2] = [1.5, 3.0];
/// Where the points of all lamps begin.
const POINTS: u32 = 0x6c61_6d70;
/// Shares of light that differ by less are the same.
const ALIKE: f32 = 0.02;
/// More than a picture has.
const MOST_COLUMNS: usize = 1 << 14;
/// Radius of the disc that a pixel is as good as.
const GRAIN: f32 = 0.6;
/// The sun stands as good as infinitely far away, cm.
const AWAY: f32 = 1e7;

/// How a point of the world shows on the film at one instant.
pub(crate) struct Image {
    /// Its place, in half-widths of the picture.
    pub x: f32,
    pub y: f32,
    /// A lens that does not bend the picture would show it here, and light
    /// through the rim of the pupil so far away from there. What there is
    /// around that place looks at most this much larger.
    ideal: (f32, f32),
    pub blur: (f32, f32),
    pub larger: f32,
    /// Size of a cm there, and of a square cm that faces the lens.
    pub scale: f32,
    square: f32,
    eye: Xf,
    /// Half-axes of the pupil, cm.
    pupil: (f32, f32),
    s: f32,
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

pub(super) struct Spot {
    image: Image,
    /// Centre and half-axes of the face that the thing turns to the lens.
    face: [V3; 3],
    goal: Goal,
    /// Area of its image, were it sharp.
    area: f32,
    /// What it sends to the lens, and the share of the light from behind it
    /// that it keeps out.
    pub light: V3,
    pub cover: f32,
    pub when: When,
    /// Another one for every frame.
    pub seed: u32,
    /// The share of the lens's errors that its disc shows, and whether that is no
    /// larger than what makes it.
    flaws: f32,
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
        Spot { image, face, goal: Goal::Place, area, light: V3::ZERO, cover: 0.0, when: When::ONCE, seed: 0, flaws: 1.0, in_focus: false, open: false }
    }

    /// Item number `item` at shutter time `s`, if it is a lamp with a body.
    pub fn of_lamp(scene: &Scene, item: usize, s: f32) -> Option<Spot> {
        let (cam, it) = (&scene.camera, &scene.items[item]);
        // Lights are given where they stand when the shutter opens.
        let moved = it.xf[0].lerp(&it.xf[1], s) * it.xf[0].inverse();
        let eye = moved.inverse().point(cam.xf[0].lerp(&cam.xf[1], s).o);
        let lamp = it.light?;
        let ([c, u, v], area) = face(&scene.lights[lamp as usize].shape, eye)?;
        let face = [moved.point(c), moved.vector(u), moved.vector(v)];
        Some(Spot { goal: Goal::Lamp(lamp), ..Spot::new(Image::of(cam, face[0], s)?, face, area) })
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

    /// As it is drawn in a picture with pixels of this size. It may be in
    /// focus: a blur that is not large against the thing, a pixel and those errors
    /// of the lens that its disc cannot show is replaced by one that is, and that
    /// spreads the light as far as all of them do together.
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

    /// What the errors that it cannot show add to its blur radius, and the radius of
    /// what they make of a point.
    fn hidden(&self, lens: &Lens) -> (f32, f32) {
        let (shift, rest) = lens.near_focus(self.image.x.powi(2) + self.image.y.powi(2));
        let left = 1.0 - self.shown(lens);
        (left * shift, left * rest)
    }

    fn least_blur(&self) -> f32 {
        self.image.blur.0.abs().min(self.image.blur.1.abs())
    }

    /// Radius of the sharp image, as pixels see it.
    fn radius(&self, pixel: f32) -> f32 {
        (self.area / PI).sqrt().hypot(GRAIN * pixel)
    }

    /// Is the image so small against its blur or a pixel that most paths would
    /// miss it?
    pub fn is_lost(&self, lens: &Lens, pixel: f32) -> bool {
        let turned = self.image.depth / (self.face[0] - self.image.eye.o).len();
        let size = self.face[1].len().max(self.face[2].len()) * self.image.scale * turned;
        let (shift, rest) = self.hidden(lens);
        size < SMALL * (self.least_blur() + shift).hypot(rest).hypot(GRAIN * pixel)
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

    /// The patch of the pupil that sees it from one place is as large as its
    /// image, blurred by the pixel: radius of that in pupil radii.
    fn soft(&self, pixel: f32) -> f32 {
        self.radius(pixel) / self.least_blur()
    }

    /// Share of the pupil that sees it from the middle of its disc.
    pub fn density(&self) -> f32 {
        self.area / (PI * self.image.blur.0 * self.image.blur.1).abs()
    }

    /// How far from its place there may be light.
    fn bounds(&self, lens: &Lens, pixel: f32) -> f32 {
        (self.reach() + lens.worst()) * (1.0 + self.soft(pixel)) * self.image.larger
    }

    /// Rows of a `w` by `h` picture that may show it.
    pub fn rows(&self, w: usize, h: usize, lens: &Lens) -> Range<usize> {
        let pixel = 2.0 / w as f32;
        let (mid, far) = (h as f32 / w as f32 - self.image.y, self.bounds(lens, pixel));
        let row = |y: f32| ((y / pixel).max(0.0) as usize).min(h);
        row(mid - far - pixel)..row(mid + far + pixel)
    }

    /// Lay one thing over one row of a picture that is `h` rows high: at the
    /// instants `all` that this row shows of it together.
    pub fn draw(all: &[Spot], r: &Prepared, lens: &Lens, row: usize, line: &mut [Overlay], h: usize, m: &mut Machine) {
        let one = &all[0];
        if one.when.turn.is_some_and(|turn| row % super::OF_ROW != turn) {
            return;
        }
        let lens = &lens.with_errors(one.flaws);
        let w = line.len();
        let pixel = 2.0 / w as f32;
        let hy = |s: &Spot| h as f32 / w as f32 - (row as f32 + s.when.at.1) * pixel;
        let column = |x: f32| (((x + 1.0) / pixel).max(0.0) as usize).min(w);
        let mut columns = w..0;
        for s in all {
            let far = s.bounds(lens, pixel);
            if (hy(s) - s.image.y).abs() <= far {
                columns = columns.start.min(column(s.image.x - far))..columns.end.max(column(s.image.x + far + pixel));
            }
        }
        let mut seen: Vec<Seen> = Vec::with_capacity(all.len());
        for x in columns.step_by(LANES) {
            let n = LANES.min(w - x);
            seen.clear();
            seen.extend(all.iter().map(|s| {
                let steps = Fx8::from_array(std::array::from_fn(|l| (x + l) as f32 + s.when.at.0));
                s.shine(lens, &r.scene.camera, steps * pixel - 1.0, Fx8::splat(hy(s)), pixel)
            }));
            let share = seen.iter().fold(V3x8::zero(), |a, c| a + c.share);
            if !share.max_comp().gt(Fx8::zero()).any() {
                continue;
            }
            let left = if one.open { V3x8::one() } else { Spot::unblocked(all, r, &seen, (row, x), n, pixel, m) };
            for (s, c) in all.iter().zip(&seen) {
                let seen = c.share * left;
                let (light, hides) = ((seen * V3x8::splat(s.light)).to_lanes(), seen.to_lanes());
                for (l, o) in line[x..x + n].iter_mut().enumerate() {
                    o.light += light[l];
                    o.left *= (1.0 - s.cover * hides[l].y).max(0.0);
                }
            }
        }
    }
}

/// How eight points of the film see a thing.
struct Seen {
    /// Share of the pupil that sees it, per colour.
    share: V3x8,
    /// Where on the pupil, for green light.
    x: Fx8,
    y: Fx8,
}

impl Spot {
    #[inline(always)]
    fn shine(&self, lens: &Lens, cam: &Camera, hx: Fx8, hy: Fx8, pixel: f32) -> Seen {
        let h2 = hx * hx + hy * hy;
        let bend = h2 * cam.distortion + 1.0;
        let q = (hx * bend - self.image.ideal.0, hy * bend - self.image.ideal.1);
        let soft = Fx8::splat(self.soft(pixel));
        let whole = Fx8::from_array(h2.to_array().map(|h| 1.0 / lens.area(h.sqrt())));
        let of = |c: usize| {
            let (x, y, spread) = lens.trace_back(c, q, self.image.blur, h2);
            (lens.open(x, y, hx, hy, soft) * self.area / spread.max(Fx8::splat(1e-12)) * whole, x, y)
        };
        let g = of(1);
        let blur = (self.image.blur.0 * self.image.blur.1).abs().sqrt();
        let share = V3x8::new(of(0).0, g.0, of(2).0) * lens.marks((g.1, g.2), (hx, hy), blur, soft);
        Seen { share, x: g.1, y: g.2 }
    }

    /// From the pupil to the thing, `end` away from its centre. All such lines
    /// that belong to one place on the film meet where it is focused, so that
    /// edges there are as sharp before the thing as before anything else. In
    /// focus itself they need not be moved for that.
    fn line(&self, start: V3, end: V3) -> (V3, V3) {
        let slip = if self.in_focus { 0.0 } else { self.image.focus / (self.image.focus - self.image.depth) };
        let o = if end == V3::ZERO { start } else { start + end * slip };
        (o, self.face[0] + end - o)
    }

    /// The share of the thing's light that reaches the pupil points which it was
    /// `seen` through at the instants `all`, for pixels of that `row` from that
    /// `column` on. Instants that a row shows together ask together: each for itself
    /// would often miss what shows of a lamp behind a leaf.
    fn unblocked(all: &[Spot], r: &Prepared, seen: &[Seen], (row, column): (usize, usize), n: usize, pixel: f32, m: &mut Machine) -> V3x8 {
        let one = &all[0];
        let lit = seen.iter().fold(Fx8::zero(), |a, c| a + c.share.max_comp()).to_array();
        let lanes: Vec<usize> = (0..n).filter(|&l| lit[l] > 0.0).collect();
        let first = (row * MOST_COLUMNS + column) as u32;
        let mut out = [V3::ZERO; LANES];
        // To a speck every line is the same.
        if one.face[1] == V3::ZERO {
            let sights = lanes.iter().map(|&l| one.sight_to(&seen[0], l, combine(one.seed, first + l as u32), None, pixel)).collect();
            lanes.iter().zip(one.left(r, sights, m)).for_each(|(&l, left)| out[l] = left);
            return V3x8::from_lanes(|l| out[l]);
        }
        // Those of one pixel are spread evenly over the exposure, the pixel and the
        // lamp, whatever the instants that they belong to.
        let (When { rank, of, .. }, mut from) = (one.when, 0);
        let others = of / all.len();
        let mut ask = |of_all: usize, some: &[usize]| {
            let each = (of_all / others).max(FEWEST);
            let numbers = from + rank * each..from + (rank + 1) * each;
            from += others * each;
            let sights = some.iter().flat_map(|&l| {
                let pixel_seed = combine(one.seed, first + l as u32);
                numbers.clone().map(move |i| all[i % all.len()].sight_to(&seen[i % all.len()], l, pixel_seed, Some(i as u32), pixel))
            });
            (each, one.left(r, sights.collect(), m))
        };
        let (each, told) = ask(RAYS, &lanes);
        let of = |f: fn(f32, f32) -> f32| told.iter().map(|v| v.y).reduce(f).unwrap_or(0.0);
        if of(f32::max) - of(f32::min) <= ALIKE {
            for (&l, told) in lanes.iter().zip(told.chunks(each)) {
                out[l] = told.iter().fold(V3::ZERO, |a, v| a + *v) / each as f32;
            }
            return V3x8::from_lanes(|l| out[l]);
        }
        // An edge that all lines of one pixel have missed is found by those next to
        // it. How much shows is told by lines to points that all pixels share. What
        // little shows of a lamp is still bright, and takes more of them.
        let (mut torn, mut asked) = (lanes.clone(), 0);
        for many in [MORE, MOST] {
            let (more, told) = ask(many, &torn);
            for (&l, told) in torn.iter().zip(told.chunks(more)) {
                out[l] = told.iter().fold(out[l] * asked as f32, |a, v| a + *v) / (asked + more) as f32;
            }
            asked += more;
            torn.retain(|&l| (1e-4..LITTLE).contains(&out[l].y));
            if torn.is_empty() {
                break;
            }
        }
        for l in lanes {
            out[l] *= ((1.0 - SLIVER / out[l].y.max(1e-6)) / (1.0 - SLIVER)).max(0.0);
        }
        V3x8::from_lanes(|l| out[l])
    }

    /// Where line `i` of a pixel runs: its instant, its place in the pixel, and the
    /// share of the lamp within its end and the turn around the lamp's middle.
    /// The first go anywhere, so that together they miss little. Of a lamp among
    /// twigs all pixels see the same small part: would each go on looking at points
    /// of its own, some found more of it than others, and the disc were torn. So all
    /// look at the same ones. Only of a large lamp those would show one by one.
    fn spread(&self, seed: u32, i: u32, pixel: f32) -> [f32; 5] {
        let [s, px, py, far, turn] = evenly(seed, i);
        if i < RAYS as u32 {
            return [s, px, py, far, turn];
        }
        let [.., within, around] = evenly(POINTS, i);
        let apart = 2.0 * (self.area / MORE as f32).sqrt() / pixel;
        let loose = ((apart - CLOSE[0]) / (CLOSE[1] - CLOSE[0])).clamp(0.0, 1.0);
        let mix = |fixed: f32, own: f32| (fixed + loose * own).fract();
        [s, px, py, mix(within, far), mix(around, turn)]
    }

    /// Number `i` of the lines by which the pixel in lane `l` of `c` sees the
    /// thing, all around the place and the instant that this looks at, or the one in
    /// their middle.
    fn sight_to(&self, c: &Seen, l: usize, seed: u32, i: Option<u32>, pixel: f32) -> Sight {
        let (rx, ry) = self.image.pupil;
        let [s, px, py, far, turn] = i.map_or([0.5, 0.5, 0.5, 0.0, 0.0], |i| self.spread(seed, i, pixel));
        // A disc that stands still is cut all along the exposure by what moves, in
        // every row alike.
        let (of, side) = (self.when.of as f32, pixel / (self.when.of as f32).sqrt());
        let s = if self.when.turn.is_some() { s } else { self.image.s + (s - 0.5) / of };
        let x = c.x.to_array()[l] + (px - 0.5) * side / self.image.blur.0;
        let y = c.y.to_array()[l] + (py - 0.5) * side / self.image.blur.1;
        let (sin, cos) = (turn * TAU).sin_cos();
        let (o, to) = self.line(self.image.eye.point(v3(x * rx, y * ry, 0.0)), (self.face[1] * cos + self.face[2] * sin) * far.sqrt());
        let sight = Sight::to_light(o, to.norm(), to.len(), self.goal, s, combine(seed, i.unwrap_or(0)));
        Sight { lens: true, ..sight }
    }

    /// What gets through along each.
    fn left(&self, r: &Prepared, mut sights: Vec<Sight>, m: &mut Machine) -> Vec<V3> {
        let mut all: Vec<&mut Sight> = sights.iter_mut().collect();
        r.matter.dim(m, &mut all);
        if self.goal == Goal::Sun {
            r.dim_sun(m, &mut all);
        }
        sights.iter_mut().for_each(|s| r.clouds.dim(s));
        sights.into_iter().map(|s| s.left).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bokeh::{instants, Bokeh};
    use crate::camera;
    use em_base::sampler::Sampler8;
    use em_base::Ix8;
    use em_scene::{Item, Material};
    use std::sync::Arc;

    /// A camera at the origin focused at 100 cm and one lamp at `c`.
    fn scene(c: V3, r: f32, fstop: f32) -> Scene {
        let camera = Camera { xf: [Xf::ID; 2], fstop, focal: 85.0, ..Camera::default() };
        let light = Light::new(LightShape::Sphere { c, r }, V3::ONE);
        let item = Item {
            shape: Arc::new(em_geo::Shape::new(em_geo::shapes::sphere(r, 8))),
            xf: [Xf::translate(c); 2],
            materials: vec![Arc::new(Material::default())],
            id: 1,
            light: Some(0),
            no_shadow: false,
            off_camera: false,
        };
        Scene { items: vec![item], lights: vec![light], camera, ..Scene::default() }
    }

    /// Share of a pixel's camera rays that end on the lamp.
    fn found(sc: &Scene, w: usize, h: usize, x: f32, y: f32) -> f32 {
        let LightShape::Sphere { c, r } = sc.lights[0].shape else { unreachable!() };
        let lens = Lens::new(&sc.camera);
        let (mut hit, mut all) = (0.0, 0.0);
        for i in 0..20_000 {
            let index = Ix8::from_array(std::array::from_fn(|l| i * 8 + l as i32));
            let q = Sampler8 { seed: Ix8::splat(5), index };
            let ray = camera::rays(&sc.camera, &lens, w, h, (Fx8::splat(x), Fx8::splat(y)), &q);
            for l in 0..LANES {
                let (o, d, t) = (ray.o.lane(l), ray.d.lane(l), ray.weight.to_array()[l]);
                all += t;
                if (c - o - d * (c - o).dot(d)).len2() < r * r {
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
            // Two thirds the size of its blur.
            (v3(-20.0, 5.0, -300.0), 2.0, 2.8),
        ] {
            let sc = scene(c, r, fstop);
            assert!(Bokeh::new(&sc, None, w).draws(0), "{c:?} should be drawn");
            let spot = Spot::of_lamp(&sc, 0, 0.5).unwrap();
            let lens = Lens::new(&sc.camera);
            // From the middle of the disc to its rim.
            for k in [0.0, 0.5, 0.8, 0.97] {
                let (x, y) = (spot.image.x + spot.image.blur.0 * k * 0.6, spot.image.y - spot.image.blur.1 * k * 0.8);
                let (px, py) = ((x + 1.0) * w as f32 * 0.5, h as f32 * 0.5 - y * w as f32 * 0.5);
                let want = found(&sc, w, h, px - 0.5, py - 0.5);
                let got = spot.shine(&lens, &sc.camera, Fx8::splat(x), Fx8::splat(y), 2.0 / w as f32).share.lane(0).y;
                assert!((got / want - 1.0).abs() < 0.1, "{c:?} at {k}: {got} for {want}");
            }
        }
    }

    /// Out of focus the sun is as bright as if paths had to find it, and in
    /// focus it is left to them.
    #[test]
    fn drawn_suns_are_as_bright_as_found_ones() {
        let (w, h) = (960, 540);
        let light = Light::new(LightShape::Sun { dir: v3(0.08, 0.05, -1.0).norm(), angle: 0.004_65 }, V3::ONE);
        let camera = |fstop: f32| Camera { xf: [Xf::ID; 2], fstop, focal: 85.0, ..Camera::default() };
        let sc = Scene { camera: camera(2.0), ..Scene::default() };
        assert!(Bokeh::new(&sc, Some(light.clone()), w).draws_sun());
        assert!(!Bokeh::new(&Scene { camera: camera(22.0), ..Scene::default() }, Some(light.clone()), w).draws_sun());
        let spot = Spot::of_sun(&sc.camera, &light, 0.5).unwrap();
        let lens = Lens::new(&sc.camera);
        // A ball far away that looks as large.
        let far = 1e6;
        let LightShape::Sun { dir, angle } = light.shape else { unreachable!() };
        let ball = Scene { lights: vec![Light::new(LightShape::Sphere { c: dir * far, r: angle * far }, V3::ONE)], ..sc.clone() };
        for k in [0.0, 0.6, 0.95] {
            let (x, y) = (spot.image.x + spot.image.blur.0 * k * 0.6, spot.image.y - spot.image.blur.1 * k * 0.8);
            let (px, py) = ((x + 1.0) * w as f32 * 0.5, h as f32 * 0.5 - y * w as f32 * 0.5);
            let want = found(&ball, w, h, px - 0.5, py - 0.5);
            let got = spot.shine(&lens, &sc.camera, Fx8::splat(x), Fx8::splat(y), 2.0 / w as f32).share.lane(0).y;
            assert!((got / want - 1.0).abs() < 0.1, "at {k}: {got} for {want}");
        }
    }

    /// Neither light nor its spread is lost where the errors of the lens or
    /// the pixels are as large as the blur.
    #[test]
    fn lamps_almost_in_focus_are_as_large_and_bright_as_found_ones() {
        let (w, h) = (960, 540);
        let pixel = 2.0 / w as f32;
        for (c, r, fstop) in [(v3(12.0, 4.0, -125.0), 0.12, 2.8), (v3(-9.0, 5.0, -101.0), 0.012, 4.0), (v3(1.0, 1.0, -160.0), 0.3, 5.6)] {
            let sc = scene(c, r, fstop);
            assert!(Bokeh::new(&sc, None, w).draws(0), "{c:?} should be drawn");
            let lens = Lens::new(&sc.camera);
            let spot = Spot::of_lamp(&sc, 0, 0.5).unwrap().eased(&lens, pixel);
            let drawn = lens.with_errors(spot.flaws);
            let (mx, my) = ((spot.image.x + 1.0) / pixel, h as f32 * 0.5 - spot.image.y / pixel);
            let far = (spot.reach() / pixel) as i32 + 6;
            // Sum and mean square distance from the middle, by both ways.
            let (mut got, mut want) = ((0.0, 0.0), (0.0, 0.0));
            for (i, j) in (-far..=far).flat_map(|j| (-far..=far).map(move |i| (i, j))) {
                let (px, py) = ((mx as i32 + i) as f32, (my as i32 + j) as f32);
                let d2 = (px + 0.5 - mx).powi(2) + (py + 0.5 - my).powi(2);
                let at = |(x, y): (f32, f32)| {
                    let (x, y) = (Fx8::splat((px + x) * pixel - 1.0), Fx8::splat((h as f32 * 0.5 - py - y) * pixel));
                    spot.shine(&drawn, &sc.camera, x, y, pixel).share.lane(0).y
                };
                let whens = instants(0.0);
                let a = whens.iter().map(|w| at(w.at)).sum::<f32>() / whens.len() as f32;
                let b = found(&sc, w, h, px, py);
                (got.0, got.1, want.0, want.1) = (got.0 + a, got.1 + a * d2, want.0 + b, want.1 + b * d2);
            }
            let [size, wanted] = [got, want].map(|s| (s.1 / s.0).sqrt());
            assert!((got.0 / want.0 - 1.0).abs() < 0.08, "{c:?}: light {} for {}", got.0, want.0);
            assert!((size / wanted - 1.0).abs() < 0.2, "{c:?}: size {size} for {wanted}");
        }
    }

    /// Pulling the focus past a lamp changes its disc bit by bit: neither how much
    /// brighter its middle is than its rim, nor the colour there, ever jumps.
    #[test]
    fn a_disc_never_jumps_on_its_way_out_of_focus() {
        let pixel = 2.0 / 1280.0;
        let shape = |depth: f32| {
            let mut sc = scene(v3(0.3, 0.2, -depth), 0.05, 1.4);
            sc.camera.focus = [200.0; 2];
            let lens = Lens::new(&sc.camera);
            let spot = Spot::of_lamp(&sc, 0, 0.5).unwrap().eased(&lens, pixel);
            let lens = lens.with_errors(spot.flaws);
            let at = |k: f32| spot.shine(&lens, &sc.camera, Fx8::splat(spot.image.x + k * spot.reach()), Fx8::splat(spot.image.y), pixel).share.lane(0);
            // Means over the middle and over a ring: what is between the marks of the glass.
            let mean = |from: f32, to: f32| (0..96).map(|i| at(from + (to - from) * (i as f32 + 0.5) / 96.0)).fold(V3::ZERO, |a, b| a + b) / 96.0;
            let (middle, ring, rim) = (mean(-0.3, 0.3), mean(0.6, 0.85), mean(0.9, 1.1));
            [middle.y / ring.y, rim.x / rim.y, rim.z / rim.y]
        };
        // Discs of 3 to 30 pixels, every one 2 % larger than the last: no step is
        // unlike the one before it.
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
        // Behind the focus the middle is brighter, in front of it the rim.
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
}
