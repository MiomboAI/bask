//! Small waves on a liquid at rest in a vessel.
//!
//! In deep still water every wavelength keeps its own time, so waves are
//! advanced exactly per wavelength in Fourier space: gravity and surface
//! tension drive them, viscosity wears them out, and a thick liquid creeps
//! instead of swinging. Beyond the wall the surface goes on as its own mirror
//! image, which is what makes waves turn back there.

use crate::liquid::Liquid;
use crate::GRAVITY;
use em_base::fft::Fft;
use std::f32::consts::TAU;

pub struct Waves {
    /// Points along each side of the square they live on, and their distance.
    pub n: usize,
    pub h: f32,
    /// Position of the first point.
    pub lo: (f32, f32),
    /// Height over the level, and the speed potential at the surface.
    pub height: Vec<f32>,
    flow: Vec<f32>,
    /// Whether a point is in the vessel.
    pub open: Vec<bool>,
    ghosts: Vec<Ghost>,
    liquid: Liquid,
    fft: Fft,
    /// What one step does to a wave: height and flow from height and flow.
    turn: Vec<[f32; 4]>,
    /// Depth, step and churn `turn` was made for.
    made: (f32, f32, f32),
}

/// A point beyond the wall and what it copies: the corner of a square of four
/// points and the place in it.
struct Ghost {
    to: u32,
    from: u32,
    at: (f32, f32),
    fade: f32,
}

/// How far the mirror image reaches, in cm. Waves cover less in a step.
pub const MIRRORED: f32 = 1.5;
/// Slope from which crests topple, and the rate per second at which waves
/// with a mean slope of 1 would fade.
const STEEP: f32 = 0.7;
const TURMOIL: f32 = 14.0;

impl Waves {
    /// Still surface of `n` by `n` points around `center`.
    pub fn new(liquid: Liquid, center: (f32, f32), n: usize, h: f32) -> Waves {
        let half = 0.5 * (n as f32 - 1.0) * h;
        let zero = vec![0.0; n * n];
        Waves {
            n,
            h,
            lo: (center.0 - half, center.1 - half),
            height: zero.clone(),
            flow: zero,
            open: vec![false; n * n],
            ghosts: vec![],
            liquid,
            fft: Fft::new(n),
            turn: vec![],
            made: (0.0, 0.0, 0.0),
        }
    }

    pub fn place(&self, i: usize) -> (f32, f32) {
        (self.lo.0 + (i % self.n) as f32 * self.h, self.lo.1 + (i / self.n) as f32 * self.h)
    }

    /// Set the shore. `wall` gives for a place its distance to the wall,
    /// negative beyond it, and the direction away from the wall.
    pub fn shore(&mut self, wall: impl Fn(f32, f32) -> (f32, (f32, f32))) {
        self.ghosts.clear();
        for i in 0..self.n * self.n {
            let (x, z) = self.place(i);
            let (d, way) = wall(x, z);
            let was = std::mem::replace(&mut self.open[i], d > 0.0);
            if d > 0.0 {
                continue;
            }
            if was || d <= -MIRRORED {
                (self.height[i], self.flow[i]) = (0.0, 0.0);
            }
            if d > -MIRRORED {
                let q = ((x - 2.0 * d * way.0 - self.lo.0) / self.h, (z - 2.0 * d * way.1 - self.lo.1) / self.h);
                let c = (q.0.clamp(0.0, self.n as f32 - 1.01), q.1.clamp(0.0, self.n as f32 - 1.01));
                let k = (c.0 as usize, c.1 as usize);
                let fade = (2.0 * (1.0 + d / MIRRORED)).min(1.0);
                let at = (c.0 - k.0 as f32, c.1 - k.1 as f32);
                self.ghosts.push(Ghost { to: i as u32, from: (k.1 * self.n + k.0) as u32, at, fade });
            }
        }
    }

