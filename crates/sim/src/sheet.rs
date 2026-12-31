//! A piece of cloth before anything happens to it: its fabric, its cut, the
//! creases it brings along, and how it is held out.

use crate::GRAVITY;
use em_base::{v3, V3x8, V3};
use em_field::noise;
use std::f32::consts::TAU;

/// What a fabric is like to the hand.
#[derive(Copy, Clone, Debug)]
pub struct Fabric {
    /// g/cm^2.
    pub weight: f32,
    /// The moment that keeps a strip 1 cm wide at a curvature of 1/cm, in
    /// g cm^2/s^2: about 50 for cotton.
    pub stiff: f32,
}

impl Fabric {
    /// The length in cm over which it bends under its own weight.
    pub fn bends(&self) -> f32 {
        (self.stiff / (self.weight * GRAVITY)).cbrt()
    }
}

#[derive(Clone)]
pub struct Sheet {
    pub fabric: Fabric,
    /// Points across and down, in multiples of 8, and the distance between
    /// them when it lies flat.
    pub n: [usize; 2],
    pub h: f32,
    /// Where they are, row by row.
    pub start: Vec<V3>,
    /// How many times as heavy they are as the bare fabric; what is held
    /// weighs infinitely much.
    pub heavy: Vec<f32>,
    /// Creases: the relief in cm it would have without weight or strain.
    pub relief: Vec<f32>,
}

/// How far apart its points may be in cm.
const APART: [f32; 2] = [0.3, 1.6];
/// Slope of a crease that was ironed in or slept on.
const FOLDED: f32 = 0.35;
/// Width of the folds a curtain is gathered in, in lengths it bends over, and
/// how much one differs from the next.
const FOLDS: f32 = 6.0;
const UNEVEN: f32 = 0.9;
/// A flag is sewn onto a band where it is held: so much heavier it is there,
/// and that fades over so many threads. Its upper corner carries all of it
/// when the wind drops, and a single thread could not.
const BAND: (f32, f32) = (20.0, 5.0);
/// How far around, in threads, fingers hold it.
const PINCH: f32 = 1.6;
/// Waves in a cloth that is held out, and the steepest of them.
const WAVES: usize = 7;
const STEEP: f32 = 0.25;

impl Sheet {
    /// Lying flat at y = 0, about `size` wide and deep around the origin and
    /// made of about so many `points`.
    pub fn cut(fabric: Fabric, size: [f32; 2], points: f32) -> Sheet {
        let eights = |cm: f32, h: f32| ((cm / h + 1.0) / 8.0).round().max(1.0) as usize * 8;
        let h = (size[0] * size[1] / points).sqrt().clamp(APART[0], APART[1]);
        let down = eights(size[1], h);
        let h = size[1] / (down - 1) as f32;
        Sheet::flat(fabric, [eights(size[0], h), down], h)
    }

    /// The same, by its points.
    pub fn flat(fabric: Fabric, n: [usize; 2], h: f32) -> Sheet {
        let count = n[0] * n[1];
        let half = v3((n[0] - 1) as f32, 0.0, (n[1] - 1) as f32) * 0.5;
        let start = (0..count).map(|k| (v3((k % n[0]) as f32, 0.0, (k / n[0]) as f32) - half) * h).collect();
        Sheet { fabric, n, h, start, heavy: vec![1.0; count], relief: vec![0.0; count] }
    }

    /// Width and depth in cm when it lies flat.
    pub fn size(&self) -> [f32; 2] {
        self.n.map(|n| (n - 1) as f32 * self.h)
    }

