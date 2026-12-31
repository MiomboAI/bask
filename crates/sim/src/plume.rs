//! Steam and smoke: motes that the air above something warm carries along.
//!
//! The air is known on a coarse net only. Motes follow it exactly, so what
//! they draw stays sharp however far it is stretched and folded; a density
//! blurred on a net step by step would turn into fog. Where the air tumbles it
//! mixes: motes there get wider. `fog` makes something to look at of them.

use crate::air::{Air, VISCOSITY};
use crate::bake::{Process, RATE};
use crate::eddies::eddies;
use crate::sdf::distance;
use crate::stream::waver;
use em_base::hash::Rng;
use em_base::{par, v3, Aabb, Xf, V3, V3x8};
use em_field::noise;
use em_geo::Mesh;
use std::collections::BTreeMap;
use std::f32::consts::TAU;

/// What gives off steam or smoke, and when. Seconds count from the first tick.
#[derive(Clone, Debug)]
pub struct Source {
    /// Places on its surface, used in turn at random.
    pub spots: Vec<V3>,
    /// Size of the layer that forms over each, and the area of all together.
    pub r: f32,
    pub area: f32,
    /// How much warmer than the room it is, and the speed at which its heat
    /// and vapour get into the air next to it, cm/s: a few off something wet,
    /// tens off something that glows or out of a spout.
    pub degrees: f32,
    pub leaves: f32,
    /// Which way it leaves an opening, from its only spot; none for a surface.
    pub way: V3,
    /// Share of the first density at which it is gone: steam dries up where
    /// it mixes with the air of the room, smoke does not.
    pub dry: f32,
    /// How far it may rise, and the draught in the room, cm/s.
    pub tall: f32,
    pub draft: V3,
    pub from: f32,
    pub until: f32,
}

impl Source {
    /// Everything that sets it apart from others.
    pub fn numbers(&self) -> impl Iterator<Item = f32> + '_ {
        let all = [self.r, self.area, self.degrees, self.leaves, self.dry, self.tall, self.from, self.until];
        all.into_iter().chain(self.spots.iter().chain([&self.way, &self.draft]).flat_map(|p| [p.x, p.y, p.z]))
    }

    fn bounds(&self) -> Aabb {
        let mut b = Aabb::EMPTY;
        self.spots.iter().for_each(|&p| b.grow(p));
        b
    }

    /// From one side of it to the other, cm.
    fn wide(&self) -> f32 {
        let size = self.bounds().size();
        size.x.max(size.z)
    }

    /// How far apart the points of a net are that has so many from side to side and twice as many from bottom to top. There is room to
    /// sway on both sides, and to rise.
    fn step(&self, points: usize) -> f32 {
        let wide = (1.6 * self.wide() + 3.0).max(0.4 * self.tall);
        (wide / points as f32).max(1.15 * self.tall / (2 * points) as f32)
    }
}

/// With how much care a plume is worked out.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum Care {
    /// For a film: every wisp is drawn.
    #[default]
    Film,
    /// For a glance that asks whether there is any, how far it rises and which way it drifts. It has fewer curls.
    Glance,
}

/// What that takes.
#[derive(Copy, Clone)]
pub(crate) struct Means {
    /// Points of the air's net from side to side, half as many as from bottom to top.
    wide: usize,
    /// How often a second everything moves on, and how many motes are set free each time.
    pub rate: f32,
    motes: usize,
    /// Most points of the finest net that they are drawn on.
    pub points: f32,
}

/// A glance makes do with points of the air's net so far apart, cm, or this share of how wide the source is. On a wider net threads
/// get lost at the rim of what they come from.
const APART: f32 = 1.7;
const SHARE: f32 = 0.12;

impl Care {
    fn means(self, source: &Source) -> Means {
        let glance = Means { wide: 16, rate: RATE / 3.0, motes: 300, points: 5e5 };
        match self {
            Care::Film => Means { wide: 32, rate: RATE, motes: 1000, points: 4e6 },
            Care::Glance if source.step(glance.wide) < APART.max(SHARE * source.wide()) => glance,
            Care::Glance => Means { wide: 32, rate: RATE / 1.5, ..glance },
        }
    }
}

/// A bit of steam or smoke, now and a tick ago.
#[derive(Copy, Clone, Debug)]
pub struct Mote {
    pub p: V3,
    pub was: V3,
    /// What is left of it, from 1 down, and over how much of the air around it
    /// that has spread: nothing as long as it has not mixed with any.
    pub left: f32,
    pub wide: f32,
    /// When it left the source.
    born: f32,
}

