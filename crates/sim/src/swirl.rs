//! One liquid spreading in another, as it looks from above: what is poured
//! goes under, wells up in clouds, and is drawn out into threads by the
//! eddies it has set going until everything is one colour.

use crate::froth::Plunge;
use crate::stream::waver;
use crate::vessel::Vessel;
use em_base::{hash, par, Fx8, V3x8};
use em_field::noise;

/// Points along each side of the square, and how many of them make one step
/// of the coarser net the motion is known on.
pub const POINTS: usize = 256;
const COARSE: usize = 4;
const NET: usize = POINTS / COARSE + 1;

pub struct Swirl {
    /// Position of the first point, and distance between points.
    pub lo: (f32, f32),
    pub h: f32,
    /// Share of the poured liquid at every point of the surface.
    pub share: Vec<f32>,
    /// Speed of the eddies, and turns of the whole in radians per second.
    churn: f32,
    turn: f32,
    time: f32,
    /// Where in the noise its clouds and eddies are read, so that no two look alike.
    chance: f32,
}

/// Share of the poured liquid in a cloud that has just come up.
const CLOUD: f32 = 0.75;

impl Swirl {
    /// Still liquid in the square of half width `half` around `center`. Another
    /// `seed` makes other clouds and eddies.
    pub fn new(center: (f32, f32), half: f32, seed: u32) -> Swirl {
        let h = 2.0 * half / (POINTS - 1) as f32;
        let lo = (center.0 - half, center.1 - half);
        Swirl { lo, h, share: vec![0.0; POINTS * POINTS], churn: 0.0, turn: 0.0, time: 0.0, chance: 60.0 * hash::unit(hash::mix32(seed)) }
    }

    /// Go on for `dt` in liquid standing `level` high, all of which holds
    /// `mean` of the poured one.
    pub fn advance(&mut self, dt: f32, vessel: &Vessel, level: f32, mean: f32, jets: &[Plunge]) {
        self.time += dt;
        let t = self.time;
        let power: f32 = jets.iter().map(|j| j.rate * j.speed).sum();
        // Eddies are fed by the jet and wear out by themselves, the more
        // slowly the weaker they are. No jet is quite central.
        let size = vessel.wall(level, 0.0);
        let fed = 0.05 * power / (size * size);
        self.churn += dt * (fed * 4.0 - self.churn * self.churn / size);
        self.turn += dt * (0.25 * fed - 0.35 * self.turn);
        let flow = self.flow(vessel, level, jets);
        let was = std::mem::take(&mut self.share);
        let (lo, h) = (self.lo, self.h);
        let at = |x: f32, z: f32| cubic(&was, x.clamp(1.0, POINTS as f32 - 2.01), z.clamp(1.0, POINTS as f32 - 2.01));
        let k = dt / h;
        // Clouds come up around the jet, now here, now there.
        let chance = self.chance;
        let clouds: Vec<(f32, f32, f32, f32)> = jets.iter().flat_map(|j| (0..5).map(move |i| {
            let seed = 80.0 + chance + 3.0 * i as f32;
            let wide = 0.45 * size;
            let (x, z) = (waver(t * 1.1, seed) * wide, waver(t * 1.1, seed + 1.0) * wide);
            let strong = (0.4 + waver(t * 2.0, seed + 2.0)).max(0.0) * (j.rate / 4.0).min(2.0);
            (j.at.x + x, j.at.z + z, 0.1 * size, strong * 2.2)
        })).collect();
        let settle = 1.0 - (-dt / 4.0).exp();
        let point = |i: usize| {
            let (x, z) = ((i % POINTS) as f32, (i / POINTS) as f32);
            // Where it was half a step ago tells which way it came.
            let u = flow.at(x, z);
            let u = flow.at(x - 0.5 * k * u.0, z - 0.5 * k * u.1);
            let mut c = at(x - k * u.0, z - k * u.1);
            let (px, pz) = (lo.0 + x * h, lo.1 + z * h);
            for &(cx, cz, r, strong) in &clouds {
                let d = ((px - cx).powi(2) + (pz - cz).powi(2)) / (r * r);
                if d < 9.0 {
                    c += (CLOUD - c).max(0.0) * (1.0 - (-dt * strong * (-d).exp()).exp());
                }
            }
            c + (mean - c) * settle
        };
        const ROWS: usize = 16;
        self.share = par::map(POINTS / ROWS, |b| {
            (b * ROWS * POINTS..(b + 1) * ROWS * POINTS).map(point).collect::<Vec<f32>>()
        })
        .concat();
    }

