//! What lies beside a picture.
//!
//! Nobody knows what light would come in from there. The best guess is that it
//! goes on as it is at the edge: dark where that is dark, red where a red thing
//! is cut off by it.

use em_base::V3;

/// Parts of the upper and the lower edge, and of those at the sides.
const PARTS: [usize; 2] = [24, 14];
/// How wide an edge is, as a share of the height of the picture.
const EDGE: usize = 48;

pub struct Around {
    w: f32,
    h: f32,
    /// Light along the upper, lower, left and right edge.
    sides: [Vec<V3>; 4],
    /// Light all around, in the mean.
    pub mean: V3,
}

impl Around {
    pub fn new(px: &[V3], w: usize, h: usize) -> Around {
        // No wider than the picture itself, which may be a mere strip.
        let wide = (h / EDGE).clamp(1, w);
        // The mean of roots: a lamp that happens to stand there does not stand for
        // all that is out of sight.
        let light = |xs: [usize; 2], ys: [usize; 2]| {
            let roots = (ys[0]..ys[1]).flat_map(|y| &px[y * w..][xs[0]..xs[1]]).fold(V3::ZERO, |s, p| s + p.max(V3::ZERO).map(f32::sqrt));
            let mean = roots / ((xs[1] - xs[0]) * (ys[1] - ys[0])) as f32;
            mean * mean
        };
        let part = |all: usize, parts: usize, i: usize| [i * all / parts, ((i + 1) * all / parts).max(i * all / parts + 1)];
        let flat = |ys: [usize; 2]| (0..PARTS[0].min(w)).map(|i| light(part(w, PARTS[0].min(w), i), ys)).collect::<Vec<_>>();
        let tall = |xs: [usize; 2]| (0..PARTS[1].min(h)).map(|i| light(xs, part(h, PARTS[1].min(h), i))).collect::<Vec<_>>();
        let sides = [flat([0, wide]), flat([h - wide, h]), tall([0, wide]), tall([w - wide, w])];
        let (w, h) = (w as f32, h as f32);
        let long = [w, w, h, h];
        let sum = sides.iter().zip(long).fold(V3::ZERO, |s, (side, long)| s + side.iter().fold(V3::ZERO, |s, l| s + *l) * (long / side.len() as f32));
        Around { w, h, sides, mean: sum / (2.0 * (w + h)) }
    }

    /// The light at a place beside the picture, in pixels from its upper left
    /// corner: that of the nearest edge.
    pub fn at(&self, x: f32, y: f32) -> V3 {
        let along = |side: usize, t: f32| {
            let parts = &self.sides[side];
            let at = (t * parts.len() as f32 - 0.5).clamp(0.0, parts.len() as f32 - 1.0);
            let (i, f) = (at as usize, at.fract());
            parts[i] * (1.0 - f) + parts[(i + 1).min(parts.len() - 1)] * f
        };
        let level = (y < 0.0 || y > self.h).then(|| along(if y < 0.0 { 0 } else { 1 }, x / self.w));
        let upright = (x < 0.0 || x > self.w).then(|| along(if x < 0.0 { 2 } else { 3 }, y / self.h));
        match (level, upright) {
            (Some(a), Some(b)) => (a + b) * 0.5,
            (a, b) => a.or(b).unwrap_or(self.mean),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_on_as_the_picture_ends() {
        let (w, h) = (320, 180);
        let px: Vec<V3> = (0..w * h).map(|i| V3::splat(if i % w < w / 2 { 0.1 } else { 0.9 })).collect();
        let a = Around::new(&px, w, h);
        for ((x, y), want) in [((-3.0, 90.0), 0.1), ((340.0, 20.0), 0.9), ((60.0, -9.0), 0.1), ((250.0, 200.0), 0.9), ((-5.0, -5.0), 0.1), ((160.0, -1.0), 0.5)] {
            assert!((a.at(x, y).y - want).abs() < 1e-3, "{} at {x},{y}", a.at(x, y).y);
        }
        assert!((a.mean.y - 0.5).abs() < 1e-3);
    }

    #[test]
    fn a_lamp_at_the_edge_does_not_stand_for_all_around() {
        let (w, h) = (320, 180);
        let mut px = vec![V3::splat(1.0); w * h];
        px[80 * w + 1] = V3::splat(1e4);
        let a = Around::new(&px, w, h);
        assert!(a.at(-1.0, 80.0).y < 40.0 && a.mean.y < 2.0, "{} {}", a.at(-1.0, 80.0).y, a.mean.y);
    }

    #[test]
    fn a_strip_has_edges_too() {
        let (w, h) = (3, 480);
        let a = Around::new(&vec![V3::splat(0.4); w * h], w, h);
        assert!((a.at(-1.0, 200.0).y - 0.4).abs() < 1e-5 && (a.mean.y - 0.4).abs() < 1e-5, "{} {}", a.at(-1.0, 200.0).y, a.mean.y);
    }
}