#[derive(Clone)]
pub struct Plume {
    air: Air,
    source: Source,
    pub(crate) means: Means,
    motes: Vec<Mote>,
    /// Points of the air's net that the source warms, and how many cm^2 of it
    /// belong to each.
    warm: Vec<(usize, f32)>,
    /// How wide the source is, and how much it stirs the air, from 0 to 1.
    wide: f32,
    stirs: f32,
    /// Whether it comes as a jet, out of an opening.
    jet: bool,
    rng: Rng,
    time: f32,
}

/// Size of the cells over a wide source, cm, and width of the seams between
/// them, as a share of the noise that draws them.
const CELL: f32 = 2.2;
const SEAM: f32 = 0.16;
/// Size of the eddies too small for the net, in steps of it, and their share
/// of the speed around where the air is fully stirred. Up to a Reynolds number
/// of `CALM` it flows without any, at `STIRRED` they are all there.
const EDDY: f32 = 2.2;
const LIVELY: f32 = 0.35;
const CALM: f32 = 120.0;
const STIRRED: f32 = 600.0;
/// A stirred jet: how well it mixes with the air around it, as a share of its
/// speed times its width, how much wider it gets per cm, and how often per
/// width of the source that comes out it throws a billow.
const MIXES: f32 = 0.03;
const OPENS: f32 = 0.35;
const BILLOWS: f32 = 0.11;
/// How many turns a second its eddies take.
const TUMBLES: f32 = 8.0;
/// What comes out of an opening is clear and turns into mist as it cools: none
/// is there within so many widths of the opening, and all of it at so many.
const CLEAR: [f32; 2] = [0.6, 3.0];
/// How dense that mist is next to steam that hangs over something wet, and how
/// quickly it spreads out: cm^2/s if the air does not even tumble, and the
/// share of what tumbling mixes.
const MIST: f32 = 0.032;
const DIFFUSES: f32 = 0.1;
const SMOOTH: f32 = 0.3;
/// A few threads in it have not mixed: the share of motes in them, how dense
/// they are, and how fast they wander along the rim and come and go.
const THREADS: f32 = 0.15;
const DENSE: f32 = 0.2;
const WANDERS: f32 = 0.9;
const COMES: f32 = 1.3;
/// Share per second that gets lost in the room whatever happens.
const LOST: f32 = 0.5;
/// How much wider a plume gets per cm on its way up.
const SPREADS: f32 = 0.1;
/// How much air tumbles that goes at some speed over some width, from 0 to 1.
fn stir(speed: f32, wide: f32) -> f32 {
    ((speed * wide / VISCOSITY - CALM) / (STIRRED - CALM)).clamp(0.0, 1.0)
}

impl Plume {
    /// The box it is worked out in.
    pub fn room(source: &Source, care: Care) -> Aabb {
        let points = care.means(source).wide;
        let (b, h) = (source.bounds(), source.step(points));
        let (c, points) = (b.center(), points as f32);
        let half = 0.5 * points * h;
        let lo = v3(c.x - half, b.lo.y - 3.0 * h, c.z - half);
        Aabb::new(lo, lo + v3(2.0 * half, 2.0 * points * h, 2.0 * half))
    }

    /// `parts` stand in the way of the air.
    pub fn new(source: Source, parts: &[(&Mesh, Xf)], care: Care) -> Plume {
        let room = Plume::room(&source, care);
        let means = care.means(&source);
        let h = room.size().x / means.wide as f32;
        let wall = (!parts.is_empty()).then(|| distance(parts, room, h, 2.0 * h));
        // Walls thinner than the net is wide still hold the air back.
        let solid = |p: V3| wall.as_ref().is_some_and(|w| w.sample(p).0 < 0.5 * h);
        let flux = source.leaves * 2.0 * source.r;
        let stirs = stir(source.leaves, 2.0 * source.r);
        let air = Air::new(room.lo, [means.wide, 2 * means.wide, means.wide], h, source.degrees, VISCOSITY + stirs * MIXES * flux, solid);
        // Shared out among the points around, so that the column stands over
        // the source and not over the nearest point.
        let mut warm = BTreeMap::<usize, f32>::new();
        for p in &source.spots {
            for (i, w) in air.around(*p + V3::Y * (0.5 * h)) {
                *warm.entry(i).or_default() += w * source.area / source.spots.len() as f32;
            }
        }
        let size = source.bounds().size();
        Plume {
            warm: warm.into_iter().collect(),
            wide: size.x.max(size.z) + 2.0 * source.r,
            stirs,
            jet: source.way != V3::ZERO,
            air,
            source,
            means,
            motes: vec![],
            rng: Rng::new(0x736d_6f6b),
            time: 0.0,
        }
    }

