//! Small lamps far out of focus.
//!
//! A path finds such a lamp only if it leaves through the one spot of the
//! pupil that sees it, which almost none do: the discs of city lights stay
//! speckled at any affordable number of samples. But their image is known.
//! Every point of the film sees the lamp through one small patch of the
//! pupil; here that patch is computed, checked against the outline of the
//! pupil and tested for things in the way. Paths ignore these lamps until
//! they have met a surface, so nothing is counted twice.

use crate::lens::Lens;
use crate::matter::Sight;
use crate::media;
use crate::prepare::Prepared;
use em_base::hash::{self, Rng};
use em_base::{par, v3, Fx8, Ix8, V3x8, Xf, LANES, V3};
use em_field::Machine;
use em_geo::Ray;
use em_scene::{Camera, LightShape, Scene};
use std::f32::consts::PI;

/// Largest image of a lamp, relative to its blur disc, that is drawn here;
/// anything larger is found by paths often enough.
const SMALL: f32 = 0.75;
/// Smallest blur radius worth drawing, half-widths of the picture.
const BLURRED: f32 = 0.004;
/// Instants during the exposure, each with its own rays per pixel.
const INSTANTS: usize = 4;
/// Points of a lamp that each of them asks for.
const POINTS: usize = 4;
/// Points one after the other this far around a circle never line up.
const GOLDEN: f32 = 2.399_963_2;

/// The lamps of a scene that are drawn instead of found.
#[derive(Default)]
pub struct Bokeh {
    lamps: Vec<usize>,
    drawn: Vec<bool>,
}

/// Image of one lamp at one instant.
struct Spot {
    /// Ideal image, displacement per pupil radius, area of the lamp's image.
    x: f32,
    y: f32,
    blur: (f32, f32),
    area: f32,
    /// Radius of the disc on the film.
    reach: f32,
    light: V3,
    /// Lens and shutter time; the lamp as centre and half-axes.
    eye: Xf,
    s: f32,
    lamp: [V3; 3],
    /// A ray keeps the point it is focused on if its start on the pupil moves
    /// by this much for every step of its end on the lamp.
    slip: f32,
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
        LightShape::Sun { .. } | LightShape::Portal { .. } => return None,
    })
}

impl Spot {
    fn new(scene: &Scene, item: usize, s: f32) -> Option<Spot> {
        let (cam, it) = (&scene.camera, &scene.items[item]);
        let eye = cam.xf[0].lerp(&cam.xf[1], s);
        // Lights are given where they stand when the shutter opens.
        let moved = it.xf[0].lerp(&it.xf[1], s) * it.xf[0].inverse();
        let back = moved.inverse();
        let (lamp, area) = face(&scene.lights[it.light? as usize].shape, back.point(eye.o))?;
        let lamp = [moved.point(lamp[0]), moved.vector(lamp[1]), moved.vector(lamp[2])];
        let q = eye.inverse().point(lamp[0]);
        let depth = -q.z;
        if depth < cam.focal * 0.2 {
            return None;
        }
        let film = 1.0 / (depth * cam.half_width());
        let focus = cam.focus[0] + (cam.focus[1] - cam.focus[0]) * s;
        let spread = (1.0 / focus - 1.0 / depth) / cam.half_width();
        let (rx, ry) = cam.pupil_axes();
        let blur = (rx * spread, ry * spread);
        // The lamp's face, projected onto a plane parallel to the film.
        let area = area * film * film * q.len() / depth;
        let reach = blur.0.abs().max(blur.1.abs());
        let slip = focus / (focus - depth);
        Some(Spot { x: q.x * film, y: q.y * film, blur, area, reach, light: V3::ZERO, eye, s, lamp, slip })
    }

    /// Is the lamp's image small against its blur, and the blur worth it?
    fn drawable(&self, lens: &Lens, film: f32) -> bool {
        let size = self.lamp[1].len().max(self.lamp[2].len()) * film;
        let blur = self.blur.0.abs().min(self.blur.1.abs());
        size < SMALL * blur && blur > BLURRED + 5.0 * lens.worst()
    }
}

