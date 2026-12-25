//! A piece of cloth before anything happens to it: its fabric, its cut, the
//! creases it brings along, and how it is held out.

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

#[derive(Clone)]
pub struct Sheet {
    pub fabric: Fabric,
    /// Points across and down, in multiples of 8, and the distance between
    /// them when it lies flat.
    pub n: [usize; 2],
    pub h: f32,
    /// Where they are, row by row, and which of them never move.
    pub start: Vec<V3>,
    pub held: Vec<bool>,
    /// Creases: the relief in cm it would have without weight or strain.
    pub relief: Vec<f32>,
}

/// Points a sheet is made of, and how far apart they may be in cm.
const POINTS: f32 = 24_000.0;
const APART: [f32; 2] = [0.3, 1.2];
/// Slope of a crease that was ironed in or slept on.
const FOLDED: f32 = 0.35;
/// Waves in a cloth that is held out, and the steepest of them.
const WAVES: usize = 7;
const STEEP: f32 = 0.25;

impl Sheet {
    /// Lying flat at y = 0, about `size` wide and deep around the origin.
    pub fn cut(fabric: Fabric, size: [f32; 2]) -> Sheet {
        let eights = |cm: f32, h: f32| ((cm / h + 1.0) / 8.0).round().max(1.0) as usize * 8;
        let h = (size[0] * size[1] / POINTS).sqrt().clamp(APART[0], APART[1]);
        let down = eights(size[1], h);
        let h = size[1] / (down - 1) as f32;
        Sheet::flat(fabric, [eights(size[0], h), down], h)
    }

    /// The same, by its points.
    pub fn flat(fabric: Fabric, n: [usize; 2], h: f32) -> Sheet {
        let count = n[0] * n[1];
        let half = v3((n[0] - 1) as f32, 0.0, (n[1] - 1) as f32) * 0.5;
        let start = (0..count).map(|k| (v3((k % n[0]) as f32, 0.0, (k / n[0]) as f32) - half) * h).collect();
        Sheet { fabric, n, h, start, held: vec![false; count], relief: vec![0.0; count] }
    }

    /// Give a flat sheet its creases: sharp ones where it was folded to be
    /// put away, in halves and those in halves again, and those of being
    /// handled, more or less `rumpled`.
    pub fn crease(&mut self, rumpled: f32, seed: f32) {
        let size = self.n.map(|n| (n - 1) as f32 * self.h);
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
        let size = self.n.map(|n| (n - 1) as f32 * self.h);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_in_waves_is_not_stretched() {
        let mut s = Sheet::cut(Fabric { weight: 0.015, stiff: 50.0 }, [42.0, 60.0]);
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
