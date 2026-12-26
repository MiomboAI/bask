//! `steam on mug`, `smoke on candle`.

use super::{keyed, Order, Task};
use crate::ast::{Cmd, Span};
use crate::build::{Builder, Names};
use crate::error::{err, Result};
use crate::group::{Group, Solid};
use em_base::{hash, v3, Aabb, Xf, V3};
use em_geo::{Mesh, Shape};
use em_scene::{Density, Volume};
use em_sim::plume::{exposed, Plume, Source};
use em_sim::Bake;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::rc::Rc;
use std::sync::Arc;

/// What a statement asks for, in the coordinates of its group.
pub struct Fume {
    /// Times count from the scene's.
    source: Source,
    look: Look,
}

/// Per cm where it is as dense as at the source.
#[derive(Copy, Clone)]
struct Look {
    scatter: V3,
    absorb: V3,
    /// Share of light that goes on ahead.
    g: f32,
}

/// What sets steam and smoke apart, before anything is said about them.
#[derive(Copy, Clone)]
struct Kind {
    /// Layer over the source, degrees over the room, how fast heat and vapour
    /// get into the air, share of the first density at which it has dried up.
    r: f32,
    degrees: f32,
    leaves: f32,
    dry: f32,
    look: Look,
}

/// Droplets are large and throw light ahead. They come off a wide surface
/// that is warm, and dry up in the air.
const STEAM: Kind = Kind {
    r: 0.25,
    degrees: 30.0,
    leaves: 3.0,
    dry: 0.25,
    look: Look { scatter: V3::splat(0.35), absorb: V3::ZERO, g: 0.75 },
};
/// Smoke is finer than the waves of light, which turns it blue.
const SMOKE: Kind = Kind {
    r: 0.12,
    degrees: 400.0,
    leaves: 60.0,
    dry: 0.0,
    look: Look { scatter: v3(2.6, 3.0, 3.5), absorb: V3::splat(0.2), g: 0.5 },
};

/// Out of an opening of radius `r` it comes as a jet, hot and thick, that
/// opens up while it mixes with the air.
fn jet(r: f32) -> Kind {
    Kind { r, degrees: 60.0, leaves: 150.0, dry: 0.2, look: Look { scatter: V3::splat(1.2), absorb: V3::ZERO, g: 0.75 } }
}

/// What a definition calls the places where a thing lets out steam.
pub(crate) const MOUTH: &str = "mouth";

/// Plumes by what went into them, each worked out when first looked at.
pub type Fumes = HashMap<u64, Rc<OnceCell<RefCell<Bake<Plume>>>>>;

/// States of a plume kept in memory; they are large.
const KEPT: usize = 8;
/// How long it has been going when the scene begins.
const UNDER_WAY: f32 = 3.0;

/// A plume of the shot at hand.
pub(super) struct Rising {
    begin: f32,
    source: Source,
    look: Look,
    near: Vec<(Arc<Shape>, Xf)>,
    baked: Rc<OnceCell<RefCell<Bake<Plume>>>>,
}

impl Rising {
    pub fn new(o: &Order, fume: &Fume, solids: &[(Arc<Shape>, Xf)], done: &mut Fumes) -> Rising {
        let s = &fume.source;
        let k = o.xf.mean_scale();
        let begin = s.from.min(0.0);
        let source = Source {
            spots: s.spots.iter().map(|&p| o.xf.point(p)).collect(),
            r: s.r * k,
            area: s.area * k * k,
            tall: s.tall * k,
            from: s.from - begin,
            until: s.until - begin,
            ..*s
        };
        let room = Plume::room(&source);
        let near = solids.iter().filter(|(s, x)| s.bounds().transformed(x).meets(&room));
        let near: Vec<(Arc<Shape>, Xf)> = near.cloned().collect();
        let key = source.numbers().fold(13, |k, v| hash::combine64(k, v.to_bits() as u64));
        let key = near.iter().fold(key, |k, (s, x)| keyed(hash::combine64(k, Arc::as_ptr(s) as u64), x));
        let baked = done.entry(key).or_default().clone();
        Rising { begin, source, look: fume.look, near, baked }
    }

