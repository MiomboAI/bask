//! What the glasses of a lens leave in the disc of something small far out of focus.

use super::dust::{Dust, Speck};
use super::polish::{Place, Polish};
use super::ridges::{Ridges, Table};
use super::rings::{self, Rings};
use super::{dust, Lens};
use em_base::{Fx8, V3x8};
use em_scene::Make;
use std::sync::{Arc, Mutex};

/// The glasses of a lens, looked at closely.
pub struct Surface {
    ridges: Table,
    polish: Place,
    dust: Vec<Speck>,
}

/// Those of the last few lenses. A film hardly has more.
static KNOWN: Mutex<Vec<(Make, Arc<Surface>)>> = Mutex::new(vec![]);
const MOST: usize = 8;

impl Surface {
    pub fn of(make: &Make) -> Arc<Surface> {
        let mut known = KNOWN.lock().expect("nobody fails while looking at a lens");
        if let Some((_, it)) = known.iter().find(|k| k.0 == *make) {
            return it.clone();
        }
        let it = Arc::new(Surface { ridges: Table::new(make), polish: Place::new(make), dust: dust::specks(make) });
        if known.len() == MOST {
            known.remove(0);
        }
        known.push((*make, it.clone()));
        it
    }
}

/// Rings from its iris and from the mould of a glass, marks of polishing, and dust:
/// all of that in one disc.
pub struct Marks {
    /// Radius of the pupil, by that at f/2, or by one that is as much wider than that of
    /// the lens itself goes (`Make::slow`).
    stop: f32,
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
        let (uneven, clear) = self.polish.at((px, py), (hx, hy));
        let rings = (self.ridges.at((gx * gx + gy * gy).sqrt()) - V3x8::one()) * clear + V3x8::one();
        // Coma gathers more light on the side of a disc that is further out, and glasses
        // that do not sit quite straight do so on one side of all.
        let [tx, ty] = make.slanted;
        let slant = x * (hx * make.coma + tx) + y * (hy * make.coma + ty) + 1.0;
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
        Marks { stop, rings: Rings::new(per_stop, soft), ridges: Ridges::new(&s.ridges, number, wide), polish: Polish::new(&s.polish, number, wide), dust: Dust::new(&s.dust, number, wide) }
    }
}