    /// All that decides what becomes of it.
    pub fn numbers(&self) -> impl Iterator<Item = f32> + '_ {
        let places = self.start.iter().flat_map(|p| [p.x, p.y, p.z]);
        [self.fabric.weight, self.fabric.stiff, self.h].into_iter().chain(places).chain(self.relief.iter().copied())
    }

    /// Give a flat sheet its creases: sharp ones where it was folded to be
    /// put away, in halves and those in halves again, and those of being
    /// handled, more or less `rumpled`.
    pub fn crease(&mut self, rumpled: f32, seed: f32) {
        let size = self.size();
        let folds = |along: f32, long: f32| -> f32 {
            let reach = (0.12 * long).min(6.0);
            // Every other one points up.
            let fold = |at: f32, way: f32| way * FOLDED * (reach - (along - at * long).abs()).max(0.0);
            fold(-0.25, 1.0) + fold(0.0, -1.0) + fold(0.25, 1.0)
        };
        for (r, group) in self.relief.chunks_mut(8).zip(self.start.chunks(8)) {
            let p = V3x8::from_lanes(|l| group[l] + v3(0.0, seed, 0.0));
            // Ridges with softer ground between them, large ones and small.
            let ridge = |size: f32| {
                let bend = noise::gradient::<true>(p * (0.4 / size) + V3x8::splat(v3(9.0, 0.0, 4.0))).1;
                (noise::gradient::<false>((p + bend * (0.35 * size)) / size).0.abs() * -1.8 + 1.0) * size
            };
            let rumple = (ridge(11.0) + ridge(5.5) * 0.8) * (0.09 * rumpled);
            for (l, (r, q)) in r.iter_mut().zip(group).enumerate() {
                *r = rumple.lane(l) + (3.0 * rumpled).min(1.0) * (folds(q.x, size[0]) + folds(q.z, size[1]));
            }
        }
    }

    /// Let a flat sheet hang in slight waves between the hands, more or less
    /// `loose`: `draw` gives numbers from 0 to 1.
    pub fn wave(&mut self, loose: f32, mut draw: impl FnMut() -> f32) {
        let size = self.size();
        let long = 0.5 * size[0].min(size[1]).min(60.0);
        let waves: [(V3, f32, f32); WAVES] = std::array::from_fn(|_| {
            let (way, length) = (draw() * TAU, long * (0.15 + 0.85 * draw()));
            let steep = loose.min(1.0) * STEEP * (0.4 + 0.6 * draw());
            (v3(way.cos(), 0.0, way.sin()) * (TAU / length), steep, draw() * TAU)
        });
        // It covers less ground by what goes into the waves: a sheet that
        // starts out stretched would snap together into a tangle.
        let covers = |axis: usize| {
            let slope = waves.iter().map(|(k, steep, _)| (steep * k[axis]).powi(2) / k.len2());
            (1.0 - 0.5 * slope.sum::<f32>()).sqrt()
        };
        let (x, z) = (covers(0), covers(2));
        for p in &mut self.start {
            let up = waves.iter().map(|(k, steep, phase)| steep / k.len() * (p.dot(*k) + phase).sin());
            *p = v3(p.x * x, up.sum(), p.z * z);
        }
    }

    /// Hold a flat sheet upright by its first row, gathered to `width` in
    /// folds, its lower edge at y = 0; `draw` gives numbers from 0 to 1.
    pub fn gather(&mut self, width: f32, mut draw: impl FnMut() -> f32) {
        let [across, down] = self.n;
        let long = (across - 1) as f32 * self.h;
        let full = (long / width).max(1.0);
        // Along a line that swings to and fro like a river does, a fold takes
        // up the cloth it is made of and nothing is stretched. How far it
        // swings follows from the fullness.
        let pitch = (FOLDS * self.fabric.bends()).max(10.0 * self.h / full).min(width / 2.5);
        let folds = (width / pitch).round().max(1.0);
        let covers = |swing: f32| (0..64).map(|k| (swing * (k as f32 / 64.0 * TAU).sin()).cos()).sum::<f32>() / 64.0;
        let (mut lo, mut hi) = (0.0, 2.3);
        for _ in 0..24 {
            let mid = 0.5 * (lo + hi);
            if covers(mid) > 1.0 / full { lo = mid } else { hi = mid }
        }
        // Folds wander from each other and back on their way down.
        let drift: [[f32; 3]; 3] = std::array::from_fn(|k| [(k as f32 + 0.6 + 0.8 * draw()) * TAU, draw() * TAU, 5.0 * (draw() - 0.5)]);
        let mut line = vec![V3::ZERO; across];
        for (j, row) in self.start.chunks_mut(across).enumerate() {
            let low = j as f32 / (down - 1) as f32;
            for i in 1..across {
                let u = (i as f32 - 0.5) / (across - 1) as f32;
                let astray = drift.iter().map(|[f, phase, turns]| (f * u + phase + turns * low).sin()).sum::<f32>();
                let way = lo * (1.0 + 0.12 * astray) * (folds * TAU * u + (0.5 + low) * UNEVEN * astray).sin();
                line[i] = line[i - 1] + v3(way.cos(), 0.0, way.sin()) * self.h;
            }
            let end = line[across - 1];
            for (i, (p, q)) in row.iter_mut().zip(&line).enumerate() {
                let u = i as f32 / (across - 1) as f32;
                *p = v3((q.x / end.x - 0.5) * width, (down - 1 - j) as f32 * self.h, q.z - end.z * u);
            }
        }
        self.heavy[..across].fill(f32::INFINITY);
    }

    /// Lay a sheet down in folds that run from front to back, `width` wide all
    /// in all or as wide as it is; `draw` gives numbers from 0 to 1.
    pub fn pleat(&mut self, width: f32, draw: impl FnMut() -> f32) {
        self.gather(width.min(self.size()[0]), draw);
        let half = 0.5 * self.size()[1];
        self.start.iter_mut().for_each(|p| *p = v3(p.x, p.z, half - p.y));
        self.heavy.fill(1.0);
    }

    /// Take a sheet that lies around the origin by its point at `at.x`, `at.z`
    /// and hold that over the origin at the height `at.y`, or as high as it
    /// takes to clear the ground. Near its edge it hangs from there, held in its
    /// middle it is about to fall down on all sides.
    pub fn hold(&mut self, at: V3) {
        let at_point = |p: &V3| (p.x - at.x).hypot(p.z - at.z);
        let near = (0..self.start.len()).min_by(|&a, &b| at_point(&self.start[a]).total_cmp(&at_point(&self.start[b])));
        let point = self.start[near.unwrap_or(0)];
        let off = v3(-point.x, 0.0, -point.z);
        let hangs = off.len() > 0.2 * self.size()[0].min(self.size()[1]);
        let down = off.norm();
        for p in &mut self.start {
            let d = *p - point;
            *p = v3(0.0, at.y, 0.0) + if hangs { v3(d.dot(v3(down.z, 0.0, -down.x)), -d.dot(down), d.y) } else { d };
        }
        let low = self.start.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        self.start.iter_mut().for_each(|p| p.y += (self.h - low).max(0.0));
        // Fingers hold more than a thread, which could not carry all the rest.
        let (across, near) = (self.n[0], near.unwrap_or(0));
        for (k, heavy) in self.heavy.iter_mut().enumerate() {
            let far = ((k % across).abs_diff(near % across) as f32).hypot((k / across).abs_diff(near / across) as f32);
            *heavy = if far < PINCH { f32::INFINITY } else { 1.0 + BAND.0 * (-far / BAND.1).exp() };
        }
    }

    /// Hold a flat sheet upright by its left edge, where x = 0; its lower
    /// edge is at y = 0.
    pub fn hoist(&mut self) {
        let [across, down] = self.n;
        for (k, p) in self.start.iter_mut().enumerate() {
            let (i, j) = (k % across, k / across);
            *p = v3(i as f32, (down - 1 - j) as f32, 0.0) * self.h;
            self.heavy[k] = if i == 0 { f32::INFINITY } else { 1.0 + BAND.0 * (-(i as f32) / BAND.1).exp() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gathered_curtain_has_the_asked_width_and_is_not_stretched() {
        for full in [1.0, 1.4, 2.0, 2.6] {
            let mut s = Sheet::cut(Fabric { weight: 0.019, stiff: 118.0 }, [100.0 * full, 60.0], 24e3);
            let mut k = 0;
            s.gather(100.0, || {
                k += 1;
                (k as f32 * 0.618).fract()
            });
            let top = &s.start[..s.n[0]];
            let (a, b) = (top[0], top[s.n[0] - 1]);
            assert!((b.x - a.x - 100.0).abs() < 0.1 && (b.z - a.z).abs() < 0.1, "{a:?} {b:?}");
            let steps: Vec<f32> = top.windows(2).map(|w| (w[1] - w[0]).len() / s.h).collect();
            let (least, most) = steps.iter().fold((9.0f32, 0.0f32), |(a, b), r| (a.min(*r), b.max(*r)));
            assert!(least > 0.8 && most < 1.2, "{full}: {least} to {most}");
            // Deep, but not so deep that folds run into each other.
            let deep = top.iter().map(|p| p.z.abs()).fold(0.0, f32::max);
            assert!(if full == 1.0 { deep < 1.0 } else { (1.5..15.0).contains(&deep) }, "{full}: {deep}");
        }
    }

    #[test]
    fn a_held_sheet_hangs_down_from_that_point() {
        let mut s = Sheet::cut(Fabric { weight: 0.015, stiff: 50.0 }, [24.0, 40.0], 1000.0);
        s.hold(v3(11.0, 50.0, -19.0));
        let held: Vec<V3> = s.start.iter().zip(&s.heavy).filter(|(_, w)| w.is_infinite()).map(|(p, _)| *p).collect();
        assert!((4..=9).contains(&held.len()) && held.iter().all(|p| (*p - v3(0.0, 50.0, 0.0)).len() < 3.0), "{held:?}");
        let low = s.start.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        assert!((low - (50.0 - 24f32.hypot(40.0))).abs() < 4.0, "{low}");
        // Too low for its length it is held higher.
        s.hold(v3(0.0, 0.0, 0.0));
        assert!(s.start.iter().all(|p| p.y >= 0.0));
    }

    #[test]
    fn nobody_can_lay_a_sheet_down_wider_than_it_is() {
        let mut s = Sheet::cut(Fabric { weight: 0.015, stiff: 50.0 }, [40.0, 60.0], 1000.0);
        s.pleat(400.0, || 0.5);
        let gap = |k: usize| (s.start[k + 1] - s.start[k]).len();
        assert!((0..s.n[0] - 1).all(|k| gap(k) < 1.05 * s.h), "{} cm between threads {} cm apart", gap(0), s.h);
    }

    #[test]
    fn a_sheet_in_waves_is_not_stretched() {
        let mut s = Sheet::cut(Fabric { weight: 0.015, stiff: 50.0 }, [42.0, 60.0], 24e3);
        assert!(s.n[0] % 8 == 0 && s.n[1] % 8 == 0);
        let mut k = 0;
        s.wave(1.0, || {
            k += 1;
            (k as f32 * 0.618).fract()
        });
        let rows = s.start.chunks(s.n[0]).flat_map(|r| r.windows(2).map(|w| (w[1] - w[0]).len() / s.h));
        let rows: Vec<f32> = rows.collect();
        let mean = rows.iter().sum::<f32>() / rows.len() as f32;
        assert!((mean - 1.0).abs() < 0.01, "{mean}");
        let (least, most) = rows.iter().fold((9.0f32, 0.0f32), |(a, b), r| (a.min(*r), b.max(*r)));
        assert!(least > 0.8 && most < 1.5, "{least} to {most}");
    }
}