    /// The same worked out only from `time` on, before which nothing has left the source.
    pub fn since(self, time: f32) -> Plume {
        Plume { time, ..self }
    }

    /// How much of what leaves the source a mote stands for, in cm^3.
    pub(crate) fn each(&self) -> f32 {
        let (s, m) = (&self.source, &self.means);
        s.area * s.leaves / (m.motes as f32 * m.rate) * if s.spots.len() > 1 { SEAM } else { 1.0 }
    }

    /// Detail that it has, in cm.
    pub(crate) fn fine(&self) -> f32 {
        self.source.r * if self.jet { 0.16 } else { 0.5 }
    }

    /// Share of what could be seen at `p` that has become visible there.
    pub(crate) fn formed(&self, p: V3) -> f32 {
        let from = (p - self.source.spots[0]).len() / self.wide;
        let x = ((from - CLEAR[0]) / (CLEAR[1] - CLEAR[0])).clamp(0.0, 1.0);
        if self.jet { x * x * (3.0 - 2.0 * x) } else { 1.0 }
    }

    fn emit(&mut self, dt: f32) {
        let s = &self.source;
        for &(i, area) in &self.warm {
            // Nothing burns or boils evenly.
            let p = self.air.place(i);
            let beat = (0.8 + 0.8 * waver(self.time * 1.1 + p.x * 0.5, p.z * 0.5)).max(0.0);
            let share = 1.0 - (-dt * beat * s.leaves * area / self.air.h.powi(3)).exp();
            let [x, y, z, warmth] = &mut self.air.flow[i];
            *warmth += (1.0 - *warmth).max(0.0) * share;
            let jet = s.way * s.leaves;
            for (v, jet) in [(x, jet.x), (y, jet.y), (z, jet.z)] {
                *v += (jet - *v) * share * self.stirs;
            }
        }
        for _ in 0..self.means.motes {
            let leaves = (0..12).find_map(|_| if self.jet { self.out() } else { self.off() });
            let Some((p, left, wide)) = leaves else { continue };
            // Spread over the tick, or each would come as a puff.
            let was = p - self.air.at(p).0 * (self.rng.f() * dt);
            self.motes.push(Mote { p, was, left, wide, born: self.time });
        }
    }

    /// Where a mote may leave a surface now, how much it stands for, and how
    /// wide it is.
    fn off(&mut self) -> Option<(V3, f32, f32)> {
        let (s, rng) = (&self.source, &mut self.rng);
        let spot = s.spots[rng.u32() as usize % s.spots.len()];
        // Where the cells of warm air over a wide surface meet, what comes off
        // it is swept together: it leaves along lines, which become curtains
        // and wisps.
        let apart = (s.area / s.spots.len() as f32).sqrt();
        let (a, d) = (TAU * rng.f(), (s.r + apart) * rng.f().sqrt());
        let p = spot + v3(d * a.cos(), s.r * rng.f(), d * a.sin());
        let on = s.spots.len() == 1 || seam(v3(p.x / CELL, self.time * 0.5, p.z / CELL), rng);
        on.then_some((p, 1.0, 0.0))
    }

    /// The same for an opening: it leaves all over, soon to mix, but for a few
    /// threads that tear off at the rim.
    fn out(&mut self) -> Option<(V3, f32, f32)> {
        let (s, t, rng) = (&self.source, self.time, &mut self.rng);
        let side = V3::Y.cross(s.way);
        let side = if side.len2() > 1e-6 { side.norm() } else { V3::X };
        let a = TAU * rng.f();
        let p = |d: f32| s.spots[0] + (side * a.cos() + side.cross(s.way) * a.sin()) * d;
        if rng.f() > THREADS {
            return Some((p(s.r * rng.f().sqrt()), MIST, 0.3 * s.r));
        }
        let there = 0.4 + 1.6 * waver(t * COMES, 7.0 + a.cos());
        (seam(v3(a.cos(), t * WANDERS, a.sin()), rng) && rng.f() < there).then(|| (p(s.r), DENSE, 0.0))
    }
}

