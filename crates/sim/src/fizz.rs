//! A drink that sparkles. Gas gathers in scratches of the glass and on whatever
//! lies in it. A bubble grows there until it is light enough to let go, and goes
//! on growing on its way up: the longer it has risen, the larger and the faster
//! it is.

use crate::banks::Banks;
use crate::bubbles::Bubble;
use crate::eddies::eddies;
use crate::vessel::Vessel;
use crate::Quat;
use em_base::hash::Rng;
use em_base::{v3, V3};
use std::collections::BTreeMap;
use std::f32::consts::TAU;

/// Spots per cm^2 from which one bubble rises after the other, and such where
/// one sits for a while before it lets go.
const SPRINGS: f32 = 0.2;
const PERCHES: f32 = 0.8;
/// Radius at which they let go of either, cm, and seconds from one to the next.
const LIGHT: (f32, f32) = (0.014, 0.021);
const HEAVY: (f32, f32) = (0.024, 0.055);
const SOON: (f32, f32) = (0.05, 0.3);
const LATE: (f32, f32) = (2.0, 11.0);
/// How fast the radius of one that rises grows, cm/s, and where that ends.
const GROWS: f32 = 0.05;
const LARGEST: f32 = 0.11;
/// Small bubbles are the faster the larger they are, cm/s for a cm of radius;
/// large ones flatten and rise all alike.
const PACE: f32 = 240.0;
const FASTEST: f32 = 21.0;
/// What rises takes the drink along: width of the eddies that makes, cm, how
/// fast they are, cm/s, and the seconds after which they are others.
const EDDY: f32 = 2.6;
const DRIFT: f32 = 0.9;
const TURNS: f32 = 1.6;

/// Their numbers begin here, above those of all that float.
const FIRST: u32 = 1 << 31;

/// Where bubbles come from, one after the other.
struct Site {
    /// Where they sit, and the way from there into the drink.
    at: V3,
    out: V3,
    large: f32,
    every: f32,
    /// The share of that which the present one has had, and its number.
    grown: f32,
    id: u32,
}

/// Where things stand that do not move.
const STILL: (V3, Quat) = (V3::ZERO, Quat::ID);

impl Site {
    /// The one that sits here, on something at `x` turned by `q`.
    fn bubble(&self, (x, q): (V3, Quat)) -> Bubble {
        // Gas comes to it through its skin, so it grows ever more slowly.
        let r = self.large * self.grown.sqrt();
        Bubble { id: self.id, p: x + q.turn(self.at + self.out * r), r }
    }
}

pub struct Fizz {
    much: f32,
    glass: Vec<Site>,
    /// The same on bodies, by their numbers and in their coordinates.
    bodies: BTreeMap<usize, Vec<Site>>,
    rising: Vec<Bubble>,
    /// Those that sit somewhere under the surface now.
    sitting: Vec<Bubble>,
    rng: Rng,
    next: u32,
    /// How often the eddies have become others.
    age: f32,
}

impl Fizz {
    /// In a drink in `vessel` that sparkles so `much`: 1 is water just opened.
    pub fn new(vessel: &Vessel, much: f32, seed: u32) -> Fizz {
        let mut fizz = Fizz {
            much,
            glass: vec![],
            bodies: BTreeMap::new(),
            rising: vec![],
            sitting: vec![],
            rng: Rng::new(seed),
            next: FIRST,
            age: 0.0,
        };
        let spots = spread(vessel, fizz.dense(), &mut fizz.rng);
        fizz.glass = spots.into_iter().map(|s| fizz.site(s)).collect();
        fizz
    }

    /// Spots per cm^2 of either kind.
    fn dense(&self) -> f32 {
        self.much * (SPRINGS + PERCHES)
    }

    fn site(&mut self, (at, out): (V3, V3)) -> Site {
        let spring = self.rng.f() * (SPRINGS + PERCHES) < SPRINGS;
        let (size, pause) = if spring { (LIGHT, SOON) } else { (HEAVY, LATE) };
        self.next += 1;
        Site {
            at,
            out,
            large: self.rng.range(size.0, size.1),
            every: pause.0 * (pause.1 / pause.0).powf(self.rng.f()),
            grown: self.rng.f(),
            id: self.next,
        }
    }