    /// Velocities on the coarse net.
    fn flow(&self, vessel: &Vessel, level: f32, jets: &[Plunge]) -> Flow {
        let step = self.h * COARSE as f32;
        let size = vessel.wall(level, 0.0);
        let place = |i: usize| (self.lo.0 + (i % NET) as f32 * step, self.lo.1 + (i / NET) as f32 * step);
        // Eddies of two sizes as the curl of a stream function, which is zero
        // along the wall so that nothing goes through it.
        let (big, small) = (0.55 * size, 0.2 * size);
        let mut turning = vec![0.0f32; NET * NET];
        for (b, out) in turning.chunks_mut(8).enumerate() {
            let at = |k: usize| place((b * 8 + k).min(NET * NET - 1));
            let p = |s: f32, seed: f32, pace: f32| V3x8::new(
                Fx8::from_array(std::array::from_fn(|k| at(k).0 / s)),
                Fx8::splat(seed + self.time * pace),
                Fx8::from_array(std::array::from_fn(|k| at(k).1 / s)),
            );
            let a = noise::gradient::<false>(p(big, 3.7 + self.chance, 0.35)).0;
            let c = noise::gradient::<false>(p(small, 17.3 + self.chance, 0.8)).0;
            for (k, o) in out.iter_mut().enumerate() {
                let (x, z) = at(k);
                let free = (vessel.shore(level, x, z).0 / (0.35 * size)).clamp(0.0, 1.0);
                let free = free * free * (3.0 - 2.0 * free);
                let off = (x - vessel.foot.x).powi(2) + (z - vessel.foot.z).powi(2);
                let whole = 0.5 * self.turn * (size * size - off).max(0.0);
                *o = free * (self.churn * (big * a.lane(k) + 0.7 * small * c.lane(k))) + whole;
            }
        }
        let v = |i: usize| {
            let (x, z) = (i % NET, i / NET);
            let d = |a: usize, b: usize| (turning[b] - turning[a]) / (2.0 * step);
            let inner = x > 0 && z > 0 && x + 1 < NET && z + 1 < NET;
            let (mut u, mut w) = if inner { (d(i - NET, i + NET), -d(i - 1, i + 1)) } else { (0.0, 0.0) };
            // What wells up pushes the rest aside.
            let (px, pz) = place(i);
            for j in jets {
                let (dx, dz) = (px - j.at.x, pz - j.at.z);
                let off = dx.hypot(dz) / (0.5 * size);
                let free = (vessel.shore(level, px, pz).0 / size).clamp(0.0, 1.0);
                let k = 0.9 * self.churn * (-off * off).exp() * free / (0.5 * size);
                (u, w) = (u + dx * k, w + dz * k);
            }
            (u, w)
        };
        Flow((0..NET * NET).map(v).collect())
    }

    /// Share at a place, given one of its states.
    pub fn sample(&self, share: impl Fn(usize) -> f32, x: f32, z: f32) -> f32 {
        let top = POINTS as f32 - 1.01;
        let (x, z) = (((x - self.lo.0) / self.h).clamp(0.0, top), ((z - self.lo.1) / self.h).clamp(0.0, top));
        let (i, j) = (x as usize, z as usize);
        let (f, g) = (x - i as f32, z - j as f32);
        let row = |j: usize| share(j * POINTS + i) * (1.0 - f) + share(j * POINTS + i + 1) * f;
        row(j) * (1.0 - g) + row(j + 1) * g
    }
}

/// Velocities on the coarse net, asked for at the points of the fine one.
struct Flow(Vec<(f32, f32)>);