impl Bokeh {
    pub fn new(scene: &Scene) -> Bokeh {
        let lens = Lens::new(&scene.camera);
        let drawn: Vec<bool> = (0..scene.items.len())
            .map(|i| {
                !scene.camera.panorama
                    && !scene.items[i].off_camera
                    && Spot::new(scene, i, 0.5).is_some_and(|s| {
                        let depth = (s.lamp[0] - s.eye.o).len();
                        s.drawable(&lens, 1.0 / (depth * scene.camera.half_width()))
                    })
            })
            .collect();
        Bokeh { lamps: (0..drawn.len()).filter(|&i| drawn[i]).collect(), drawn }
    }

    /// Is this item's direct image drawn here rather than found by paths?
    #[inline(always)]
    pub fn draws(&self, item: u32) -> bool {
        self.drawn[item as usize]
    }

    /// Light that the drawn lamps put on a `w` by `h` film.
    pub fn draw(&self, r: &Prepared, w: usize, h: usize) -> Vec<V3> {
        let mut out = vec![V3::ZERO; w * h];
        let cam = &r.scene.camera;
        let lens = Lens::new(cam);
        let mut spots = vec![];
        for &i in &self.lamps {
            for k in 0..INSTANTS {
                let Some(mut spot) = Spot::new(r.scene, i, (k as f32 + 0.5) / INSTANTS as f32) else { continue };
                let to = spot.lamp[0] - spot.eye.o;
                let (light, _) = r.lights.hit(r.scene.items[i].light.expect("a lamp"), spot.eye.o, to.norm(), to.len());
                let haze = r.scene.haze.map_or(V3::ONE, |h| media::haze(&h, spot.eye.o, to.norm(), to.len(), 0.5).0);
                let air = r.sky.as_ref().map_or(V3::ONE, |s| s.between(to.norm(), to.len()).1);
                spot.light = light * haze * air / INSTANTS as f32;
                if spot.light.luma() > 0.0 {
                    spots.push((k, spot));
                }
            }
        }
        if spots.is_empty() {
            return out;
        }
        let pixel = 2.0 / w as f32;
        par::chunks_mut(&mut out, w, |row, line| {
            let mut machine = Machine::default();
            for (k, spot) in &spots {
                // Each instant looks through another part of the pixel.
                let (jx, jy) = ((*k as f32 + 0.5) / INSTANTS as f32, [0.375, 0.875, 0.125, 0.625][k % 4]);
                let hy = h as f32 / w as f32 - (row as f32 + jy) * pixel;
                let reach = spot.reach + lens.worst() + 2.0 * pixel + spot.area.sqrt();
                if (hy - spot.y).abs() > reach * 1.05 {
                    continue;
                }
                let at = |x: f32| (((x + 1.0) / pixel).max(0.0) as usize).min(w);
                let (a, b) = (at(spot.x - reach * 1.05), at(spot.x + reach * 1.05));
                let mut x = a;
                while x < b {
                    let n = LANES.min(w - x);
                    let steps = Fx8::from_array(std::array::from_fn(|l| (x + l) as f32 + jx));
                    let c = spot.shine(&lens, cam, steps * pixel - 1.0, Fx8::splat(hy), pixel);
                    if c.share.max_comp().gt(Fx8::zero()).any() {
                        let seed = Ix8::from_array(std::array::from_fn(|l| (row * w + x + l) as i32));
                        let clear = spot.unblocked(r, &c, seed, *k as u32, n, &mut machine);
                        let light = c.share * V3x8::splat(spot.light) * clear;
                        light.to_lanes().iter().zip(&mut line[x..]).for_each(|(l, o)| *o += *l);
                    }
                    x += LANES;
                }
            }
        });
        out
    }
}

