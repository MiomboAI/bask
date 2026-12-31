//! What the glasses of a lens leave in the disc of something small far out of focus.

use super::dust::{Dust, Speck};
use super::polish::{Place, Polish};
use super::ridges::{Ridges, Table};
use super::rings::{self, Rings};
use super::strokes::{strokes, Stroke};
use super::{dust, Lens};
use em_base::{Fx8, V3x8};
use em_scene::Make;
use std::sync::{Arc, Mutex};

/// The glasses of a lens, looked at closely.
pub struct Surface {
    ridges: Table,
    polish: Place,
    dust: Vec<Speck>,
    strokes: Vec<Stroke>,
}

/// Those of the last few lenses. A film hardly has more.
static KNOWN: Mutex<Vec<(Make, Arc<Surface>)>> = Mutex::new(vec![]);
const MOST: usize = 8;
/// The least that is left on the darker side of a disc.
const DARKEST: f32 = 0.15;
/// And the most that its rim may have less than its middle.
const FADED: f32 = 0.6;
/// The zone along the rim of the pupil that sends its light elsewhere than the rest is as wide as this
/// power of the distance from the middle makes it: half of what it does is done from .957 on. That is
/// how wide the line is along the rims of three photographs where no dark one lies next to it.
const ZONE: i32 = 16;
/// What a lamp leaves of that at the very rim if its image is a disc's eighth: half. For images from
/// none to two fifths of the disc this is right to .05.
const ZONED: f32 = 8.0;

impl Surface {
    pub fn of(make: &Make) -> Arc<Surface> {
        let mut known = KNOWN.lock().expect("nobody fails while looking at a lens");
        if let Some((_, it)) = known.iter().find(|k| k.0 == *make) {
            return it.clone();
        }
        let it = Arc::new(Surface { ridges: Table::new(make), polish: Place::new(make), dust: dust::specks(make), strokes: strokes(make) });
        if known.len() == MOST {
            known.remove(0);
        }
        known.push((*make, it.clone()));
        it
    }
}

/// Rings from its iris and from the mould of a glass, marks of polishing, dust, hairs and
/// scratches: all of that in one disc.
pub struct Marks {
    /// Radius of the pupil, by that at f/2, or by one that is as much wider than that of
    /// the lens itself goes (`Make::slow`).
    stop: f32,
    /// How much nearer to the middle of the pupil the light of a wide lamp comes through on
    /// the whole than the middle of the patch that sees it.
    nearer: f32,
    dome: Dome,
    /// How much more light than on the whole there is at the very rim, all around.
    zone: f32,
    rings: Rings,
    ridges: Ridges,
    polish: Polish,
    dust: Dust,
}

impl Marks {
    /// What every colour has of its light so far `inside` the rim, where it would have
    /// the share `open` if all of it went straight.
    #[inline(always)]
    pub fn bent(&self, inside: V3x8, open: V3x8) -> V3x8 {
        self.rings.at(inside, open)
    }

    /// How much brighter than on the whole the glass makes it where light comes to
    /// `(hx, hy)` through the pupil point `(x, y)` of `lens`.
    pub fn at(&self, lens: &Lens, (x, y): (Fx8, Fx8), (hx, hy): (Fx8, Fx8)) -> V3x8 {
        let (px, py) = (x * self.stop, y * self.stop);
        let make = &lens.cam.make;
        let (gx, gy) = (px + hx * make.moulded, py + hy * make.moulded);
        let (rings, uneven) = (self.ridges.at((gx * gx + gy * gy).sqrt()), self.polish.at((px, py), (hx, hy)));
        // Coma gathers more light on the side of a disc that is further out, and glasses
        // that do not sit quite straight do so on one side of all.
        let [tx, ty] = make.slanted;
        let slant = x * (hx * make.coma + tx) + y * (hy * make.coma + ty);
        // What is left of that where it was cured on the whole comes from the outermost parts:
        // a line along the rim on one side, and a dim rim on the other.
        let ([out, ex, ey], far2) = (make.edged, x * x + y * y);
        let r2 = far2.min(Fx8::one());
        let r4 = r2 * r2;
        let edge = (x * (hx * out + ex) + y * (hy * out + ey)) * r4;
        // And what the outermost zone gathers all around, the rest has less.
        let zone = (r4.sq().sq() - 2.0 / (ZONE + 2) as f32) * self.zone;
        let slant = ((slant + edge) * self.nearer + zone + 1.0).max(Fx8::splat(DARKEST));
        let glass = rings * (uneven * slant * self.dome.at(far2) * self.dust.passes((px, py), (hx, hy)));
        // A perfect lens has none of that, but the iris is there even so.
        (V3x8::one() + (glass - V3x8::one()) * lens.cam.flaws).max(V3x8::zero())
    }
}

