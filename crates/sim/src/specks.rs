//! The few small bubbles that thick liquid keeps from being stirred. They come
//! down inside the thread and then drift along in the film, rising slowly.

use crate::bubbles::Bubble;
use crate::film::Film;
use crate::fall::Foot;
use crate::thread::{Landed, Thread};
use crate::GRAVITY;
use em_base::hash::Rng;
use em_base::{v3, V3};
use std::collections::VecDeque;
use std::f32::consts::TAU;

/// How many there are per cm^3, and their middle size in cm.
const MANY: f32 = 2.0;
const SIZE: f32 = 0.025;

pub struct Specks {
    /// Those in the thread, from the lowest up.
    falling: VecDeque<Falling>,
    /// Those in the film, in the order in which they arrived.
    lying: Vec<Lying>,
    rng: Rng,
    next: u32,
    /// Liquid that leaves the spout before the next one does.
    due: f32,
    /// Liquid in the thread when last seen.
    hung: f32,
}

struct Falling {
    id: u32,
    r: f32,
    /// Liquid between it and the lower end of the thread.
    below: f32,
    /// Where it is in the section, in shares of the radius.
    off: V3,
}

struct Lying {
    id: u32,
    r: f32,
    /// The point of the ground below it, how fast that moves on, and the
    /// direction up from there.
    foot: V3,
    v: V3,
    n: V3,
    /// Height as a share of the depth, and that depth.
    up: f32,
    depth: f32,
}

impl Specks {
    pub fn new() -> Specks {
        Specks { falling: VecDeque::new(), lying: vec![], rng: Rng::new(0x73706563), next: 0, due: 0.5 / MANY, hung: 0.0 }
    }

    /// Follow a step of `dt` in which `landed` went from `thread` to `film`.
    pub fn step(&mut self, dt: f32, thread: &Thread, film: &Film, landed: Option<(Landed, &Foot)>) {
        let hung = thread.total();
        let down = landed.map_or(0.0, |l| l.0.volume);
        self.due -= hung + down - self.hung;
        self.hung = hung;
        let rng = &mut self.rng;
        while self.due < 0.0 {
            self.due -= rng.f().max(1e-3).ln() / MANY;
            let r = (SIZE * (0.55 * rng.gauss()).exp()).clamp(0.008, 0.075);
            let (a, q) = (TAU * rng.f(), 0.8 * rng.f().sqrt());
            self.falling.push_back(Falling { id: self.next, r, below: hung + down, off: v3(q * a.cos(), 0.0, q * a.sin()) });
            self.next += 1;
        }
        self.lying.retain_mut(|s| s.drift(dt, film));
        if let Some((_, foot)) = landed {
            self.falling.iter_mut().for_each(|s| s.below -= down);
            while let Some(s) = self.falling.pop_front_if(|s| s.below <= 0.0) {
                let up = 0.1 + 0.8 * rng.f();
                let mut new = Lying { id: s.id, r: s.r, foot: foot.at + s.off * foot.coil.rope, v: V3::ZERO, n: V3::Y, up, depth: 0.0 };
                if new.drift(0.0, film) {
                    self.lying.push(new);
                }
            }
        }
    }

    pub fn bubbles(&self, thread: &Thread, foot: Option<&Foot>) -> Vec<Bubble> {
        let lying = self.lying.iter().map(|s| {
            let up = (s.up * s.depth).min(s.depth - 1.05 * s.r).max(s.r);
            Bubble { id: s.id, p: s.foot + s.n * up, r: s.r }
        });
        let falling = self.falling.iter().filter_map(|s| {
            let (p, wide) = thread.above(s.below)?;
            let lean = foot.map_or(V3::ZERO, |f| f.coil.lean(p.y - f.at.y));
            let r = s.r.min(0.6 * wide);
            Some(Bubble { id: s.id, p: p + lean + s.off * (wide - r).max(0.0), r })
        });
        lying.chain(falling).collect()
    }
}

impl Default for Specks {
    fn default() -> Self {
        Specks::new()
    }
}

impl Lying {
    /// Go with the film, faster near its surface than near the ground. False
    /// where there is not enough of it to hold a bubble.
    fn drift(&mut self, dt: f32, film: &Film) -> bool {
        self.foot += self.v * dt;
        let (h, n) = film.ground.height(self.foot);
        self.foot -= n * h;
        self.n = n;
        let (depth, mean) = film.drift(self.foot);
        self.depth = depth;
        let rise = GRAVITY * self.r * self.r * film.liquid.density / (4.5 * film.liquid.viscosity);
        self.up = (self.up + rise * dt / depth.max(self.r)).min(1.0);
        self.v = mean * (3.0 * self.up * (1.0 - 0.5 * self.up));
        n != V3::ZERO && depth > 2.1 * self.r
    }
}

#[cfg(test)]
mod tests {
    use crate::bake::Bake;
    use crate::ground::Ground;
    use crate::liquid::Liquid;
    use crate::pour::Pour;
    use crate::stream::Spout;
    use em_base::{v3, Aabb, Xf};
    use em_geo::shapes;
    use std::sync::Arc;

    #[test]
    fn specks_come_down_with_the_thread_and_stay_in_the_film() {
        let m = shapes::rounded_box(v3(10.0, 1.0, 10.0), 0.3, 4);
        let room = Aabb::new(v3(-6.0, -0.5, -6.0), v3(6.0, 2.5, 6.0));
        let ground = Arc::new(Ground::new(&[(&m, Xf::ID)], room, 0.1, 0.25, 1.5, |_| 1.5));
        let spout = Spout { path: vec![v3(0.0, 12.0, 0.0)], rate: 8.0, from: 0.0, until: 2.0, ..Spout::default() };
        let mut bake = Bake::new(Pour::new(ground.clone(), Liquid::kitchen(8.0), spout));
        let (mut far, mut many) = (0.5, 0);
        for t in [0.6, 1.2, 1.8, 2.9, 5.0] {
            let all = bake.at(t).0.bubbles.clone();
            assert!(all.windows(2).all(|w| w[0].id < w[1].id));
            let low: Vec<_> = all.iter().filter(|b| b.p.y < 2.2).collect();
            for b in &low {
                let (h, n) = ground.height(b.p);
                let (depth, _) = bake.process().film.drift(b.p - n * h);
                assert!(h > 0.99 * b.r && h < depth.max(2.5 * b.r) - b.r + 0.02, "{b:?} at {h} of {depth}");
            }
            // Honey spreads, and hardly any gets lost where it runs thin.
            let wide = low.iter().map(|b| b.p.x.hypot(b.p.z)).fold(0.0, f32::max);
            assert!(wide > far && low.len() + 2 >= many, "{wide} after {far}, {} after {many}", low.len());
            (far, many) = (wide, low.len());
        }
        assert!((20..45).contains(&many) && far < 3.6, "{many} up to {far}");
    }
}