/// How eight points of the film see a lamp.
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
        let q = (hx * bend - self.x, hy * bend - self.y);
        // The patch is as large as the lamp's image, blurred by the pixel.
        let soft = ((self.area / PI).sqrt()).hypot(pixel * 0.6) / self.blur.0.abs().min(self.blur.1.abs());
        let soft = Fx8::splat(soft);
        let whole = Fx8::from_array(h2.to_array().map(|h| 1.0 / lens.area(h.sqrt())));
        let of = |c: usize| {
            let (x, y, spread) = lens.trace_back(c, q, self.blur, h2);
            (lens.open(x, y, hx, hy, soft) * self.area / spread.max(Fx8::splat(1e-12)) * whole, x, y)
        };
        let (r, g, b) = (of(0), of(1), of(2));
        Seen { share: V3x8::new(r.0, g.0, b.0), x: g.1, y: g.2 }
    }

    /// From the pupil to the lamp, `end` away from its centre. All such lines
    /// that belong to one place on the film meet where it is focused, so that
    /// edges there are as sharp before the lamp as before anything else.
    fn line(&self, start: V3, end: V3) -> (V3, V3) {
        let o = start + end * self.slip;
        (o, self.lamp[0] + end - o)
    }

    /// What reaches the pupil points of `c` of the lamp's light.
    fn unblocked(&self, r: &Prepared, c: &Seen, seed: Ix8, k: u32, n: usize, m: &mut Machine) -> V3x8 {
        let (rx, ry) = r.scene.camera.pupil_axes();
        let (x, y, seed) = (c.x.to_array(), c.y.to_array(), seed.to_array());
        let lit = c.share.max_comp().to_array();
        let mut out = [V3::ZERO; LANES];
        for l in (0..n).filter(|&l| lit[l] > 0.0) {
            let mut rng = Rng::new(hash::combine(seed[l] as u32, k));
            let start = self.eye.point(v3(x[l] * rx, y[l] * ry, 0.0));
            // The same points everywhere, evenly spread over the lamp: where
            // an edge crosses it, its light fades in steps too small to see,
            // while points drawn by lot would leave a ragged line. Even the
            // last hundredth of a lamp is brighter than what surrounds it.
            for i in (0..POINTS).map(|i| i * INSTANTS + k as usize) {
                let far = ((i as f32 + 0.5) / (POINTS * INSTANTS) as f32).sqrt();
                let (sin, cos) = (i as f32 * GOLDEN).sin_cos();
                let (o, to) = self.line(start, (self.lamp[1] * cos + self.lamp[2] * sin) * far);
                let ray = Ray { o, d: to.norm(), tmin: 0.0, tmax: to.len() * 0.9999 };
                let mut sight = Sight::new(ray, self.s);
                r.matter.dim(m, &mut [&mut sight]);
                if !sight.is_dark() {
                    let through = |t: V3, v| t * media::volume(v, m, &ray, r.scene.time, &mut rng).0;
                    out[l] += r.scene.volumes.iter().fold(sight.left, through) / POINTS as f32;
                }
            }
        }
        V3x8::from_lanes(|l| out[l])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera;
    use em_base::sampler::Sampler8;
    use em_scene::{Item, Light, Material};
    use std::sync::Arc;

    /// A camera at the origin focused at 100 cm and one lamp at `c`.
    fn scene(c: V3, r: f32, fstop: f32) -> Scene {
        let camera = Camera { xf: [Xf::ID; 2], fstop, focal: 85.0, ..Camera::default() };
        let light = Light { shape: LightShape::Sphere { c, r }, emit: V3::ONE, focus: 0.0 };
        let item = Item {
            shape: Arc::new(em_geo::Shape::new(em_geo::shapes::sphere(r, 8))),
            xf: [Xf::translate(c); 2],
            materials: vec![Arc::new(Material::default())],
            id: 1,
            light: Some(0),
            no_shadow: true,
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
            assert!(Bokeh::new(&sc).draws(0), "{c:?} should be drawn");
            let spot = Spot::new(&sc, 0, 0.5).unwrap();
            let lens = Lens::new(&sc.camera);
            // From the middle of the disc to its rim.
            for k in [0.0, 0.5, 0.8, 0.97] {
                let (x, y) = (spot.x + spot.blur.0 * k * 0.6, spot.y - spot.blur.1 * k * 0.8);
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
            let spot = Spot::new(&sc, 0, 0.5).unwrap();
            let there = |end: V3| {
                let (o, to) = spot.line(v3(1.1, -0.7, 0.0), end);
                assert!((o + to - spot.lamp[0] - end).len() < 1e-3);
                o + to * ((-sc.camera.focus[0] - o.z) / to.z)
            };
            let spread = |e: V3| (there(e) - there(V3::ZERO)).len() / e.len();
            assert!([spot.lamp[1], spot.lamp[2], spot.lamp[1] * -0.5].iter().all(|e| spread(*e) < 0.01), "{c:?}");
        }
    }

    #[test]
    fn lamps_in_focus_are_left_to_the_paths() {
        assert!(!Bokeh::new(&scene(v3(0.0, 0.0, -103.0), 1.0, 1.8)).draws(0));
        assert!(!Bokeh::new(&scene(v3(0.0, 0.0, -400.0), 2.0, 16.0)).draws(0));
    }
}