    /// Which way the drink moves in some places, cm/s.
    pub fn current(&self, places: &[V3]) -> Vec<V3> {
        eddies(places, EDDY, self.age).into_iter().map(|u| u * (DRIFT * self.much.min(1.5))).collect()
    }

    /// Go on for `dt` between the `banks`, under a surface whose height at a place
    /// `top` gives. What has got there is given back.
    pub fn advance(&mut self, dt: f32, banks: &Banks, top: impl Fn(V3) -> f32) -> Vec<Bubble> {
        self.age += dt / TURNS;
        self.notice(banks);
        self.sitting.clear();
        let Fizz { glass, bodies, rising, sitting, next, .. } = self;
        let mut tend = |sites: &mut Vec<Site>, pose: (V3, Quat)| for s in sites {
            let b = s.bubble(pose);
            if b.p.y + b.r > top(b.p) {
                // In the air, nothing grows.
                s.grown = 0.0;
                continue;
            }
            s.grown += dt / s.every;
            if s.grown < 1.0 {
                sitting.push(b);
                continue;
            }
            rising.push(b);
            *next += 1;
            (s.grown, s.id) = (s.grown - 1.0, *next);
        };
        tend(glass, STILL);
        for (k, b) in banks.bodies {
            tend(bodies.get_mut(k).expect("noticed"), (b.x, b.q));
        }
        let places: Vec<V3> = self.rising.iter().map(|b| b.p).collect();
        let drift = self.current(&places);
        // Those that something holds up.
        let mut held = vec![];
        for (i, (b, u)) in self.rising.iter_mut().zip(drift).enumerate() {
            b.r = (b.r + GROWS * dt).min(LARGEST);
            let up = 1.0 / ((PACE * b.r).powi(-2) + FASTEST.powi(-2)).sqrt();
            b.p += (u + V3::Y * up) * dt;
            let (d, way) = banks.near(b.p);
            if d < b.r {
                b.p += way * (b.r - d);
                if way.y < -0.5 {
                    held.push(i);
                }
            }
        }
        self.unite(&held);
        let (up, below) = std::mem::take(&mut self.rising).into_iter().partition(|b| b.p.y + b.r > top(b.p));
        self.rising = below;
        up
    }

    /// Bubbles that gather under something flow together.
    fn unite(&mut self, held: &[usize]) {
        for (n, &i) in held.iter().enumerate() {
            for &j in &held[n + 1..] {
                let (a, b) = (self.rising[i], self.rising[j]);
                if a.r > 0.0 && b.r > 0.0 && (a.p - b.p).len2() < (a.r + b.r).powi(2) {
                    let (large, small) = if a.r > b.r { (i, j) } else { (j, i) };
                    self.rising[large].r = (a.r.powi(3) + b.r.powi(3)).cbrt().min(LARGEST);
                    self.rising[small].r = 0.0;
                }
            }
        }
        self.rising.retain(|b| b.r > 0.0);
    }

    /// Find spots on what has just come in, and forget what has left.
    fn notice(&mut self, banks: &Banks) {
        self.bodies.retain(|k, _| banks.bodies.iter().any(|b| b.0 == *k));
        for (k, b) in banks.bodies {
            if !self.bodies.contains_key(k) {
                // Its points are spread evenly, each for a square of its surface.
                let share = self.dense() * b.form.spacing.powi(2);
                let spots: Vec<V3> = b.form.points.iter().copied().filter(|_| self.rng.f() < share).collect();
                let sites = spots.into_iter().map(|p| self.site((p, b.form.skin.smooth(p).1.norm()))).collect();
                self.bodies.insert(*k, sites);
            }
        }
    }

    /// All of them under the surface, in the order of their numbers.
    pub fn bubbles(&self) -> Vec<Bubble> {
        let mut all = [&self.sitting[..], &self.rising].concat();
        all.sort_unstable_by_key(|b| b.id);
        all
    }
}