/// How much darker a disc gets from its middle outwards.
struct Dome {
    /// By the square of how far out in the pupil its light comes through, against what it has on
    /// the whole.
    fade: f32,
    /// Radius of the image of what makes it, as a share of its own.
    soft: f32,
    /// How much of the way to the rim of the pupil goes by the square, once some of that image is
    /// beyond it.
    late: f32,
}

impl Dome {
    /// Images are no larger than this where they are drawn whole. Nearer to the focus, where they
    /// are twice as large, a disc has the shape of what makes it and nothing else.
    const LARGE: f32 = 0.75;

    fn new(fade: f32, soft: f32) -> Dome {
        let (fade, left) = (fade.min(FADED), (2.0 - soft / Dome::LARGE).clamp(0.0, 1.0));
        let soft = soft.min(Dome::LARGE);
        Dome { fade: left * fade / (1.0 - 0.5 * fade), soft, late: (1.9 * soft - 0.65).clamp(0.0, 1.0) }
    }

    /// At the square of a distance from its middle.
    #[inline(always)]
    fn at(&self, far2: Fx8) -> Fx8 {
        // Light gets here from all points of the lamp, through a patch of the pupil as large as its
        // image. The mean square of how far out that is, exact while the patch lies within the
        // pupil and right to .03 as it leaves that, and 1 where the last of it does.
        let within = far2 + 0.5 * self.soft * self.soft;
        let edge = 1.0 - self.soft;
        let left = edge * edge + 0.5 * self.soft * self.soft;
        let on = ((far2.sqrt() - edge) / (2.0 * self.soft).max(1e-3)).max(Fx8::zero()).min(Fx8::one());
        let beyond = (on * (1.0 - self.late) + on * on * self.late) * (1.0 - left) + left;
        let mean = far2.gt(Fx8::splat(edge * edge)).select(beyond, within);
        // Half of the pupil lies within the root of a half.
        (mean * -1.0 + 0.5) * self.fade + 1.0
    }
}

