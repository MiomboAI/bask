//! Air in motion, with heat that makes it rise.
//!
//! The box repeats itself on all sides, so pressure and friction can be dealt
//! with exactly, wavelength by wavelength (Stam, "A simple fluid solver based
//! on the FFT", 2001). Near its sides the air is brought back to that of the
//! room, which hides the repetition.

use crate::GRAVITY;
use em_base::fft::Fft;
use em_base::{v3, Fx8, V3};
use std::f32::consts::TAU;

#[derive(Clone)]
pub struct Air {
    /// Points along x, y and z, all powers of two; their distance; the first.
    pub n: [usize; 3],
    pub h: f32,
    pub lo: V3,
    /// Velocity in cm/s at every point, and warmth: 1 is that of the source.
    pub flow: Vec<[f32; 4]>,
    /// The same one after the other, while it is worked on.
    work: [Vec<f32>; 4],
    /// Points inside of something solid.
    solid: Vec<bool>,
    /// Upward pull of warmth 1 in cm/s^2.
    lift: f32,
    /// How fast friction evens out speeds and warmth, cm^2/s.
    viscosity: f32,
    fft: [Fft; 3],
}

/// Kinematic viscosity of calm air, cm^2/s; heat spreads much alike.
pub const VISCOSITY: f32 = 0.15;
/// Share of the box on each side where the air of the room takes over.
const RIM: f32 = 0.14;

impl Air {
    /// Still air; `degrees` is how much warmer than the room warmth 1 is.
    /// Eddies finer than the net add to its `viscosity`.
    pub fn new(lo: V3, n: [usize; 3], h: f32, degrees: f32, viscosity: f32, solid: impl Fn(V3) -> bool) -> Air {
        let all = n.iter().product();
        let place = |i: usize| lo + v3((i % n[0]) as f32, (i / n[0] % n[1]) as f32, (i / n[0] / n[1]) as f32) * h;
        Air {
            solid: (0..all).map(|i| solid(place(i))).collect(),
            flow: vec![[0.0; 4]; all],
            work: std::array::from_fn(|_| vec![0.0; all]),
            lift: GRAVITY * degrees / 293.0,
            viscosity,
            fft: n.map(Fft::new),
            n,
            h,
            lo,
        }
    }

    pub fn place(&self, i: usize) -> V3 {
        let n = self.n;
        self.lo + v3((i % n[0]) as f32, (i / n[0] % n[1]) as f32, (i / n[0] / n[1]) as f32) * self.h
    }

    /// Point next to a place.
    pub fn index(&self, p: V3) -> usize {
        let q = (p - self.lo) / self.h;
        let at = |v: f32, n: usize| (v + 0.5).clamp(0.0, n as f32 - 1.0) as usize;
        at(q.x, self.n[0]) + self.n[0] * (at(q.y, self.n[1]) + self.n[1] * at(q.z, self.n[2]))
    }

    /// The eight points around a place and how close it is to each.
    pub fn around(&self, p: V3) -> [(usize, f32); 8] {
        let q = (p - self.lo) / self.h;
        let first = v3(q.x.floor(), q.y.floor(), q.z.floor());
        let i = self.index(self.lo + first * self.h);
        let f = q - first;
        std::array::from_fn(|k| {
            let (x, y, z) = (k & 1, k >> 1 & 1, k >> 2);
            let near = |f: f32, up: usize| if up == 1 { f } else { 1.0 - f };
            (i + x + self.n[0] * (y + self.n[1] * z), near(f.x, x) * near(f.y, y) * near(f.z, z))
        })
    }

    /// Go on for `dt` in a room whose own air moves at `draft`.
    pub fn advance(&mut self, dt: f32, draft: V3) {
        self.carry(dt);
        self.push(dt, draft);
        self.even_out(dt);
        let [x, y, z, t] = &self.work;
        for (i, f) in self.flow.iter_mut().enumerate() {
            *f = [x[i], y[i], z[i], t[i].max(0.0)];
        }
    }

    /// Everything moves along with the air it is in.
    fn carry(&mut self, dt: f32) {
        let (n, k) = (self.n, dt / self.h);
        for i in 0..self.flow.len() {
            let p = v3((i % n[0]) as f32, (i / n[0] % n[1]) as f32, (i / n[0] / n[1]) as f32);
            let [x, y, z, _] = self.flow[i];
            // Half a step back tells which way it came.
            let [x, y, z, _] = self.linear(p - v3(x, y, z) * (0.5 * k));
            let v = self.cubic(p - v3(x, y, z) * k);
            self.work.iter_mut().zip(v).for_each(|(w, v)| w[i] = v);
        }
    }