    /// The cloud from scene time `t` on, while the shutter is open.
    pub fn at(&self, t: f32, open: f32) -> Option<Volume> {
        let bake = self.baked.get_or_init(|| {
            let (source, near) = (self.source.clone(), self.near.clone());
            RefCell::new(Bake::brief(KEPT, move || {
                let parts: Vec<(&Mesh, Xf)> = near.iter().map(|(s, x)| (&s.mesh, *x)).collect();
                Plume::new(source.clone(), &parts)
            }))
        });
        let t = t - self.begin;
        let fog = exposed(&mut bake.borrow_mut(), t, t + open)?;
        Some(Volume {
            inv: Xf::ID,
            bounds: Aabb::new(fog.lo, fog.hi()),
            density: Density::Lattice(Arc::new(fog)),
            scatter: self.look.scatter,
            absorb: self.look.absorb,
            g: self.look.g,
            emit: V3::ZERO,
        })
    }
}

impl Builder<'_> {
    /// `steam on mug thick 2`, `smoke on candle after 1`.
    pub(super) fn fuming(&mut self, c: &Cmd, at: Span, support: Option<&Rc<Solid>>, names: &Names) -> Result<Group> {
        let asked = self.asked(&c.head, &["thick", "tall", "draft", "after", "for", "from"], &c.args, at, support, names)?;
        let steam = c.head == "steam";
        let kind = if steam { STEAM } else { SMOKE };
        let moved = |p: V3| p + asked.shift;
        // The places it comes from and how wide each is.
        let sources: Vec<(Kind, Vec<V3>, f32)> = match (asked.from(asked.over(0.0))?, &asked.base) {
            (Some(p), _) => vec![(kind, vec![p], 0.0)],
            (None, Some(b)) if steam => match mouths(b) {
                m if m.is_empty() => {
                    let (spots, wide) = surface(b);
                    vec![(kind, spots.into_iter().map(moved).collect(), wide)]
                }
                m => m.into_iter().map(|(p, r)| (jet(r), vec![moved(p)], 0.0)).collect(),
            },
            (None, Some(b)) => vec![(kind, vec![moved(peak(b))], 0.0)],
            (None, None) => vec![(kind, vec![asked.over(0.0)], 0.0)],
        };
        if sources.iter().any(|s| s.1.is_empty()) {
            return err(at, format!("{} finds no surface to come off", c.head));
        }
        let from = asked.num("after")?.unwrap_or(-UNDER_WAY);
        let until = from + asked.num("for")?.unwrap_or(f32::INFINITY).max(0.0);
        let (tall, draft) = (asked.num("tall")?, asked.vector("draft")?);
        let thick = asked.num("thick")?.unwrap_or(1.0).max(0.0);
        let tint = asked.got.edits.sets.iter().find(|s| s.0 == "color").and_then(|s| s.1.v3()).unwrap_or(V3::ONE);
        let order = |(k, (kind, spots, wide)): (usize, (Kind, Vec<V3>, f32))| {
            let usual = if wide > 0.0 { (1.8 * wide).clamp(10.0, 30.0) } else { HIGH };
            let source = Source {
                spots,
                r: kind.r,
                area: PI * (0.5 * wide + kind.r).powi(2),
                degrees: kind.degrees,
                leaves: kind.leaves,
                dry: kind.dry,
                tall: tall.unwrap_or(usual).max(2.0),
                draft,
                from,
                until,
            };
            // Dark smoke swallows what a light one would scatter.
            let own = kind.look;
            let dark = own.scatter * (V3::ONE - tint);
            let look = Look { scatter: own.scatter * tint * thick, absorb: (own.absorb + dark) * thick, g: own.g };
            let id = hash::combine64(self.env.seed, k as u64);
            Order { tag: id, id, xf: Xf::ID, task: Task::Fume(Rc::new(Fume { source, look })) }
        };
        let sims = sources.into_iter().enumerate().map(order).collect();
        Ok(Group { sims, set: true, ..Group::default() })
    }
}

/// How high it rises from a single place, in cm.
const HIGH: f32 = 40.0;

/// The openings of a thing, and their radii.
fn mouths(b: &Solid) -> Vec<(V3, f32)> {
    let all = b.group.parts.iter().filter(|p| &*p.0 == MOUTH);
    all.map(|p| {
        let mut b = Aabb::EMPTY;
        p.1.iter().for_each(|&q| b.grow(q));
        let s = b.size();
        (b.center(), 0.5 * s.x.max(s.y).max(s.z))
    }).collect()
}