impl Lens<'_> {
    /// How far beyond the rim of a disc, `blur` in radius, its light goes on, as a share
    /// of that.
    pub fn beyond(&self, blur: f32) -> f32 {
        rings::beyond(self.per_stop(blur))
    }

    /// A unit of Fresnel's integrals at the edge of the iris, as a share of the radius of a disc.
    pub fn unit(&self, blur: f32) -> f32 {
        1.0 / rings::unit(rings::number(self.per_stop(blur)))
    }

    /// Radius of a disc in millimetres on the film, over the stop.
    fn per_stop(&self, blur: f32) -> f32 {
        blur.abs() * 0.5 * self.cam.sensor / self.cam.fstop
    }

    /// The marks that it leaves in the disc of something small, `blur` in radius, whose
    /// own image is `soft` in radius, as a share of that of the disc.
    pub fn marks(&self, blur: f32, soft: f32) -> Marks {
        let per_stop = self.per_stop(blur);
        // The glasses stay the same when the iris closes.
        let stop = 2.0 * self.cam.make.slow() / self.cam.fstop;
        let number = rings::number(per_stop) / (stop * stop);
        let (wide, s) = (soft * stop, &self.surface);
        let fade = self.cam.make.fade / self.cam.fstop.powi(2);
        // A closed iris covers it. Before the focus its light is missing where it is too much behind it.
        let open = self.cam.make.widest.map_or(1.0, |stop| (stop / self.cam.fstop).min(1.0));
        let zone = self.cam.make.zone * blur.signum() * em_base::power(open, ZONE) / (1.0 + ZONED * soft);
        Marks { stop, nearer: 1.0 / (1.0 + soft * soft), dome: Dome::new(fade, soft), zone, rings: Rings::new(per_stop, soft), ridges: Ridges::new(&s.ridges, number, wide, stop), polish: Polish::new(&s.polish, number, wide), dust: Dust::new(&s.dust, &s.strokes, number, wide) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{Ix8, LANES};
    use em_scene::Camera;

    /// What is on the glasses stays there when the iris closes. The smaller disc of the same
    /// lamp shows the middle of the larger one.
    #[test]
    fn a_closed_iris_shows_the_middle_of_the_same_glasses() {
        for (ridges, zones) in [(1.2, 0.0), (0.0, 0.6)] {
            let make = Make { seed: 5, ridges, zones, polish: 1.5, dust: 3.0, widest: Some(4.0), slanted: [0.0; 2], coma: 0.0, ..Make::default() };
            let open = Camera { fstop: 4.0, make, ..Camera::default() };
            let closed = Camera { fstop: 8.0, ..open.clone() };
            let (large, small) = (Lens::new(&open), Lens::new(&closed));
            let (all, middle) = (large.marks(0.1, 0.04), small.marks(0.05, 0.08));
            let film = (Fx8::splat(0.4), Fx8::splat(-0.2));
            let points = (0..900).map(|i| ((i % 30) as f32 / 30.0 - 0.49, (i / 30) as f32 / 30.0 - 0.49)).filter(|(x, y)| x.hypot(*y) < 0.48);
            let seen: Vec<(f32, f32)> = points
                .map(|(x, y)| {
                    let of = |m: &Marks, l: &Lens, k: f32| m.at(l, (Fx8::splat(k * x), Fx8::splat(k * y)), film).lane(0).y;
                    (of(&all, &large, 1.0), of(&middle, &small, 2.0))
                })
                .collect();
            // Rings give each disc as much light as it has without them, so that one of the
            // two may be a little brighter.
            let mean = |of: &dyn Fn(&(f32, f32)) -> f32| seen.iter().map(of).sum::<f32>() / seen.len() as f32;
            let brighter = mean(&|v| v.1) / mean(&|v| v.0);
            let (off, uneven) = (mean(&|v| (v.1 / brighter - v.0).powi(2)).sqrt(), mean(&|v| (v.0 - 1.0).powi(2)).sqrt());
            assert!(off < 0.1 * uneven && uneven > 0.01 && (brighter - 1.0).abs() < 0.03, "{off} of {uneven}, {brighter}");
        }
    }

    /// What is left of coma near the rim of the pupil draws a line on one side of a disc and
    /// dims the other, and does nothing to the middle.
    #[test]
    fn a_rim_can_be_bright_on_one_side() {
        let film = (Fx8::splat(0.5), Fx8::zero());
        let make = Make { widest: Some(2.8), coma: 0.0, slanted: [0.0; 2], edged: [-1.2, 0.0, 0.0], polish: 0.0, dust: 0.0, ..Make::default() };
        let cam = Camera { fstop: 2.8, make, ..Camera::default() };
        let lens = Lens::new(&cam);
        let marks = lens.marks(0.1, 0.02);
        let of = |x: f32| marks.at(&lens, (Fx8::splat(x), Fx8::zero()), film).lane(0).y;
        let (towards, away, middle) = (of(-0.92), of(0.92), of(-0.4) - of(0.4));
        assert!((1.3..1.5).contains(&towards) && (0.5..0.7).contains(&away) && middle.abs() < 0.03, "{towards} {away} {middle}");
    }

    /// The outermost zone of a lens draws a line all around the discs behind the focus and takes
    /// light from the rim of those before it. A disc has no more light by that, and with the iris
    /// closed there is none of it.
    #[test]
    fn a_rim_can_be_bright_all_around() {
        let make = Make { widest: Some(2.8), coma: 0.0, slanted: [0.0; 2], fade: 0.0, zone: 0.5, polish: 0.0, dust: 0.0, ..Make::default() };
        let of = |fstop: f32, blur: f32, soft: f32, far: f32| {
            let cam = Camera { fstop, make, ..Camera::default() };
            let lens = Lens::new(&cam);
            let turns = Ix8::from_array(std::array::from_fn(|i| i as i32)).to_float() * (std::f32::consts::TAU / LANES as f32);
            let (sin, cos) = turns.sin_cos();
            lens.marks(blur, soft).at(&lens, (cos * far, sin * far), (Fx8::splat(0.5), Fx8::zero())).y.sum() / LANES as f32
        };
        let (behind, before) = ([0.6, 0.9, 0.99].map(|far| of(2.8, 0.1, 0.01, far)), of(2.8, -0.1, 0.01, 0.99));
        assert!((0.92..0.96).contains(&behind[0]) && (1.0..1.08).contains(&behind[1]) && (1.3..1.4).contains(&behind[2]) && (0.6..0.7).contains(&before), "{behind:?} {before}");
        let all = (0..2000).map(|i| ((i as f32 + 0.5) / 2000.0).sqrt()).map(|far| of(2.8, 0.1, 0.01, far)).sum::<f32>() / 2000.0;
        assert!((all - 1.0).abs() < 2e-3 && (of(4.0, 0.1, 0.01, 0.99) - 1.0).abs() < 5e-3, "{all}");
        // A wide lamp has that of all its points together.
        for soft in [0.05f32, 0.1, 0.2, 0.4] {
            let points = (0..4000).map(|i| (soft * ((i as f32 + 0.5) / 4000.0).sqrt(), i as f32 * 2.399_963)).map(|(r, turn)| (1.0 - r * turn.cos()).powi(2) + (r * turn.sin()).powi(2));
            let (sum, count) = points.filter(|r2| *r2 <= 1.0).fold((0.0, 0.0), |(sum, count), r2| (sum + r2.powi(8), count + 1.0));
            let (got, want) = (1.0 + (of(2.8, 0.1, soft, 1.0) - of(2.8, 0.1, soft, 0.3)) / 0.5, 1.0 + sum / count);
            assert!((got - want).abs() < 0.05, "{soft}: {got} for {want}");
        }
    }

    /// The dome of a wide lamp is that of all its points together.
    #[test]
    fn a_wide_lamp_has_a_flatter_dome() {
        for soft in [0.05f32, 0.2, 0.5, 0.75] {
            let dome = Dome::new(0.4, soft);
            for k in 0..20 {
                let far = (1.0 + soft) * k as f32 / 20.0;
                let points = (0..4000).map(|i| (soft * ((i as f32 + 0.5) / 4000.0).sqrt(), i as f32 * 2.399_963)).map(|(r, turn)| (far - r * turn.cos()).powi(2) + (r * turn.sin()).powi(2));
                let (sum, count) = points.filter(|r2| *r2 <= 1.0).fold((0.0, 0.0), |(sum, count), r2| (sum + r2, count + 1.0));
                let (got, want) = (dome.at(Fx8::splat(far * far)).lane(0), 1.0 + (0.5 - sum / count) * 0.4 / 0.8);
                assert!((got - want).abs() < 0.02, "{soft} at {far}: {got} for {want}");
            }
        }
    }

    /// Discs of lamps are darker towards the rim, on whichever side of the focus these are. At four
    /// fifths of the radius 40 of 77 photographs have less than .88 of the light of the middle, which
    /// is .95 of its code value, and one has more than 1.12 times that.
    #[test]
    fn discs_are_brightest_in_the_middle() {
        let (film, h2) = ((Fx8::splat(0.3), Fx8::splat(-0.2)), Fx8::splat(0.13));
        let turns = Ix8::from_array(std::array::from_fn(|i| i as i32)).to_float() * (std::f32::consts::TAU / LANES as f32);
        let (sin, cos) = turns.sin_cos();
        // Around a disc so many half-widths of the picture in radius.
        let out = |cam: &Camera, blur: f32| {
            let lens = Lens::new(cam);
            let (lens, marks) = (lens.with_errors(lens.shown(blur, 0.13)), lens.marks(blur, 0.1));
            let around = |far: f32| {
                let q = (cos * (far * blur), sin * (far * blur));
                let (x, y, wide) = lens.trace_back(1, q, (blur, blur), h2, Fx8::splat(0.1));
                (marks.at(&lens, (x, y), film).y / wide).sum()
            };
            around(0.8) / around(0.1)
        };
        // Lenses for three quarters of all photographs of lamps, by the numbers of a large sensor.
        let cameras = [(50.0, 1.6), (75.0, 2.7), (80.0, 2.9), (75.0, 3.3), (157.0, 4.2), (82.0, 8.4)];
        let all: Vec<f32> = (1..=40)
            .flat_map(|n| cameras.map(|(focal, fstop)| Camera { focal, fstop, ..Camera::default() }.with_lens(n)))
            .flat_map(|cam| [0.05, 0.09].map(|blur| out(&cam, blur)))
            .collect();
        let share = |of: &dyn Fn(f32) -> bool| all.iter().filter(|v| of(**v)).count() as f32 / all.len() as f32;
        let (darker, brighter) = (share(&|v| v < 0.88), share(&|v| v > 1.12));
        assert!((0.42..0.66).contains(&darker) && brighter < 0.03, "{darker} {brighter}");
        // The ordinary lens, wide open and closed, behind the focus and before it.
        let of = |fstop: f32, blur: f32| out(&Camera { fstop, ..Camera::default() }, blur);
        for blur in [0.1, -0.1] {
            assert!((0.75..0.93).contains(&of(1.8, blur)) && (0.95..1.03).contains(&of(8.0, blur)), "{blur}: {} {}", of(1.8, blur), of(8.0, blur));
        }
    }
}