    /// Warm air is pulled up, solids hold it back, and the room beyond the
    /// rim has its own way.
    fn push(&mut self, dt: f32, draft: V3) {
        let n = self.n;
        let edge = |n: usize| -> Vec<f32> {
            (0..n).map(|k| (k.min(n - 1 - k) as f32 / (RIM * n as f32)).min(1.0)).collect()
        };
        let [ex, mut ey, ez] = n.map(edge);
        ey[..n[1] / 2].fill(1.0);
        let most = 1.0 - (-dt / 0.08).exp();
        let [ux, uy, uz, t] = &mut self.work;
        for i in 0..self.solid.len() {
            let (x, y, z) = (i % n[0], i / n[0] % n[1], i / n[0] / n[1]);
            // The lowest layer is the floor.
            if self.solid[i] || y == 0 {
                (ux[i], uy[i], uz[i]) = (0.0, 0.0, 0.0);
                continue;
            }
            let back = (1.0 - ex[x].min(ey[y]).min(ez[z])) * most;
            uy[i] += dt * self.lift * t[i];
            ux[i] += (draft.x - ux[i]) * back;
            uy[i] += (draft.y - uy[i]) * back;
            uz[i] += (draft.z - uz[i]) * back;
            t[i] *= 1.0 - back;
        }
    }

    /// Air does not pile up anywhere, and friction wears down differences.
    fn even_out(&mut self, dt: f32) {
        let (n, h) = (self.n, self.h);
        let steps = [1, n[0], n[0] * n[1]];
        let [ux, uy, uz, t] = &mut self.work;
        // Two real fields travel as one complex one.
        for (fft, step) in self.fft.iter().zip(steps) {
            fft.along(ux, uy, step);
            fft.along(uz, t, step);
        }
        let wave = |n: usize| -> Vec<(f32, f32)> {
            let k = |i: usize| (if i <= n / 2 { i as f32 } else { i as f32 - n as f32 }) * TAU / (n as f32 * h);
            (0..n).map(|i| (k(i), (-self.viscosity * k(i) * k(i) * dt).exp())).collect()
        };
        let waves = n.map(wave);
        let twin = |i: usize, n: usize| (n - i) % n;
        for i in 0..ux.len() {
            let (x, y, z) = (i % n[0], i / n[0] % n[1], i / steps[2]);
            let j = twin(x, n[0]) + steps[1] * twin(y, n[1]) + steps[2] * twin(z, n[2]);
            if i > j {
                continue;
            }
            let ((kx, fx), (ky, fy), (kz, fz)) = (waves[0][x], waves[1][y], waves[2][z]);
            let (k, fade) = (v3(kx, ky, kz), fx * fy * fz);
            let part = |re: &[f32], im: &[f32]| {
                let (a, b, c, d) = (re[i], re[j], im[i], im[j]);
                ((0.5 * (a + b), 0.5 * (c - d)), (0.5 * (c + d), 0.5 * (b - a)))
            };
            let ((vx, vy), (vz, w)) = (part(ux, uy), part(uz, t));
            // Drop the part along the wave: that is what piles up.
            let d = if i > 0 { 1.0 / k.len2() } else { 0.0 };
            let push = ((vx.0 * k.x + vy.0 * k.y + vz.0 * k.z) * d, (vx.1 * k.x + vy.1 * k.y + vz.1 * k.z) * d);
            let free = |v: (f32, f32), k: f32| ((v.0 - push.0 * k) * fade, (v.1 - push.1 * k) * fade);
            let (vx, vy, vz) = (free(vx, k.x), free(vy, k.y), free(vz, k.z));
            let w = (w.0 * fade, w.1 * fade);
            (ux[i], uy[i]) = (vx.0 - vy.1, vx.1 + vy.0);
            (ux[j], uy[j]) = (vx.0 + vy.1, vy.0 - vx.1);
            (uz[i], t[i]) = (vz.0 - w.1, vz.1 + w.0);
            (uz[j], t[j]) = (vz.0 + w.1, w.0 - vz.1);
        }
        // With the parts swapped the same transform runs backwards.
        for (fft, step) in self.fft.iter().zip(steps) {
            fft.along(uy, ux, step);
            fft.along(t, uz, step);
        }
        let scale = 1.0 / ux.len() as f32;
        [ux, uy, uz, t].into_iter().for_each(|f| f.iter_mut().for_each(|v| *v *= scale));
    }

