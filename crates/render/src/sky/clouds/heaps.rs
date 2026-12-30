//! The shape of heaped clouds: where there are droplets, and how many.
//!
//! A sheet of them grows from one level, the height at which rising air begins
//! to condense. Each heap is a rounded body on that level. Where it still grows
//! it is covered with bubbles upon bubbles and has a hard edge; elsewhere dry
//! air has mixed in and it dissolves into rags one can see through. Such an
//! edge is as rough at one scale as at any other, down to the finest that a
//! picture shows (Lovejoy 1982), and this is what tells a cloud from a cut-out.

use super::march::{Detail, Droplets};
use em_base::hash::Rng;
use em_base::simd::columns4;
use em_base::{hash, par, v3, Fx8, Ix8, V3x8, V3};
use em_field::noise;

/// Heaps leave the disc of the sun free if they end this far beside the way to
/// it: per distance, and for the bubbles that stand out from them.
const CLEAR: (f32, f32) = (0.015, 0.25);
/// How far bubbles and rags stand out from the smooth body at most, in units of
/// the distance between heaps.
const OUT: f32 = 0.42;
/// How far rags hang below the level that heaps stand on, in the same units.
const HANG: f32 = 0.06;
/// Exponent of the mean that joins neighbouring heaps, as a power of two.
const JOIN: usize = 3;
/// Layers of rags: each is twice as fine as the one before.
const RAGS: u32 = 8;
/// Which of all the ways heaps could stand: one that leaves something to see on
/// every side, some of it close to where a low sun is put.
const LAYOUT: u32 = 6;

/// Largest radius of a heap in units of the distance between them.
const LARGE: f32 = 0.6;
/// Length of a step in a heap, in the same units.
const FINE: f32 = 0.007;

fn splat(v: f32) -> Fx8 {
    Fx8::splat(v)
}

/// A heap that stands at `x` and `z`, with radius `r`, all in units of the
/// distance between heaps. Where none stands `r` is 0.
#[derive(Copy, Clone)]
#[repr(align(16))]
struct Heap([f32; 4]);

/// A sheet of heaped clouds. Lengths are in kilometres.
pub struct Heaps {
    /// Height of the level they grow from.
    base: f32,
    /// Distance between neighbours.
    size: f32,
    /// Height of a heap relative to its radius.
    tall: f32,
    /// One for every cell of a square lattice around the eye, `side` cells wide.
    all: Vec<Heap>,
    side: usize,
}

impl Heaps {
    /// Heaps as far as `far` km that grow from the height `base`. They take
    /// `cover` of the places there are, but leave the disc of the sun free.
    pub fn new(base: f32, size: f32, tall: f32, cover: f32, to_sun: V3, far: f32) -> Heaps {
        let half = (far / size).ceil() as i32 + 1;
        let side = 2 * half as usize + 1;
        let row = |j: usize| {
            let heap = |i: usize| {
                let (i, j) = (i as i32 - half, j as i32 - half);
                let mut r = Rng::new(hash::combine(hash::combine(LAYOUT, i as u32), j as u32));
                let (x, z) = (i as f32 + r.f(), j as f32 + r.f());
                // Heaps gather in streets and leave wide gaps elsewhere, where
                // they are smaller.
                let crowd = noise::gradient::<false>(V3x8::splat(v3(x * 0.21, 25.3, z * 0.21))).0.lane(0);
                let share = ((crowd * 0.8 + cover - r.f()) * 5.0).clamp(0.0, 1.0);
                // Many small ones, few large.
                let u = r.f();
                let wide = LARGE * (0.25 + 0.75 * u * u) * (0.75 + 0.5 * cover) * share;
                // Those that would hide the sun stay smaller, or away if little
                // would be left of them.
                let at = v3(x, base / size, z);
                let along = at.dot(to_sun).max(0.0);
                let room = (at.len2() - along * along).max(0.0).sqrt() - along * CLEAR.0 - CLEAR.1;
                let wide = if room > 0.6 * wide && wide > 0.07 { wide.min(room) } else { 0.0 };
                Heap([x, z, wide, 1.0 / ((0.7 * u + 0.65) * tall)])
            };
            (0..side).map(heap).collect::<Vec<_>>()
        };
        Heaps { base, size, tall, all: par::map(side, row).concat(), side }
    }