/// Places on the inside of a vessel, `dense` of them on every cm^2 of floor and
/// wall alike, each with the way from there to the inside.
fn spread(v: &Vessel, dense: f32, rng: &mut Rng) -> Vec<(V3, V3)> {
    const ROWS: usize = 40;
    // Its outline from the middle of the floor to the brim.
    let outline = |a: f32| {
        let row = |k: usize| (k as f32 / ROWS as f32).powi(2) * v.deep;
        std::iter::once((0.0, 0.0)).chain((0..=ROWS).map(move |k| (v.wall(row(k), a), row(k)))).collect::<Vec<_>>()
    };
    let long = |line: &[(f32, f32)]| line.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum::<f32>();
    let longest = (0..16).map(|i| long(&outline(TAU * i as f32 / 16.0))).fold(0.0, f32::max);
    let mut all = vec![];
    for _ in 0..(dense * TAU * longest * v.reach) as usize {
        let (a, mut s, keep) = (TAU * rng.f(), longest * rng.f(), v.reach * rng.f());
        for w in outline(a).windows(2) {
            let (dr, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            let l = dr.hypot(dy);
            if s >= l {
                s -= l;
                continue;
            }
            // Rings are the longer the farther out they are.
            let (r, y) = (w[0].0 + dr * s / l, w[0].1 + dy * s / l);
            if r > keep {
                let (c, s) = (a.cos(), a.sin());
                all.push((v.foot + v3(r * c, y, r * s), v3(-dy * c, dr, -dy * s) / l));
            }
            break;
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 3.5 wide and 9 deep, with its floor at height 0.
    fn glass() -> Vessel {
        let cast = |o: V3, d: V3| if d.y < 0.0 { Some(o.y) } else { (o.y < 9.0).then(|| 3.5 - o.x.hypot(o.z)) };
        Vessel::find(v3(0.0, 10.0, 0.0), cast).unwrap()
    }

    #[test]
    fn spots_are_as_dense_on_the_floor_as_on_the_wall() {
        let all = spread(&glass(), 4.0, &mut Rng::new(1));
        let floor = all.iter().filter(|(p, n)| p.y < 1e-3 && n.y > 0.99).count() as f32;
        let wall = all.iter().filter(|(p, n)| p.y > 1e-3 && n.y.abs() < 0.01 && n.dot(*p) < 0.0).count() as f32;
        assert_eq!(floor + wall, all.len() as f32);
        let (a, b) = (floor / (0.5 * TAU * 3.5 * 3.5), wall / (TAU * 3.5 * 9.0));
        assert!((a - 4.0).abs() < 0.7 && (b - 4.0).abs() < 0.4, "{a} and {b}");
    }

    #[test]
    fn bubbles_grow_as_they_rise_and_all_of_them_get_to_the_top() {
        let glass = glass();
        let banks = Banks { vessel: &glass, bodies: &[] };
        let mut f = Fizz::new(&glass, 1.0, 5);
        let dt = 1.0 / 240.0;
        (0..480).for_each(|_| drop(f.advance(dt, &banks, |_| 7.0)));
        let before = f.bubbles();
        let up = f.advance(dt, &banks, |_| 7.0);
        let after = f.bubbles();
        assert!(before.windows(2).all(|w| w[0].id < w[1].id) && before.len() > 100, "{}", before.len());
        let mut rose = 0;
        for a in &before {
            assert!(a.p.x.hypot(a.p.z) < 3.5 && a.p.y > 0.0 && a.p.y < 7.0, "{a:?}");
            let Ok(k) = after.binary_search_by_key(&a.id, |b| b.id) else { continue };
            assert!(after[k].r >= a.r);
            rose += (after[k].p.y > a.p.y + 0.01) as usize;
        }
        assert!(rose > 50, "{rose} of {} rise", before.len());
        // The longer the way, the larger: a millimetre wide from the floor.
        let most = |b: &[Bubble]| b.iter().map(|b| b.r).fold(0.0, f32::max);
        let top: Vec<Bubble> = before.iter().filter(|b| b.p.y > 6.0).copied().collect();
        assert!(most(&top) > 0.05 && most(&top) < 0.09, "{}", most(&top));
        // As many arrive as leave.
        let arrived: usize = up.len() + (0..240).map(|_| f.advance(dt, &banks, |_| 7.0).len()).sum::<usize>();
        assert!((100..600).contains(&arrived), "{arrived} in a second");
    }
}
