//! The image of a small thing at one instant: which places on the film see it
//! through which part of the pupil.

use super::SMALL;
use crate::camera::stretch;
use crate::frame::Overlay;
use crate::lens::Lens;
use crate::matter::{Goal, Sight};
use crate::prepare::Prepared;
use em_base::hash::{self, Rng};
use em_base::{v3, Fx8, Ix8, V3x8, Xf, LANES, V3};
use em_field::Machine;
use em_scene::{Camera, LightShape, Scene};
use std::f32::consts::PI;
use std::ops::Range;

/// Smallest blur radius worth drawing, half-widths of the picture.
const BLURRED: f32 = 0.004;
/// Different points of a lamp that instants ask for, and how many each.
const TURNS: usize = 4;
const POINTS: usize = 4;
/// Points one after the other this far around a circle never line up.
const GOLDEN: f32 = 2.399_963_2;

/// How a point of the world shows on the film at one instant.
pub(super) struct Image {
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
    s: f32,
    /// Distances to the point and to what is in focus.
    depth: f32,
    focus: f32,
}

impl Image {
    /// Nothing for what is behind the lens or almost touches it.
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
        let k = stretch(cam.distortion, Fx8::splat(ideal.0.powi(2) + ideal.1.powi(2))).lane(0);
        let (x, y) = (ideal.0 * k, ideal.1 * k);
        let larger = 1.0 / (3.0 * cam.distortion.min(0.0) * (x * x + y * y) + 1.0).max(0.1);
        Some(Image { x, y, ideal, blur, larger, scale, square, eye, s, depth, focus })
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
    /// Number of the instant, and where in a pixel it is looked at.
    pub instant: u32,
    pub at: (f32, f32),
    /// Drawn as by a lens without errors.
    pub plain: bool,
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
        Spot { image, face, goal: Goal::Place, area, light: V3::ZERO, cover: 0.0, instant: 0, at: (0.5, 0.5), plain: false, open: false }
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

    /// Something of `area` square cm around `c`, in a picture with pixels of
    /// this size. It may be in focus: a blur that is not large against the
    /// thing, a pixel and the errors of the lens is replaced by one that is,
    /// and that spreads the light as far as all of them do together.
    pub fn of_speck(image: Image, c: V3, area: f32, lens: &Lens, pixel: f32) -> Spot {
        let mut spot = Spot::new(image, [c, V3::ZERO, V3::ZERO], area);
        let (blur, own) = (spot.least_blur(), spot.radius(pixel));
        let (shift, rest) = lens.near_focus(spot.image.x.powi(2) + spot.image.y.powi(2));
        spot.plain = blur < needed(lens);
        let widened = |b: f32| match spot.plain {
            true => (b + shift, own.hypot(rest)),
            false => (b, own),
        };
        let large = |(b, own): (f32, f32)| {
            if own > SMALL * b.abs() { ((b * b + own * own) / (1.0 + SMALL * SMALL)).sqrt().copysign(b) } else { b }
        };
        spot.image.blur = (large(widened(spot.image.blur.0)), large(widened(spot.image.blur.1)));
        spot
    }

    fn least_blur(&self) -> f32 {
        self.image.blur.0.abs().min(self.image.blur.1.abs())
    }

    /// Radius of the sharp image, as pixels see it.
    fn radius(&self, pixel: f32) -> f32 {
        (self.area / PI).sqrt().hypot(pixel * 0.6)
    }