    /// Flow by straight lines between the 8 points around a place given in
    /// steps of the net.
    fn linear(&self, q: V3) -> [f32; 4] {
        let n = self.n;
        let cell = |v: f32, n: usize| {
            let v = v.clamp(0.0, n as f32 - 1.001);
            (v as usize, v.fract())
        };
        let ((x, fx), (y, fy), (z, fz)) = (cell(q.x, n[0]), cell(q.y, n[1]), cell(q.z, n[2]));
        let i = x + n[0] * (y + n[1] * z);
        let (dy, dz) = (n[0], n[0] * n[1]);
        let row = |i: usize| Fx8::load(self.flow[i..i + 2].as_flattened());
        let near = (row(i) * (1.0 - fy)).mul_add(Fx8::one(), row(i + dy) * fy);
        let far = (row(i + dz) * (1.0 - fy)).mul_add(Fx8::one(), row(i + dz + dy) * fy);
        let v = (near * (1.0 - fz) + far * fz).to_array();
        std::array::from_fn(|k| v[k] * (1.0 - fx) + v[k + 4] * fx)
    }

    /// Flow by cubics through the 64 points around.
    fn cubic(&self, q: V3) -> [f32; 4] {
        let n = self.n;
        let cell = |v: f32, n: usize| {
            let v = v.clamp(1.0, n as f32 - 2.001);
            let t = v.fract();
            let w = [
                t * (-0.5 + t * (1.0 - 0.5 * t)),
                1.0 + t * t * (1.5 * t - 2.5),
                t * (0.5 + t * (2.0 - 1.5 * t)),
                t * t * (0.5 * t - 0.5),
            ];
            (v as usize - 1, w)
        };
        let ((x, wx), (y, wy), (z, wz)) = (cell(q.x, n[0]), cell(q.y, n[1]), cell(q.z, n[2]));
        let mut half = [Fx8::zero(); 2];
        for (c, wz) in wz.iter().enumerate() {
            for (b, wy) in wy.iter().enumerate() {
                let i = x + n[0] * (y + b + n[1] * (z + c));
                let w = Fx8::splat(wy * wz);
                for (k, half) in half.iter_mut().enumerate() {
                    *half = w.mul_add(Fx8::load(self.flow[i + 2 * k..i + 2 * k + 2].as_flattened()), *half);
                }
            }
        }
        let [a, b] = half.map(|h| h.to_array());
        std::array::from_fn(|k| a[k] * wx[0] + a[k + 4] * wx[1] + b[k] * wx[2] + b[k + 4] * wx[3])
    }

    /// Velocity and warmth at a place.
    pub fn at(&self, p: V3) -> (V3, f32) {
        let [x, y, z, t] = self.linear((p - self.lo) / self.h);
        (v3(x, y, z), t)
    }

    /// Is a place inside of the box?
    pub fn holds(&self, p: V3) -> bool {
        let hi = self.lo + v3(self.n[0] as f32, self.n[1] as f32, self.n[2] as f32) * self.h;
        p.max(self.lo).min(hi) == p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Net outflow at inner points, relative to how much speeds vary there.
    fn leak(a: &Air) -> f32 {
        let (dy, dz) = (a.n[0], a.n[0] * a.n[1]);
        let (mut off, mut all) = (0.0, 0.0);
        for i in dz..a.flow.len() - dz {
            let (x, y) = (i % a.n[0], i / a.n[0] % a.n[1]);
            if x > 0 && x + 1 < a.n[0] && y > 0 && y + 1 < a.n[1] {
                let change = |step: usize, axis: usize| a.flow[i + step][axis] - a.flow[i - step][axis];
                let d = [change(1, 0), change(dy, 1), change(dz, 2)];
                off += (d[0] + d[1] + d[2]).powi(2);
                all += d.iter().map(|d| d * d).sum::<f32>();
            }
        }
        (off / all).sqrt()
    }

    #[test]
    fn warm_air_rises_as_a_column_and_draws_in_the_rest() {
        let mut a = Air::new(V3::ZERO, [16, 32, 16], 0.5, 40.0, VISCOSITY, |_| false);
        let foot = v3(4.0, 1.0, 4.0);
        for _ in 0..60 {
            for i in 0..a.flow.len() {
                if (a.place(i) - foot).len() < 1.0 {
                    a.flow[i][3] = 1.0;
                }
            }
            a.advance(1.0 / 60.0, V3::ZERO);
        }
        let up = a.at(v3(4.0, 7.0, 4.0)).0.y;
        assert!(up > 8.0 && up < 80.0, "{up} cm/s");
        assert!(a.at(v3(5.5, 1.5, 4.0)).0.x < -0.5 && a.at(v3(2.5, 1.5, 4.0)).0.x > 0.5);
        assert!(leak(&a) < 0.2, "{}", leak(&a));
        assert!(a.flow.iter().all(|f| (0.0..=1.3).contains(&f[3])));
    }
}