    /// Advance by `dt` over liquid `depth` deep, in which eddies stir as if it
    /// had `churn` cm^2/s more of viscosity.
    pub fn step(&mut self, dt: f32, depth: f32, churn: f32) {
        let far = |now: f32, then: f32| (now - then).abs() > 0.05 * then.max(0.02);
        if dt != self.made.1 || far(depth, self.made.0) || far(churn, self.made.2) {
            self.turn = turns(self.n, self.h, &self.liquid, depth, dt, churn);
            self.made = (depth, dt, churn);
        }
        let n = self.n;
        for f in [&mut self.height, &mut self.flow] {
            for g in &self.ghosts {
                let k = g.from as usize;
                let along = |k: usize| f[k] + (f[k + 1] - f[k]) * g.at.0;
                f[g.to as usize] = (along(k) + (along(k + n) - along(k)) * g.at.1) * g.fade;
            }
        }
        // Two real fields travel as the two parts of one complex one.
        let (re, im) = (&mut self.height, &mut self.flow);
        transform(&self.fft, re, im, n);
        for z in 0..=n / 2 {
            for x in 0..n {
                let (a, b) = (z * n + x, (n - z) % n * n + (n - x) % n);
                if a > b {
                    continue;
                }
                let [hh, hf, fh, ff] = self.turn[a];
                let height = (0.5 * (re[a] + re[b]), 0.5 * (im[a] - im[b]));
                let flow = (0.5 * (im[a] + im[b]), 0.5 * (re[b] - re[a]));
                let mix = |p: f32, q: f32| (height.0 * p + flow.0 * q, height.1 * p + flow.1 * q);
                let (h, f) = (mix(hh, hf), mix(fh, ff));
                (re[a], im[a]) = (h.0 - f.1, h.1 + f.0);
                (re[b], im[b]) = (h.0 + f.1, f.0 - h.1);
            }
        }
        // The same transform on swapped parts runs backwards.
        transform(&self.fft, im, re, n);
        let scale = 1.0 / (n * n) as f32;
        re.iter_mut().chain(im.iter_mut()).for_each(|v| *v *= scale);
        self.spend(dt);
        self.even();
    }

    /// High seas wear themselves out: the steeper the waves, the sooner their
    /// energy goes into eddies. Crests too steep to stand topple into their
    /// surroundings.
    fn spend(&mut self, dt: f32) {
        let n = self.n;
        let inside = |i: usize| (1..n - 1).contains(&(i % n)) && (1..n - 1).contains(&(i / n));
        let near = |f: &[f32], i: usize| [f[i - 1], f[i + 1], f[i - n], f[i + n]];
        let (mut steep, mut all, mut count) = (vec![], 0.0, 0);
        for i in (0..n * n).filter(|&i| self.open[i] && inside(i)) {
            let [a, b, c, d] = near(&self.height, i);
            let slope2 = ((b - a).powi(2) + (d - c).powi(2)) / (4.0 * self.h * self.h);
            (all, count) = (all + slope2, count + 1);
            if slope2 > STEEP * STEEP {
                steep.push((i, 0.8 * (1.0 - STEEP / slope2.sqrt())));
            }
        }
        for f in [&mut self.height, &mut self.flow] {
            let topple = |&(i, share): &(usize, f32)| (i, f[i] + (near(f, i).iter().sum::<f32>() * 0.25 - f[i]) * share);
            let fallen: Vec<(usize, f32)> = steep.iter().map(topple).collect();
            fallen.into_iter().for_each(|(i, v)| f[i] = v);
        }
        let fade = (-TURMOIL * (all / (count as f32).max(1.0)).sqrt() * dt).exp();
        self.height.iter_mut().chain(&mut self.flow).for_each(|v| *v *= fade);
    }

    /// Waves move liquid about, they do not make any.
    fn even(&mut self) {
        let open = self.open.iter().zip(&self.height).filter(|o| *o.0);
        let (n, sum) = open.fold((0, 0.0), |(n, s), (_, h)| (n + 1, s + h));
        let mean = sum / (n as f32).max(1.0);
        for (h, open) in self.height.iter_mut().zip(&self.open) {
            *h = if *open { *h - mean } else { 0.0 };
        }
    }

