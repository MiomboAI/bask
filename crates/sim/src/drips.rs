//! Liquid that hangs under something and lets go.
//!
//! A layer under a ledge gathers into drops by itself: the film flows to where
//! its surface is lowest. Tension holds up what is no deeper than about two
//! capillary lengths. More than that sinks away as a column that its weight
//! stretches, the faster the deeper it hangs. As long as more comes in than
//! would go it stays one drop, so plenty of a thick liquid makes a fat one. It
//! leaves with a thread behind it that goes on until too little comes after.

use crate::fall::{Fall, Fell};
use crate::film::Film;
use crate::thread::{Feed, Thread};
use crate::GRAVITY;
use em_base::V3;
use std::f32::consts::PI;

/// Depths, in capillary lengths, at which a drop lets go and at which what
/// stays behind keeps hanging.
const GOES: f32 = 2.0;
const STAYS: f32 = 1.2;
/// Capillary lengths between two threads: closer together, layers under a
/// ceiling do not part into separate drops.
const APART: f32 = 6.0;
/// How much of what hangs there goes ahead as a drop.
const HEAD: f32 = 0.5;
/// Free way down, in cm, that a thread must have to be worth telling apart.
const CLEAR: f32 = 0.3;
/// Radius, in cm, of the finest neck. It breaks when it gets thinner.
const HAIR: f32 = 0.015;

#[derive(Default)]
pub struct Drips {
    all: Vec<Drip>,
    /// How many there have been.
    count: u32,
    /// Where too much hung when last looked at, and how much.
    ripe: Vec<(Root, f32)>,
}

struct Drip {
    id: u32,
    fall: Fall,
    /// What it hangs from, until it has broken off.
    root: Option<Root>,
}

/// What hangs from one place.
struct Root {
    /// The place on the ground, and the way out of it.
    p: V3,
    n: V3,
    /// How deep it hangs, and how much of that is held.
    deep: f32,
    rest: f32,
    /// The vertices around with their part in it.
    site: Vec<(u32, f32)>,
}

impl Root {
    fn new(film: &Film, near: V3) -> Root {
        let (g, long) = (&film.ground, film.liquid.capillary());
        let (h, n) = g.height(near);
        let p = near - n * h;
        let far = |i: u32| (g.p[i as usize] - p).len2();
        let vertex = g.near(p, 2.0 * g.dx).into_iter().min_by(|&a, &b| far(a).total_cmp(&far(b)));
        let deep = vertex.map_or(0.0, |i| film.depth(i)).max(GOES * long);
        let wide = deep.max(0.5 * APART * long);
        let around = g.near(p, wide).into_iter().filter(|&i| g.broad(i).0.y < 0.0);
        let site = around.map(|i| (i, 1.0 - far(i) / (wide * wide))).collect();
        Root { p, n, deep, rest: STAYS * long, site }
    }

    /// Seconds in which it stretches to twice its length under its weight, or
    /// falls as far if it is runny.
    fn takes(&self, film: &Film) -> f32 {
        let l = film.liquid;
        3.0 * l.viscosity / (l.density * GRAVITY * self.deep) + 2.0 * (self.deep / GRAVITY).sqrt()
    }

    /// `volume` on its way down, `deep` below the ground.
    fn feed(&self, deep: f32, volume: f32, film: &Film) -> Feed {
        Feed { at: self.p + self.n * deep, v: V3::Y * -self.sinks(film), volume }
    }

    /// `dt` later: it wanders to the middle of what hangs around it.
    fn moved(&self, dt: f32, film: &Film) -> Root {
        let (all, middle) = film.excess(&self.site, self.rest);
        let way = if all > 0.0 { middle - self.p } else { V3::ZERO };
        Root::new(film, self.p + way * (1.0 - (-dt / self.takes(film)).exp()))
    }

    /// Speed at which it sinks away.
    fn sinks(&self, film: &Film) -> f32 {
        self.deep / self.takes(film)
    }

    /// Turn what hangs here into a drop with a column behind it, in the same
    /// place.
    fn leave(&self, film: &mut Film) -> Fall {
        let (all, _) = film.excess(&self.site, self.rest);
        let head = HEAD * all;
        let low = self.deep - (head * 0.75 / PI).cbrt();
        let column = (all - head) * ((low - 0.5 * self.rest) / self.deep).max(0.0);
        film.drain(&self.site, self.rest, (head + column) / all);
        let mut fall = Fall::new(Thread::new(film.liquid, ((all - head) / (PI * self.deep)).sqrt(), 0.0));
        for feed in [self.feed(low, head, film), self.feed(0.5 * self.rest, column, film)] {
            fall.advance(1e-4, Some(feed), film);
        }
        fall
    }

    /// What sinks away within `dt`, unless the neck breaks.
    fn feeds(&self, dt: f32, film: &mut Film) -> Option<Feed> {
        let (all, _) = film.excess(&self.site, self.rest);
        if all < PI * HAIR * HAIR * self.deep {
            return None;
        }
        let volume = film.drain(&self.site, self.rest, 1.0 - (-dt / self.takes(film)).exp());
        film.suck(&self.site, film.liquid.density * GRAVITY * self.deep);
        Some(self.feed(0.5 * self.rest, volume, film))
    }
}