    /// Is the image so small against its blur that paths would miss it, and
    /// the blur worth it?
    pub fn is_lost(&self, lens: &Lens) -> bool {
        let turned = self.image.depth / (self.face[0] - self.image.eye.o).len();
        let size = self.face[1].len().max(self.face[2].len()) * self.image.scale * turned;
        size < SMALL * self.least_blur() && self.least_blur() > needed(lens)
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

    /// Lay it over one row of a picture that is `h` rows high.
    pub fn draw(&self, r: &Prepared, lens: &Lens, row: usize, line: &mut [Overlay], h: usize, m: &mut Machine) {
        let w = line.len();
        let pixel = 2.0 / w as f32;
        let hy = h as f32 / w as f32 - (row as f32 + self.at.1) * pixel;
        let far = self.bounds(lens, pixel);
        if (hy - self.image.y).abs() > far {
            return;
        }
        let at = |x: f32| (((x + 1.0) / pixel).max(0.0) as usize).min(w);
        for x in (at(self.image.x - far)..at(self.image.x + far + pixel)).step_by(LANES) {
            let n = LANES.min(w - x);
            let steps = Fx8::from_array(std::array::from_fn(|l| (x + l) as f32 + self.at.0));
            let c = self.shine(lens, &r.scene.camera, steps * pixel - 1.0, Fx8::splat(hy), pixel);
            if !c.share.max_comp().gt(Fx8::zero()).any() {
                continue;
            }
            let seed = Ix8::from_array(std::array::from_fn(|l| (row * w + x + l) as i32));
            let seen = if self.open { c.share } else { c.share * self.unblocked(r, &c, seed, n, m) };
            let (light, hides) = ((seen * V3x8::splat(self.light)).to_lanes(), seen.to_lanes());
            for (l, o) in line[x..x + n].iter_mut().enumerate() {
                o.light += light[l];
                o.left *= (1.0 - self.cover * hides[l].y).max(0.0);
            }
        }
    }
}

/// Blur radius against which the errors of a lens are small.
fn needed(lens: &Lens) -> f32 {
    BLURRED + 5.0 * lens.worst()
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
        // Without errors all colours go the same way.
        let share = if self.plain { V3x8::gray(g.0) } else { V3x8::new(of(0).0, g.0, of(2).0) };
        Seen { share, x: g.1, y: g.2 }
    }

    /// From the pupil to the thing, `end` away from its centre. All such lines
    /// that belong to one place on the film meet where it is focused, so that
    /// edges there are as sharp before the thing as before anything else.
    fn line(&self, start: V3, end: V3) -> (V3, V3) {
        let slip = self.image.focus / (self.image.focus - self.image.depth);
        let o = if end == V3::ZERO { start } else { start + end * slip };
        (o, self.face[0] + end - o)
    }

    /// What reaches the pupil points of `c` of the thing's light.
    fn unblocked(&self, r: &Prepared, c: &Seen, seed: Ix8, n: usize, m: &mut Machine) -> V3x8 {
        let (rx, ry) = r.scene.camera.pupil_axes();
        let (x, y, seed) = (c.x.to_array(), c.y.to_array(), seed.to_array());
        let lit = c.share.max_comp().to_array();
        // To a speck every line is the same.
        let points = if self.face[1] == V3::ZERO { 1 } else { POINTS };
        let mut sights = Vec::with_capacity(LANES * points);
        for l in (0..n).filter(|&l| lit[l] > 0.0) {
            let mut rng = Rng::new(hash::combine(seed[l] as u32, self.instant));
            let start = self.image.eye.point(v3(x[l] * rx, y[l] * ry, 0.0));
            // The same points everywhere, evenly spread over the lamp: where
            // an edge crosses it, its light fades in steps too small to see,
            // while points drawn by lot would leave a ragged line. Even the
            // last hundredth of a lamp is brighter than what surrounds it.
            for i in (0..points).map(|i| i * TURNS + self.instant as usize % TURNS) {
                let far = ((i as f32 + 0.5) / (POINTS * TURNS) as f32).sqrt();
                let (sin, cos) = (i as f32 * GOLDEN).sin_cos();
                let (o, to) = self.line(start, (self.face[1] * cos + self.face[2] * sin) * far);
                let sight = Sight::to_light(o, to.norm(), to.len(), self.goal, self.image.s, rng.u32());
                sights.push((l, Sight { lens: true, ..sight }));
            }
        }
        r.matter.dim(m, &mut sights.iter_mut().map(|s| &mut s.1).collect::<Vec<_>>());
        let mut out = [V3::ZERO; LANES];
        for (l, mut sight) in sights {
            r.clouds.dim(&mut sight);
            out[l] += sight.left / points as f32;
        }
        V3x8::from_lanes(|l| out[l])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bokeh::Bokeh;
    use crate::camera;
    use em_base::sampler::Sampler8;
    use em_scene::{Item, Light, Material};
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
                let b = (c - o).dot(d);
                all += t;
                if (c - o).len2() - b * b < r * r {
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
            assert!(Bokeh::new(&sc, w).draws(0), "{c:?} should be drawn");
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
        assert!(!Bokeh::new(&scene(v3(0.0, 0.0, -103.0), 1.0, 1.8), 960).draws(0));
        assert!(!Bokeh::new(&scene(v3(0.0, 0.0, -400.0), 2.0, 16.0), 960).draws(0));
    }
}