    /// Visit the points no farther than `r` from a place, with the square of
    /// their distance.
    fn around(&self, x: f32, z: f32, r: f32) -> impl Iterator<Item = (usize, f32)> {
        let (n, h, lo) = (self.n, self.h, self.lo);
        let span = move |c: f32, lo: f32| {
            let at = |v: f32| ((v - lo) / h).clamp(0.0, n as f32 - 1.0);
            at(c - r).ceil() as usize..at(c + r) as usize + 1
        };
        span(z, lo.1).flat_map(move |j| {
            span(x, lo.0).map(move |i| {
                let d = (lo.0 + i as f32 * h - x, lo.1 + j as f32 * h - z);
                (j * n + i, d.0 * d.0 + d.1 * d.1)
            })
        })
    }

    /// Push down for `dt` with `pressure` in the middle of a spot of radius `r`.
    pub fn press(&mut self, x: f32, z: f32, r: f32, pressure: f32, dt: f32) {
        for (i, d) in self.around(x, z, 2.5 * r) {
            self.flow[i] -= pressure / self.liquid.density * dt * (-d / (r * r)).exp();
        }
    }

    /// Raise the surface by `volume` in a spot of radius `r`.
    pub fn add(&mut self, x: f32, z: f32, r: f32, volume: f32) {
        let r = r.max(self.h);
        let high = volume / (std::f32::consts::PI * r * r);
        for (i, d) in self.around(x, z, 2.5 * r) {
            self.height[i] += high * (-d / (r * r)).exp();
        }
    }

    /// Height over the level by cubic splines, with its slopes.
    pub fn sample(&self, x: f32, z: f32) -> (f32, f32, f32) {
        smooth(&self.height, self.n, (x - self.lo.0) / self.h, (z - self.lo.1) / self.h, self.h)
    }
}

/// Cubic B-spline through values on an `n` wide square, at `(x, z)` cells.
pub fn smooth(f: &[f32], n: usize, x: f32, z: f32, h: f32) -> (f32, f32, f32) {
    let top = n as f32 - 2.01;
    let (x, z) = (x.clamp(1.0, top), z.clamp(1.0, top));
    let (i, j) = (x as usize, z as usize);
    let (wx, wz) = (crate::grid::spline(x - i as f32), crate::grid::spline(z - j as f32));
    let (mut v, mut dx, mut dz) = (0.0, 0.0, 0.0);
    for (b, wz) in wz.iter().enumerate() {
        let row = &f[(j + b - 1) * n + i - 1..][..4];
        let (mut s, mut d) = (0.0, 0.0);
        for (f, w) in row.iter().zip(&wx) {
            s += f * w.0;
            d += f * w.1;
        }
        v += s * wz.0;
        dx += d * wz.0;
        dz += s * wz.1;
    }
    (v, dx / h, dz / h)
}

/// Two-dimensional transform of a square of `n` by `n` complex numbers.
fn transform(fft: &Fft, re: &mut [f32], im: &mut [f32], n: usize) {
    fft.along(re, im, 1);
    fft.along(re, im, n);
}