/// Where a thing burns: at its highest point, such as the tip of a stick, or
/// a little below that in the middle, such as at the wick of a candle.
fn peak(b: &Solid) -> V3 {
    let m = b.middle();
    let high = |p: &V3| p.y - 0.3 * (p.x - m.x).hypot(p.z - m.z);
    b.peaks().iter().copied().max_by(|a, b| high(a).total_cmp(&high(b))).unwrap_or(m)
}

/// Where steam comes off a thing, and how wide that is: the liquid in it, or
/// the upper side of it.
fn surface(b: &Solid) -> (Vec<V3>, f32) {
    const SPOTS: usize = 240;
    let fill = b.group.sims.iter().find_map(Order::fill);
    let (c, r) = match &fill {
        Some((xf, f)) => {
            let v = f.vessel.placed(xf);
            let y = f.level() * xf.mean_scale();
            (v.foot + V3::Y * y, 0.95 * v.wall(y, 0.0))
        }
        None => (b.middle(), 0.36 * b.bounds.size().x.min(b.bounds.size().z)),
    };
    // Evenly over a disc, as seeds sit in a sunflower.
    let spot = |i: usize| {
        let (d, a) = (r * ((i as f32 + 0.5) / SPOTS as f32).sqrt(), i as f32 * 2.399_963);
        let (x, z) = (c.x + d * a.cos(), c.z + d * a.sin());
        let y = if fill.is_some() { Some(c.y) } else { b.top_at(x, z) };
        y.map(|y| v3(x, y, z))
    };
    ((0..SPOTS).filter_map(spot).collect(), 2.0 * r)
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_base::{V3, V3x8};
    use em_scene::{Density, Volume};

    fn volumes(source: &str, frames: &[usize]) -> Vec<Vec<Volume>> {
        let film = Film::compile(source).unwrap();
        let mut stage = film.stage(0, Cache::default()).unwrap();
        frames.iter().map(|&f| stage.scene(f).unwrap().volumes.clone()).collect()
    }

    #[test]
    fn steam_stands_over_the_coffee_and_not_beside_it() {
        let film = "table\n  cup = mug with coffee\nsteam on cup after -.8\nshot 1s";
        let seen = volumes(film, &[4, 0, 4]);
        assert_eq!(format!("{:?}", seen[0]), format!("{:?}", seen[2]), "whichever frame is asked first");
        let [v] = &seen[0][..] else { panic!("one cloud") };
        let (lo, hi) = (v.bounds.lo, v.bounds.hi);
        // The table is 75 cm high and the mug about 10.
        assert!(lo.y > 80.0 && lo.y < 85.0 && hi.y > 85.0 && hi.y < 110.0, "{lo:?} {hi:?}");
        assert!(lo.x > -8.0 && hi.x < 8.0 && matches!(v.density, Density::Lattice(_)));
    }

    /// All there is in a cloud, in cm^3 as dense as at the source.
    fn amount(v: &Volume) -> f32 {
        let Density::Lattice(l) = &v.density else { panic!("simulated") };
        let (size, n) = (v.bounds.size(), 40);
        let at = |i: usize, k: usize| (i as f32 + 0.5) / n as f32 * size[k] + v.bounds.lo[k];
        let sum: f32 = (0..n * n * n / 8)
            .map(|i| l.sample(V3x8::from_lanes(|l| V3::new(at(i * 8 % n + l, 0), at(i * 8 / n % n, 1), at(i * 8 / n / n, 2)))).sum())
            .sum();
        sum * size.x * size.y * size.z / (n * n * n) as f32
    }

    #[test]
    fn smoke_is_a_thread_from_the_wick_and_clears_when_told() {
        let film = "candle 10 lit 0\nsmoke on candle tall 12 after .1 for .6\nshot 3s";
        let seen = volumes(film, &[0, 16, 66]);
        assert!(seen[0].is_empty());
        let b = seen[1][0].bounds;
        assert!(b.lo.y > 9.0 && b.size().x < 0.5 * b.size().y, "{b:?}");
        let (then, later) = (amount(&seen[1][0]), seen[2].iter().map(amount).sum::<f32>());
        assert!(later < 0.1 * then, "{then} cm^3, later {later}");
    }
}