/// Whether something leaves at `q`, where the lines that part cells meet.
fn seam(q: V3, rng: &mut Rng) -> bool {
    noise::gradient::<false>(V3x8::splat(q)).0.lane(0).abs() < SEAM * rng.f()
}

impl Process for Plume {
    type State = Vec<Mote>;

    fn state(&self) -> Vec<Mote> {
        self.motes.clone()
    }

    fn tick(&mut self) {
        let dt = 1.0 / self.means.rate;
        let t = self.time;
        // The air of a room is never still.
        let sway = |seed: f32| 3.0 * waver(t * 0.35, seed);
        let draft = self.source.draft + v3(sway(3.0), 0.0, sway(11.0));
        if t >= self.source.from && t < self.source.until {
            self.emit(dt);
        }
        self.air.advance(dt, draft);
        let (air, s, foot, top) = (&self.air, &self.source, self.source.spots[0], self.source.spots[0].y + self.source.tall);
        let spreads = SPREADS + (OPENS - SPREADS) * self.stirs;
        let far = |p: V3| if self.jet { (p - foot).len() } else { (p.y - foot.y).max(0.0) };
        let width = |p: V3| self.wide + spreads * far(p);
        let gone = 0.02 * if self.jet { MIST } else { 1.0 };
        // The eddies of a jet are as wide as it is there and go up with it.
        let beat = BILLOWS * s.leaves / self.wide;
        let eddy = |q: &Mote| {
            let side = (q.p - foot) / width(q.p);
            if self.stirs > 0.0 { v3(side.x, q.born * beat, side.z) } else { q.p / (air.h * EDDY) }
        };
        const PART: usize = 8192;
        let seed = self.rng.u32();
        let moved = par::map(self.motes.len().div_ceil(PART), |k| {
            let mut rng = Rng::new(seed ^ (k as u32).wrapping_mul(0x9e37_79b9));
            let part = &self.motes[k * PART..((k + 1) * PART).min(self.motes.len())];
            let mut out = Vec::with_capacity(part.len());
            let places: Vec<V3> = part.iter().map(eddy).collect();
            let small = eddies(&places, 1.0, t * (0.9 + TUMBLES * self.stirs));
            for (q, e) in part.iter().zip(small) {
                let (u, _) = air.at(q.p);
                let half = q.p + u * (0.5 * dt);
                let toss = v3(rng.f() - 0.5, rng.f() - 0.5, rng.f() - 0.5) * 0.03;
                // Thin and slow air flows smoothly, a wide column tumbles.
                let speed = u.len();
                let stir = stir(speed, width(q.p)).max(self.stirs);
                let (u, warmth) = air.at(half);
                let p = q.p + (u + e * (LIVELY * stir * speed)) * dt + toss;
                // Thinned out it dries up, what gets to the top fades, and in
                // time all of it is lost in the room.
                let thin = if s.dry > 0.0 { (1.0 - warmth / s.dry).max(0.0) } else { 0.0 };
                // Fast or slow, 2 % are left at the top.
                let last = 0.4 * s.tall;
                let high = ((p.y - top) / last + 1.0).max(0.0);
                let fades = 12.0 * high * high * u.y.max(3.0) / last;
                let left = q.left * (-dt * (LOST + 5.0 * thin + fades)).exp();
                let mixes = DIFFUSES + SMOOTH * self.stirs * MIXES * speed * width(q.p);
                let wide = if q.wide > 0.0 { (q.wide * q.wide + 2.0 * mixes * dt).sqrt() } else { 0.0 };
                if left > gone && air.holds(p) {
                    out.push(Mote { p, was: q.p, left, wide, ..*q });
                }
            }
            out
        });
        self.motes = moved.concat();
        self.time += dt;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fog, Bake};

    fn cup() -> Source {
        let spots = (0..60).map(|i| {
            let (a, r) = (i as f32 * 2.4, 3.0 * ((i as f32 + 0.5) / 60.0).sqrt());
            v3(r * a.cos(), 5.0, r * a.sin())
        });
        Source {
            spots: spots.collect(),
            r: 0.3,
            area: 28.0,
            degrees: 40.0,
            leaves: 3.0,
            way: V3::ZERO,
            dry: 0.2,
            tall: 16.0,
            draft: V3::ZERO,
            from: 0.0,
            until: 9.0,
        }
    }

