//! Steam and smoke: motes that the air above something warm carries along.
//!
//! The air is known on a coarse net only. Motes follow it exactly, so what
//! they draw stays sharp however far it is stretched and folded; a density
//! blurred on a net step by step would turn into fog.

use crate::air::{Air, VISCOSITY};
use crate::bake::{Bake, Process, RATE};
use crate::eddies::eddies;
use crate::sdf::distance;
use crate::stream::waver;
use em_base::hash::Rng;
use em_base::{par, v3, Aabb, Xf, V3, V3x8};
use em_field::{noise, Lattice};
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
    /// tens off something that glows, more than a hundred out of a spout.
    pub degrees: f32,
    pub leaves: f32,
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
        all.into_iter().chain(self.spots.iter().chain([&self.draft]).flat_map(|p| [p.x, p.y, p.z]))
    }

    fn bounds(&self) -> Aabb {
        let mut b = Aabb::EMPTY;
        self.spots.iter().for_each(|&p| b.grow(p));
        b
    }
}

/// A bit of steam or smoke, now and a tick ago.
#[derive(Copy, Clone, Debug)]
pub struct Mote {
    pub p: V3,
    pub was: V3,
    /// What is left of it, from 1 down.
    pub left: f32,
    /// When it left the source.
    born: f32,
}

pub struct Plume {
    air: Air,
    source: Source,
    motes: Vec<Mote>,
    /// Points of the air's net that the source warms, and how many cm^2 of it
    /// belong to each.
    warm: Vec<(usize, f32)>,
    /// How wide the source is, and how much it stirs the air, from 0 to 1.
    wide: f32,
    stirs: f32,
    rng: Rng,
    time: f32,
}

/// Motes set free per tick.
const MOTES: usize = 1000;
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
/// Share per second that gets lost in the room whatever happens.
const LOST: f32 = 0.5;
/// How much wider a plume gets per cm on its way up.
const SPREADS: f32 = 0.1;
/// Points of the air's net from side to side and from bottom to top.
const WIDE: usize = 32;
const HIGH: usize = 64;
/// Steps of the drawn net per layer of the source, and most points it has.
const FINE: f32 = 2.0;
const POINTS: f32 = 4e6;
/// Greatest density drawn, where the source's is 1.
const MOST: f32 = 1.5;

/// How much air tumbles that goes at some speed over some width, from 0 to 1.
fn stir(speed: f32, wide: f32) -> f32 {
    ((speed * wide / VISCOSITY - CALM) / (STIRRED - CALM)).clamp(0.0, 1.0)
}

impl Plume {
    /// The box it is worked out in.
    pub fn room(source: &Source) -> Aabb {
        let b = source.bounds();
        let (c, size) = (b.center(), b.size());
        // Room to sway on both sides, and to rise.
        let wide = (1.6 * size.x.max(size.z) + 3.0).max(0.4 * source.tall);
        let h = (wide / WIDE as f32).max(1.15 * source.tall / HIGH as f32);
        let half = 0.5 * WIDE as f32 * h;
        let lo = v3(c.x - half, b.lo.y - 3.0 * h, c.z - half);
        Aabb::new(lo, lo + v3(2.0 * half, HIGH as f32 * h, 2.0 * half))
    }

    /// `parts` stand in the way of the air.
    pub fn new(source: Source, parts: &[(&Mesh, Xf)]) -> Plume {
        let room = Plume::room(&source);
        let h = room.size().x / WIDE as f32;
        let wall = (!parts.is_empty()).then(|| distance(parts, room, h, 2.0 * h));
        // Walls thinner than the net is wide still hold the air back.
        let solid = |p: V3| wall.as_ref().is_some_and(|w| w.sample(p).0 < 0.5 * h);
        let flux = source.leaves * 2.0 * source.r;
        let stirs = stir(source.leaves, 2.0 * source.r);
        let air = Air::new(room.lo, [WIDE, HIGH, WIDE], h, source.degrees, VISCOSITY + stirs * MIXES * flux, solid);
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
            air,
            source,
            motes: vec![],
            rng: Rng::new(0x736d_6f6b),
            time: 0.0,
        }
    }

    /// How much of what leaves the source a mote stands for, in cm^3.
    fn each(&self) -> f32 {
        let s = &self.source;
        s.area * s.leaves / (MOTES as f32 * RATE) * if s.spots.len() > 1 { SEAM } else { 1.0 }
    }

    fn emit(&mut self, dt: f32) {
        let s = &self.source;
        for &(i, area) in &self.warm {
            // Nothing burns or boils evenly.
            let p = self.air.place(i);
            let beat = (0.8 + 0.8 * waver(self.time * 1.1 + p.x * 0.5, p.z * 0.5)).max(0.0);
            let share = 1.0 - (-dt * beat * s.leaves * area / self.air.h.powi(3)).exp();
            let [_, up, _, warmth] = &mut self.air.flow[i];
            *warmth += (1.0 - *warmth).max(0.0) * share;
            *up += (s.leaves - *up).max(0.0) * share * self.stirs;
        }
        // Where the cells of warm air over a wide surface meet, what comes
        // off it is swept together: it leaves along lines, which become
        // curtains and wisps.
        let wide = s.spots.len() > 1;
        // A jet fills no more than its opening.
        let apart = if self.stirs > 0.0 { 0.0 } else { (s.area / s.spots.len() as f32).sqrt() };
        let mut left = MOTES;
        for _ in 0..12 * MOTES {
            let spot = s.spots[self.rng.u32() as usize % s.spots.len()];
            let (a, d) = (TAU * self.rng.f(), (s.r + apart) * self.rng.f().sqrt());
            let p = spot + v3(d * a.cos(), s.r * self.rng.f(), d * a.sin());
            if wide {
                let q = V3x8::splat(v3(p.x / CELL, self.time * 0.5, p.z / CELL));
                if noise::gradient::<false>(q).0.lane(0).abs() > SEAM * self.rng.f() {
                    continue;
                }
            }
            // Spread over the tick, or each would come as a puff.
            let was = p - self.air.at(p).0 * (self.rng.f() * dt);
            self.motes.push(Mote { p, was, left: 1.0, born: self.time });
            left -= 1;
            if left == 0 {
                break;
            }
        }
    }
}

