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
        let ([out, ex, ey], r2) = (make.edged, (x * x + y * y).min(Fx8::one()));
        let edge = (x * (hx * out + ex) + y * (hy * out + ey)) * (r2 * r2);
        let slant = ((slant + edge) * self.nearer + 1.0).max(Fx8::splat(DARKEST));
        let glass = rings * (uneven * slant * self.dust.passes((px, py), (hx, hy)));
        // A perfect lens has none of that, but the iris is there even so.
        (V3x8::one() + (glass - V3x8::one()) * lens.cam.flaws).max(V3x8::zero())
    }
}

impl Lens<'_> {
    /// How far beyond the rim of a disc, `blur` in radius, its light goes on, as a share
    /// of that.
    pub fn beyond(&self, blur: f32) -> f32 {
        rings::beyond(self.per_stop(blur))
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
        Marks { stop, nearer: 1.0 / (1.0 + soft * soft), rings: Rings::new(per_stop, soft), ridges: Ridges::new(&s.ridges, number, wide, stop), polish: Polish::new(&s.polish, number, wide), dust: Dust::new(&s.dust, &s.strokes, number, wide) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