impl Flow {
    fn at(&self, x: f32, z: f32) -> (f32, f32) {
        let top = (NET - 1) as f32 - 0.01;
        let (x, z) = ((x / COARSE as f32).clamp(0.0, top), (z / COARSE as f32).clamp(0.0, top));
        let (i, j) = (x as usize, z as usize);
        let (f, g) = (x - i as f32, z - j as f32);
        let k = j * NET + i;
        let m = |a: (f32, f32), b: (f32, f32), f: f32| (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
        m(m(self.0[k], self.0[k + 1], f), m(self.0[k + NET], self.0[k + NET + 1], f), g)
    }
}

/// Value between points by cubics that pass through them, never beyond the
/// four around: threads stay thin and nothing rings.
fn cubic(f: &[f32], x: f32, z: f32) -> f32 {
    let (i, j) = (x as usize, z as usize);
    let w = |t: f32| [
        t * (-0.5 + t * (1.0 - 0.5 * t)),
        1.0 + t * t * (1.5 * t - 2.5),
        t * (0.5 + t * (2.0 - 1.5 * t)),
        t * t * (0.5 * t - 0.5),
    ];
    let (wx, wz) = (w(x - i as f32), w(z - j as f32));
    let mut v = 0.0;
    for (b, wz) in wz.iter().enumerate() {
        let row = &f[(j + b - 1) * POINTS + i - 1..][..4];
        v += wz * (row[0] * wx[0] + row[1] * wx[1] + row[2] * wx[2] + row[3] * wx[3]);
    }
    let k = j * POINTS + i;
    let near = [f[k], f[k + 1], f[k + POINTS], f[k + POINTS + 1]];
    let (lo, hi) = near.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v)));
    v.clamp(lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, V3};

    #[test]
    fn clouds_come_up_stay_inside_and_end_as_one_colour() {
        let cast = |o: V3, d: V3| if d.y < 0.0 { Some(o.y) } else { (o.y < 8.0).then(|| 4.0 - o.x.hypot(o.z)) };
        let mug = Vessel::find(v3(0.0, 9.0, 0.0), cast).unwrap();
        let mut s = Swirl::new((0.0, 0.0), 5.0, 1);
        let jet = Plunge { at: v3(0.5, 6.0, 0.0), r: 0.2, speed: 120.0, rate: 8.0 };
        (0..60).for_each(|_| s.advance(1.0 / 40.0, &mug, 6.0, 0.03, &[jet]));
        let spread = |s: &Swirl| {
            let inside = |i: &usize| {
                let (x, z) = (s.lo.0 + (i % POINTS) as f32 * s.h, s.lo.1 + (i / POINTS) as f32 * s.h);
                x.hypot(z) < 3.9
            };
            let all: Vec<f32> = (0..POINTS * POINTS).filter(inside).map(|i| s.share[i]).collect();
            let mean = all.iter().sum::<f32>() / all.len() as f32;
            let off = all.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / all.len() as f32;
            (mean, off.sqrt(), all.iter().copied().fold(0.0, f32::max))
        };
        let (mean, off, most) = spread(&s);
        assert!(off > 0.05 && most <= CLOUD + 1e-4 && mean > 0.03, "{mean} {off} {most}");
        assert!(s.churn > 2.0 && s.churn < 40.0, "{}", s.churn);
        (0..150).for_each(|_| s.advance(0.2, &mug, 6.0, 0.1, &[]));
        let (mean, off, _) = spread(&s);
        assert!((mean - 0.1).abs() < 0.01 && off < 0.01, "{mean} {off}");
    }

    #[test]
    fn no_two_pours_look_alike() {
        let cast = |o: V3, d: V3| if d.y < 0.0 { Some(o.y) } else { (o.y < 8.0).then(|| 4.0 - o.x.hypot(o.z)) };
        let mug = Vessel::find(v3(0.0, 9.0, 0.0), cast).unwrap();
        let jet = Plunge { at: v3(0.5, 6.0, 0.0), r: 0.2, speed: 120.0, rate: 8.0 };
        let share = |seed: u32| {
            let mut s = Swirl::new((0.0, 0.0), 5.0, seed);
            (0..40).for_each(|_| s.advance(1.0 / 40.0, &mug, 6.0, 0.03, &[jet]));
            s.share
        };
        let one = share(1);
        assert!(one == share(1));
        let other = share(2);
        let (off, all) = one.iter().zip(&other).fold((0.0, 0.0), |(o, s), (a, b)| (o + (a - b).abs(), s + a + b));
        assert!(off / all > 0.2, "{}", off / all);
    }
}