impl Process for Plume {
    type State = Vec<Mote>;

    fn state(&self) -> Vec<Mote> {
        self.motes.clone()
    }

    fn tick(&mut self) {
        let dt = 1.0 / RATE;
        let t = self.time;
        // The air of a room is never still.
        let sway = |seed: f32| 3.0 * waver(t * 0.35, seed);
        let draft = self.source.draft + v3(sway(3.0), 0.0, sway(11.0));
        if t >= self.source.from && t < self.source.until {
            self.emit(dt);
        }
        self.air.advance(dt, draft);
        let (air, s) = (&self.air, &self.source);
        let (foot, top) = (s.spots[0], s.spots[0].y + s.tall);
        let spreads = SPREADS + (OPENS - SPREADS) * self.stirs;
        let width = |p: V3| self.wide + spreads * (p.y - foot.y).max(0.0);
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
                if left > 0.02 && air.holds(p) {
                    out.push(Mote { p, was: q.p, left, ..*q });
                }
            }
            out
        });
        self.motes = moved.concat();
        self.time += dt;
    }
}

/// How dense it is while the shutter is open, 1 being fresh from the source.
pub fn exposed(bake: &mut Bake<Plume>, open: f32, close: f32) -> Option<Lattice> {
    bake.run(open);
    bake.run(close);
    // Several moments on the way stand for the whole of it.
    const MOMENTS: usize = 4;
    let at = |k: usize| open + (close - open) * (k as f32 + 0.5) / MOMENTS as f32;
    let seen: Vec<(&[Mote], f32)> = (0..MOMENTS).map(|k| bake.get(at(k))).map(|(_, m, f)| (&m[..], f)).collect();
    let mut b = Aabb::EMPTY;
    seen.iter().flat_map(|s| s.0).for_each(|m| [m.p, m.was].into_iter().for_each(|p| b.grow(p)));
    if b.lo.x > b.hi.x {
        return None;
    }
    let (size, each) = (b.size(), bake.process().each());
    let h = (bake.process().source.r / FINE).max((size.x * size.y * size.z / POINTS).cbrt());
    let lo = b.lo - V3::splat(4.0 * h);
    let n = ((b.hi - lo) / h).map(|v| v.ceil() + 4.0);
    let n = [n.x as usize, n.y as usize, n.z as usize];
    let mut all = vec![0.0f32; n.iter().product()];
    for (motes, f) in seen {
        for q in motes {
            splat(&mut all, n, (q.was.mix(q.p, f) - lo) / h, q.left * each / (h * h * h * MOMENTS as f32));
        }
    }
    even(&mut all, n);
    // Air cannot be squeezed, so nothing in it gets denser than it was at the
    // source; motes that bunch up a little would say otherwise.
    all.iter_mut().filter(|v| **v > 0.0).for_each(|v| *v = MOST * (1.0 - (-*v / MOST).exp()));
    Some(Lattice::new(lo, h, n, all))
}

/// Spread `m` over the 27 points around `q` with quadratic splines.
fn splat(v: &mut [f32], n: [usize; 3], q: V3, m: f32) {
    let cell = |v: f32, n: usize| {
        let i = (v + 0.5).clamp(1.0, n as f32 - 2.0) as usize;
        let d = (v - i as f32).clamp(-0.5, 0.5);
        (i - 1, [0.5 * (0.5 - d).powi(2), 0.75 - d * d, 0.5 * (0.5 + d).powi(2)])
    };
    let ((x, wx), (y, wy), (z, wz)) = (cell(q.x, n[0]), cell(q.y, n[1]), cell(q.z, n[2]));
    for (c, wz) in wz.iter().enumerate() {
        for (b, wy) in wy.iter().enumerate() {
            let i = x + n[0] * (y + b + n[1] * (z + c));
            let w = m * wy * wz;
            v[i..i + 3].iter_mut().zip(wx).for_each(|(v, wx)| *v += w * wx);
        }
    }
}

/// Take the graininess of single motes out: each point becomes half of itself
/// and half of its neighbours, along each axis in turn.
fn even(v: &mut [f32], n: [usize; 3]) {
    for step in [1, n[0], n[0] * n[1]] {
        // What stood in the layer before.
        let mut before = vec![0.0; step];
        for k in 0..v.len() / step - 1 {
            let (now, next) = v[k * step..].split_at_mut(step);
            for ((v, before), next) in now.iter_mut().zip(&mut before).zip(next) {
                let was = *v;
                *v = 0.5 * was + 0.25 * (*before + *next);
                *before = was;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            dry: 0.2,
            tall: 16.0,
            draft: V3::ZERO,
            from: 0.0,
            until: 9.0,
        }
    }

    #[test]
    fn steam_rises_in_wisps_and_is_gone_before_the_top() {
        let mut bake = Bake::brief(8, || Plume::new(cup(), &[]));
        let fog = exposed(&mut bake, 1.5, 1.52).unwrap();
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
}