    #[test]
    fn steam_rises_in_wisps_and_is_gone_before_the_top() {
        let mut bake = Bake::brief(8, Plume::new(cup(), &[], Care::Film));
        let fog = fog::exposed(&mut bake, 1.5, 1.52).unwrap();
        let hi = fog.hi();
        assert!(hi.y > 9.0 && hi.y < 23.0, "up to {}", hi.y);
        let at = |x: f32, y: f32, z: f32| fog.sample(V3x8::splat(v3(x, y, z))).lane(0);
        let layer = |y: f32| {
            let all: Vec<f32> = (0..400).map(|i| at((i % 20) as f32 * 0.4 - 4.0, y, (i / 20) as f32 * 0.4 - 4.0)).collect();
            (all.iter().sum::<f32>() / 400.0, all.iter().copied().fold(0.0, f32::max))
        };
        let (low, high) = (layer(5.4), layer(10.0));
        assert!(low.0 > 0.02 && high.0 < low.0, "{low:?} {high:?}");
        // Wisps, not fog: much of the air is clear, some is not.
        assert!(high.1 > 5.0 * high.0, "{high:?}");
    }

    /// Steam that goes on from a moment kept on the way is that of one run, bit for bit.
    #[test]
    fn moments_in_any_order_are_those_of_one_run() {
        let (mut jumps, mut straight) = (Bake::brief(8, Plume::new(cup(), &[], Care::Film)), Bake::new(Plume::new(cup(), &[], Care::Film)));
        let bits = |(a, b, f): (&Vec<Mote>, &Vec<Mote>, f32)| {
            let of = |m: &Mote| [m.p.x, m.p.y, m.p.z, m.was.x, m.was.y, m.was.z, m.left, m.wide, m.born].map(f32::to_bits);
            (a.iter().map(of).collect::<Vec<_>>(), b.iter().map(of).collect::<Vec<_>>(), f)
        };
        for t in [3.5, 1.5, 4.5, 0.75] {
            let (a, b) = (bits(jumps.at(t)), bits(straight.at(t)));
            assert!(!a.0.is_empty() && a == b, "another at {t} s");
        }
    }

    /// How much there is after `t` seconds, in cm^3 as dense as at the source, where its middle is and how high it gets.
    fn told(bake: &mut Bake<Plume>, t: f32) -> (f32, V3, f32) {
        let fog = fog::exposed(bake, t, t).unwrap();
        let (mut all, mut middle, mut high) = (0.0, V3::ZERO, 0.0);
        for i in 0..fog.n.iter().product() {
            let at = [i % fog.n[0], i / fog.n[0] % fog.n[1], i / fog.n[0] / fog.n[1]];
            let (v, p) = (fog.at(at), fog.lo + v3(at[0] as f32, at[1] as f32, at[2] as f32) * fog.h);
            (all, middle) = (all + v, middle + p * v);
            high = if v > 0.05 { p.y.max(high) } else { high };
        }
        (all * fog.h.powi(3), middle / all, high)
    }

    /// On its way up as well as later.
    #[test]
    fn a_glance_tells_the_same_of_steam_for_less() {
        let [mut film, mut glance] = [Care::Film, Care::Glance].map(|care| Bake::brief(8, Plume::new(cup(), &[], care)));
        for t in [0.3, 1.0] {
            let (f, g) = (told(&mut film, t), told(&mut glance, t));
            assert!((g.0 / f.0 - 1.0).abs() < 0.15 && (g.1 - f.1).len() < 0.5 && (g.2 - f.2).abs() < 1.0, "{g:?} for {f:?}");
        }
        let [film, glance] = [film, glance].map(|b| b.process().motes.len());
        assert!(glance * 5 < film, "{glance} motes for {film}");
    }

    #[test]
    fn threads_that_rise_high_have_a_finer_net() {
        let wide = |tall: f32, spread: f32| Care::Glance.means(&Source { tall, spots: vec![V3::ZERO, V3::X * spread], ..cup() }).wide;
        assert_eq!([wide(16.0, 6.0), wide(40.0, 0.0), wide(60.0, 0.0), wide(60.0, 30.0)], [16, 16, 32, 16]);
    }

    #[test]
    fn steam_begun_late_is_soon_as_if_it_had_always_been() {
        let [always, late] = [0.0, 5.0].map(|time| told(&mut Bake::brief(8, Plume::new(cup(), &[], Care::Glance).since(time)), 8.0 - time));
        assert!((late.0 / always.0 - 1.0).abs() < 0.15 && (late.1 - always.1).len() < 0.5 && (late.2 - always.2).abs() < 1.0, "{late:?} for {always:?}");
    }
}