    /// How deep `p` lies below the smooth outline of the heaps, in units of
    /// `size`; negative outside.
    fn depth(&self, p: V3x8) -> Fx8 {
        let q = V3x8::new(p.x, p.y - self.base, p.z) * (1.0 / self.size);
        let bend = noise::gradient::<true>(q * 0.8 + V3x8::splat(v3(3.7, 0.0, 9.1))).1 * 0.16;
        let bend = bend + noise::gradient::<true>(q * 2.3 + V3x8::splat(v3(-1.9, 6.3, 2.2))).1 * 0.04;
        let (x, z) = (q.x + bend.x, q.z + bend.z);
        let most = self.side as f32 - 2.0;
        let cell = |x: Fx8| (x.floor() + (self.side / 2) as f32).clamp(1.0, most).to_int();
        let first = (cell(z) * Ix8::splat(self.side as i32) + cell(x)).to_array();
        let mut sum = Fx8::zero();
        for k in 0..9 {
            let next = (k / 3) * self.side as i32 + k % 3 - self.side as i32 - 1;
            let [mx, mz, r, slim] = columns4(first.map(|i| &self.all[(i + next) as usize].0));
            let (dx, dz) = (x - mx, z - mz);
            // Widest somewhat above the level they stand on.
            let dy = q.y * slim - r * 0.25;
            let far = (dx * dx + dz * dz + dy * dy).sqrt();
            let mut near = r.gt(Fx8::zero()).select((r - far + 1.0).max(Fx8::zero()), Fx8::zero());
            for _ in 0..JOIN {
                near = near * near;
            }
            sum += near;
        }
        for _ in 0..JOIN {
            sum = sum.sqrt();
        }
        sum - 1.0
    }

    /// What is too small to be told from its neighbours: rags where a cloud
    /// dissolves, and still finer bubbles where it is `hard`.
    fn rags(&self, q: V3x8, width: Fx8, hard: Fx8) -> Fx8 {
        let mut q = q * 4.3 + 3.7;
        let mut width = width * 4.3;
        let (mut torn, mut round, mut sum) = (0.24, 0.17, Fx8::zero());
        for _ in 0..RAGS {
            let keep = (splat(1.5) - width * 2.0).saturate();
            if !keep.gt(Fx8::zero()).any() {
                break;
            }
            let n = noise::gradient::<false>(q).0;
            sum += keep * hard.mix(n * torn, (n.abs() - 0.22) * round);
            q = V3x8::new(q.x * 1.63 - q.z * 1.27, q.y * 2.07 + 5.3, q.x * 1.27 + q.z * 1.63);
            width = width * 2.07;
            torn *= 0.7;
            round *= 0.66;
        }
        sum
    }

    /// Rounded bubbles on bubbles, with creases between them.
    fn bubbles(&self, q: V3x8, width: Fx8, layers: u32) -> Fx8 {
        let mut q = q * 1.9;
        let mut width = width * 1.9;
        let (mut amp, mut sum) = (0.36, Fx8::zero());
        for _ in 0..layers {
            let keep = (splat(1.6) - width * 2.0).saturate();
            if !keep.gt(Fx8::zero()).any() {
                break;
            }
            let near = noise::cells::<false>(q, Fx8::zero()).near;
            sum += (splat(0.32) - near * near) * keep * amp;
            q = q * 2.17 + V3x8::splat(v3(11.3, 4.7, -8.9));
            width = width * 2.17;
            amp *= 0.6;
        }
        sum
    }
}

impl Droplets for Heaps {
    fn span(&self) -> [f32; 2] {
        [self.base - HANG * self.size, self.base + self.size * (1.25 * LARGE * self.tall * 1.35 + OUT)]
    }

    fn size(&self) -> f32 {
        self.size
    }

    fn fine(&self, _: Fx8) -> Fx8 {
        splat(FINE * self.size)
    }