/// For every wave vector, what a step of `dt` makes of height and flow.
fn turns(n: usize, h: f32, l: &Liquid, depth: f32, dt: f32, churn: f32) -> Vec<[f32; 4]> {
    let still = l.viscosity / l.density;
    let nu = still + churn;
    let one = |i: usize| -> [f32; 4] {
        let along = |i: usize| (if i <= n / 2 { i as f32 } else { i as f32 - n as f32 }) * TAU / (n as f32 * h);
        let k2 = along(i % n).powi(2) + along(i / n).powi(2);
        if k2 == 0.0 {
            return [1.0, 0.0, 0.0, 1.0];
        }
        let k = k2.sqrt();
        // Height grows with `rise` times flow, flow falls with `back` times
        // height and is worn down at `2 wear`.
        let rise = k * (k * depth).tanh();
        let back = GRAVITY + l.tension / l.density * k2;
        let swing = rise * back;
        let slow = (nu * k2).powi(2) / swing;
        // Friction at the walls outlasts that inside for long waves.
        let wear = nu * k2 * (2.0 - slow / (1.0 + slow)) + 0.35 * (still / 0.01).sqrt().min(3.0);
        let s2 = wear * wear - swing;
        let (c, s) = if s2 < 0.0 {
            let w = (-s2).sqrt();
            ((w * dt).cos(), (w * dt).sin() / w)
        } else {
            let w = s2.sqrt().max(1e-6);
            let (up, down) = (((w - wear) * dt).exp(), ((-w - wear) * dt).exp());
            // Already holds the decay, so take it out again below.
            let e = (wear * dt).min(60.0).exp();
            (0.5 * (up + down) * e, 0.5 * (up - down) * e / w)
        };
        let fade = (-(wear * dt).min(60.0)).exp();
        [fade * (c + wear * s), fade * rise * s, -fade * back * s, fade * (c - wear * s)]
    };
    (0..n * n).map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;


    /// Round vessel of radius `r`, its surface shaped by `f(distance)`.
    fn cup(l: Liquid, r: f32, f: impl Fn(f32) -> f32) -> Waves {
        let mut w = Waves::new(l, (0.0, 0.0), 128, 0.1);
        w.shore(|x, z| {
            let d = x.hypot(z).max(1e-6);
            (r - d, (-x / d, -z / d))
        });
        for i in 0..w.n * w.n {
            let (x, z) = w.place(i);
            w.height[i] = if w.open[i] { f(x.hypot(z)) } else { 0.0 };
        }
        w
    }

    #[test]
    fn water_swings_in_a_cup_at_the_right_pace() {
        // First round mode: the zero 3.8317 of J1, here by its series.
        let (r, k) = (4.0, 3.8317 / 4.0);
        let j0 = |x: f32| {
            let q = -x * x / 4.0;
            (1..12).fold((1.0, 1.0), |(s, t), i| (s + t * q / (i * i) as f32, t * q / (i * i) as f32)).0
        };
        let mut w = cup(Liquid::kitchen(0.001), r, |d| 0.1 * j0(k * d));
        let pace = ((GRAVITY * k + 70.0 * k.powi(3)) * (k * 5.0f32).tanh()).sqrt();
        let dt = 1.0 / 240.0;
        // Count the time between two crossings of the level at the centre.
        let (mut last, mut crossed) = (w.sample(0.0, 0.0).0, vec![]);
        for i in 1..240 {
            w.step(dt, 5.0, 0.0);
            let now = w.sample(0.0, 0.0).0;
            if (now > 0.0) != (last > 0.0) {
                crossed.push((i as f32 - now / (now - last)) * dt);
            }
            last = now;
        }
        let half = (crossed[crossed.len() - 1] - crossed[0]) / (crossed.len() - 1) as f32;
        let seen = std::f32::consts::PI / half;
        assert!((seen / pace - 1.0).abs() < 0.03, "{seen} for {pace} per second");
    }

    #[test]
    fn ripples_die_out_and_honey_only_sinks() {
        let highest = |w: &Waves| w.height.iter().fold(0.0f32, |m, h| m.max(h.abs()));
        let bump = |d: f32| 0.3 * (-d * d / 0.25).exp();
        let mut w = cup(Liquid::kitchen(0.001), 4.0, bump);
        w.step(1.0 / 240.0, 5.0, 0.0);
        let start = highest(&w);
        (0..240).for_each(|_| w.step(1.0 / 240.0, 5.0, 0.0));
        let later = highest(&w);
        assert!(later < 0.35 * start && later > 0.001 * start, "{start} to {later}");
        (0..5 * 240).for_each(|_| w.step(1.0 / 240.0, 5.0, 0.0));
        assert!(highest(&w) < 0.15 * later, "{}", highest(&w));
        // Thick liquid never swings below its level by much.
        let mut w = cup(Liquid::kitchen(10.0), 4.0, bump);
        for _ in 0..240 {
            let before = w.sample(0.0, 0.0).0;
            w.step(1.0 / 240.0, 5.0, 0.0);
            assert!(w.sample(0.0, 0.0).0 <= before + 1e-5);
        }
        assert!(highest(&w) < 0.05);
    }
}