impl Drips {
    /// Liquid on its way down.
    pub fn total(&self) -> f32 {
        self.all.iter().map(|d| d.fall.thread.total()).sum()
    }

    /// The threads, each with a number that no other one gets.
    pub fn state(&self) -> impl Iterator<Item = (u32, Fell)> + '_ {
        self.all.iter().map(|d| (d.id, Fell { root: d.root.as_ref().map(|r| r.deep), ..d.fall.state() }))
    }

    /// Look where too much hangs by now, `dt` after the last time.
    pub fn gather(&mut self, dt: f32, film: &mut Film) {
        let long = film.liquid.capillary();
        let apart = APART * long;
        self.all.retain(|d| d.root.is_some() || d.fall.thread.total() > 0.0);
        let mut roots: Vec<V3> = vec![];
        for d in &mut self.all {
            d.fall.foot = None;
            // Two that have come together go on as one.
            let root = d.root.take().map(|r| r.moved(dt, film));
            d.root = root.filter(|r| roots.iter().all(|p| (*p - r.p).len() > 0.5 * apart));
            roots.extend(d.root.as_ref().map(|r| r.p));
        }
        for (root, before) in std::mem::take(&mut self.ripe) {
            let (all, _) = film.excess(&root.site, root.rest);
            let grows = (all - before) / dt > all / root.takes(film);
            let root = root.moved(dt, film);
            let low = root.p.y + root.n.y * root.deep;
            let clear = film.level(root.p + root.n * root.rest).is_none_or(|floor| low - floor > CLEAR);
            if !grows && clear && roots.iter().all(|p| (*p - root.p).len() > apart) {
                roots.push(root.p);
                self.count += 1;
                self.all.push(Drip { id: self.count, fall: root.leave(film), root: Some(root) });
            }
        }
        let ripe = film.hanging(GOES * long).into_iter().map(|i| {
            let root = Root::new(film, film.ground.p[i as usize]);
            let (all, _) = film.excess(&root.site, root.rest);
            (root, all)
        });
        self.ripe = ripe.collect();
    }

    /// Go on for `dt`.
    pub fn advance(&mut self, dt: f32, film: &mut Film) {
        for d in &mut self.all {
            let feed = d.root.as_ref().and_then(|r| r.feeds(dt, film));
            if feed.is_none() {
                d.root = None;
            }
            d.fall.advance(dt, feed, film);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::bake::Process;
    use crate::ground::Ground;
    use crate::liquid::Liquid;
    use crate::pour::Pour;
    use crate::stream::Spout;
    use em_base::{v3, Aabb, Xf};
    use em_geo::shapes;
    use std::sync::Arc;

    #[test]
    fn honey_runs_round_a_bar_and_strings_down_until_little_is_left() {
        // A flat bar as thin as the handle of a spoon, 5 cm above a floor.
        let bar = shapes::rounded_box(v3(7.0, 0.16, 0.8), 0.07, 3);
        let floor = shapes::rounded_box(v3(9.0, 1.0, 6.0), 0.1, 2);
        let parts = [(&bar, Xf::translate(v3(0.0, 5.0, 0.0))), (&floor, Xf::translate(v3(0.0, -1.0, 0.0)))];
        let room = Aabb::new(v3(-4.0, -0.5, -2.5), v3(4.0, 7.0, 2.5));
        let ground = Arc::new(Ground::new(&parts, room, 0.1, 0.25, 1.5, |_| 1.5));
        let spout = Spout { path: vec![v3(0.0, 11.0, 0.0)], rate: 5.0, until: 1.5, ..Spout::default() };
        let honey = Liquid::kitchen(10.0);
        let mut pour = Pour::new(ground.clone(), honey, spout);
        // Volume on the floor, and depth under the bar.
        let shared = |pour: &Pour| {
            let (low, high): (Vec<u32>, Vec<u32>) = pour.film.reached.iter().partition(|&&i| ground.p[i as usize].y < 2.0);
            let low: Vec<(u32, f32)> = low.into_iter().map(|i| (i, 1.0)).collect();
            let under = high.into_iter().filter(|&i| ground.n[i as usize].y < -0.7);
            (pour.film.excess(&low, 0.0).0, under.map(|i| pour.film.depth(i)).fold(0.0, f32::max))
        };
        let (mut deepest, mut threads) = (0.0f32, 0);
        for _ in 0..150 {
            pour.tick();
            deepest = deepest.max(shared(&pour).1);
            threads = threads.max(pour.state().threads.len() - 1);
        }
        // By now all has left the spout.
        let all = pour.total();
        (0..270).for_each(|_| pour.tick());
        let (low, hangs) = shared(&pour);
        assert!((1..5).contains(&threads), "{threads} threads");
        assert!(deepest > 0.6 && deepest < 1.5, "{deepest} cm deep under the bar");
        assert!((pour.total() / all - 1.0).abs() < 1e-3, "{all} cm^3 became {}", pour.total());
        assert!(low > 0.6 * all, "{low} of {all} cm^3 came down");
        assert!(hangs < 2.4 * honey.capillary(), "{hangs} cm still hang there");
    }
}