    fn droplets(&self, p: V3x8, width: Fx8, look: Detail) -> (Fx8, Fx8) {
        let depth = self.depth(p);
        if !depth.gt(splat(-OUT)).any() {
            return (Fx8::zero(), depth);
        }
        let scale = 1.0 / self.size;
        let q = V3x8::new(p.x, p.y - self.base, p.z) * scale;
        let width = width * scale;
        let high = q.y * (1.0 / self.tall);
        // Tops grow, flanks and whole heaps that are past it dissolve.
        let swirl = noise::gradient::<true>(q * 3.1 + V3x8::splat(v3(-2.3, 5.9, 0.7)));
        let growth = noise::gradient::<true>(q * 1.1 + V3x8::splat(v3(1.7, 8.1, -4.4)));
        let hard = (growth.0 * 1.5 + swirl.0 * 1.3 + high * 0.7 + 0.55).saturate();
        let mut out = depth;
        if look.bubbles > 0 {
            // Eddies pull the bubbles about.
            out += self.bubbles(q + growth.1 * 0.04 + swirl.1 * 0.025, width, look.bubbles) * hard.mix(splat(0.75), splat(1.15));
        }
        if look.rags {
            out += self.rags(q, width, hard);
        }
        // The level where droplets form is even, but not cut with a knife: rags
        // hang from it, and in places it is hazy.
        let level = q.y + swirl.0 * 0.02 + growth.0 * 0.03 + (out - depth) * 0.22;
        // Of a stretch as much counts as lies within: if all of it did or nothing,
        // the light would fall off in steps, with a line around each.
        let within = |deep: Fx8, soft: Fx8, over: f32| (deep + 0.5 * over) / (soft + over);
        let floor = within(level, hard.mix(splat(1.0 / 14.0), splat(1.0 / 45.0)), look.over[1]);
        let rise = within(out, hard.mix(splat(0.15), splat(0.018)), look.over[0]);
        let share = rise.min(floor).saturate();
        // Rising air gives off more and more of its water.
        (share * (share * 0.75 + 0.25) * (high * 1.6 + 0.4).min(Fx8::one()), out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Droplets at a point and `by` km beside it.
    fn pair(h: &Heaps, p: V3, by: f32) -> [f32; 2] {
        let look = Detail::FULL;
        [p, p + v3(by, 0.0, 0.0)].map(|p| h.droplets(V3x8::splat(p), splat(0.001), look).0.lane(0))
    }

    #[test]
    fn edges_are_rough_at_every_scale() {
        let h = Heaps::new(1.1, 1.7, 0.75, 0.5, V3::Y, 30.0);
        let mut r = Rng::new(3);
        let places: Vec<V3> = (0..60_000).map(|_| v3(r.f() * 24.0 - 12.0, 1.15 + r.f() * 1.3, r.f() * 24.0 - 12.0)).collect();
        // Of an edge that is smooth, half the distance shows half the change.
        let change = |by: f32| places.iter().map(|&p| pair(&h, p, by)).map(|[a, b]| (a - b).abs()).sum::<f32>();
        let (far, near) = (change(0.08), change(0.01));
        assert!(near > 0.22 * far, "{near} of {far}");
    }

    #[test]
    fn they_stand_on_one_level() {
        let h = Heaps::new(1.1, 1.7, 0.75, 0.5, V3::Y, 30.0);
        let mut r = Rng::new(4);
        let mut share = |high: f32| {
            let there = |_: usize| pair(&h, v3(r.f() * 24.0 - 12.0, 1.1 + high, r.f() * 24.0 - 12.0), 0.0)[0];
            (0..4000).map(there).filter(|&d| d > 0.0).count()
        };
        let (under, over) = (share(-0.12), share(0.12));
        assert!(over > 200 && under * 20 < over, "{under} below and {over} above");
    }

    /// Light goes through a cloud in a few long stretches, and one place speaks for all of
    /// each. Beside a cloud it counts for more and more as one comes nearer: if it did at
    /// once, there would be a line around the shade that falls on the next.
    #[test]
    fn a_stretch_counts_for_as_much_as_lies_within() {
        let h = Heaps::new(1.1, 1.7, 0.75, 0.5, V3::Y, 30.0);
        let most = |over: [f32; 2]| {
            let look = Detail { bubbles: 1, rags: false, over };
            let at = |line: usize, k: usize| v3(k as f32 * 0.02 - 10.0, 1.6, line as f32 - 10.0);
            let rho = |line: usize, k: usize| h.droplets(V3x8::splat(at(line, k)), splat(0.3), look).0.lane(0);
            (0..20 * 1000).map(|i| (rho(i / 1000, i % 1000) - rho(i / 1000, i % 1000 + 1)).abs()).fold(0.0, f32::max)
        };
        let (point, stretch) = (most([0.0; 2]), most([1.0, 0.5]));
        assert!(point > 0.5 && stretch < 0.1, "{point} by points, {stretch} by stretches");
    }

    /// What hangs from that level is not cut off below: hardly anything reaches as
    /// far down as they are looked for.
    #[test]
    fn nothing_cuts_their_lower_side() {
        let h = Heaps::new(1.1, 1.2, 1.0, 0.5, V3::Y, 30.0);
        let share = |y: f32| {
            let look = Detail::FULL;
            let at = |k: usize| V3x8::from_lanes(|l| v3((k % 60) as f32 * 0.7 - 21.0 + 0.09 * l as f32, y, (k / 60) as f32 * 0.7 - 21.0));
            (0..3600).map(|k| h.droplets(at(k), Fx8::zero(), look).0.gt(Fx8::zero()).select(Fx8::one(), Fx8::zero()).sum()).sum::<f32>() / 28800.0
        };
        let [low, _] = h.span();
        let (cut, level) = (share(low + 1e-4), share(h.base + 0.1 * h.size));
        assert!(cut < 0.02 * level, "{cut} of the sky is cut, {level} covered just above");
    }
}
