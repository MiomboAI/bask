//! What a frame shows, line by line and eight pixels at a time, for whoever needs all of it: a
//! picture that is developed, or a meter that reads it. `Frame::radiance` tells the same of one
//! pixel, to the last bit.

use crate::frame::{Frame, Light, Part};
use em_base::{Fx8, Ix8, V3x8, Xf, Xf8, LANES, V3};
use std::array::from_fn;

pub struct Lines<'f> {
    frame: &'f Frame,
    /// Light of `Part::LIT` in the lines of one row of squares. Pixels that share their paths
    /// share what these have brought, so it is added up once for all of them.
    lit: [Vec<V3x8>; Part::LIT.len()],
    row: Option<usize>,
}

impl<'f> Lines<'f> {
    pub fn new(frame: &'f Frame) -> Lines<'f> {
        Lines { frame, lit: from_fn(|_| vec![V3x8::zero(); frame.w.div_ceil(LANES)]), row: None }
    }

    /// Light of each of `Part::LIT` in line `y`, eight pixels to an entry.
    pub fn lit(&mut self, y: usize) -> &[Vec<V3x8>; Part::LIT.len()] {
        let (f, row) = (self.frame, y / self.frame.squares.side);
        if self.row.replace(row) != Some(row) {
            for (to, l) in self.lit.iter_mut().zip(&f.lit) {
                match f.squares.side {
                    1 => to.iter_mut().zip(f.line(&l.light.mean, y).chunks(LANES)).for_each(|(to, c)| *to = V3x8::load(c)),
                    _ => pairs(f, &l.light, row, to),
                }
            }
        }
        &self.lit
    }

    /// All the light of line `y`, put on top of what `Part::Air` has of it.
    pub fn complete(&mut self, y: usize, air: &mut [V3]) {
        let f = self.frame;
        let has_shine = !f.shine.light.mean.is_empty();
        let [body, gloss] = self.lit(y);
        if has_shine {
            let shine = f.line(&f.shine.light.mean, y);
            for (g, c) in air.chunks_mut(LANES).enumerate() {
                (V3x8::load(c) + body[g] + gloss[g] + V3x8::load(&shine[g * LANES..])).store(c);
            }
        } else {
            for (g, c) in air.chunks_mut(LANES).enumerate() {
                (V3x8::load(c) + body[g] + gloss[g]).store(c);
            }
        }
        if !f.overlay.is_empty() || f.rush.iter().any(|c| c.meets(y)) {
            air.iter_mut().enumerate().for_each(|(x, c)| *c = f.over(y * f.w + x).over(*c));
        }
    }

    /// World positions of what the pixels of line `y` show first, as `Frame::place` tells them.
    pub fn places(&self, y: usize) -> impl Iterator<Item = V3x8> + use<'f> {
        let f = self.frame;
        // Next to each other they mostly show the same thing.
        let (mut items, mut xf) = ([u32::MAX; LANES], Xf8::load([&Xf::ID; LANES]));
        f.line(&f.item, y).chunks(LANES).zip(f.line(&f.pos, y).chunks(LANES)).map(move |(item, pos)| {
            let own: [u32; LANES] = from_fn(|l| item[l.min(item.len() - 1)]);
            if own != items {
                (items, xf) = (own, Xf8::load(own.map(|i| f.items.get(i as usize).map_or(&Xf::ID, |(_, xf)| xf))));
            }
            xf.point(V3x8::load(pos))
        })
    }
}

/// Mean radiance of all samples in each square of a row, for either of the two pixels that it has
/// across.
fn pairs(f: &Frame, light: &Light, row: usize, to: &mut [V3x8]) {
    // Beyond the edge there are no samples.
    let count = |s: &[u32]| match s.first_chunk::<LANES>() {
        Some(s) => Ix8::load(s).to_float(),
        None => Fx8::from_array(from_fn(|l| s.get(l).map_or(0.0, |n| *n as f32))),
    };
    for (k, to) in to.chunks_mut(2).enumerate() {
        let (mut sum, mut samples) = (V3x8::zero(), Fx8::zero());
        for y in 2 * row..(2 * row + 2).min(f.h) {
            let (mean, n) = (f.line(&light.mean, y), f.line(&light.count, y));
            let [a, b] = [2 * k, 2 * k + 1].map(|g| {
                let from = (g * LANES).min(f.w);
                let n = count(&n[from..]);
                (V3x8::load(&mean[from..]) * n, n)
            });
            let ([left, right], [n, more]) = (V3x8::dealt(a.0, b.0), Fx8::dealt(a.1, b.1));
            (sum, samples) = (sum + left + right, samples + n + more);
        }
        let mean = sum * samples.max(Fx8::one()).recip();
        let halves = [[0, 0, 1, 1, 2, 2, 3, 3], [4, 4, 5, 5, 6, 6, 7, 7]];
        to.iter_mut().zip(halves).for_each(|(to, half)| *to = mean.arranged(Ix8::from_array(half)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cut, Overlay, Squares, Told};
    use em_base::hash::Rng;

    fn within(rng: &mut Rng, lo: f32, hi: f32) -> V3 {
        V3::new(rng.range(lo, hi), rng.range(lo, hi), rng.range(lo, hi))
    }

    /// A frame of nothing but chance.
    fn any(w: usize, h: usize, side: usize, rng: &mut Rng) -> Frame {
        let mut f = Frame { squares: Squares::new(w, h, side), ..Frame::new(w, h) };
        let [a, b] = &mut f.lit;
        for l in [&mut f.air.light, &mut f.shine.light, &mut a.light, &mut b.light] {
            l.count.iter_mut().for_each(|n| *n = rng.u32() % 5);
            l.mean.iter_mut().for_each(|c| *c = within(rng, -0.1, 1.0));
        }
        f.items = (0..3).map(|i| (i, Xf::rotate(V3::Y, rng.f()) * Xf::translate(within(rng, -9.0, 9.0)))).collect();
        f.item.iter_mut().for_each(|i| *i = if rng.f() < 0.2 { u32::MAX } else { rng.u32() % 3 });
        f.pos.iter_mut().for_each(|p| *p = within(rng, -99.0, 99.0));
        f
    }

    /// Whether pixels share their paths or not, something lies over them or rushes by or both, and
    /// wherever a line ends: line by line there is what every pixel has by itself.
    #[test]
    fn lines_show_what_their_pixels_do() {
        let mut rng = Rng::new(5);
        for (w, h, side) in [(48, 6, 1), (48, 6, 2), (37, 5, 1), (37, 5, 2), (3, 4, 2), (9, 35, 2)] {
            let mut f = any(w, h, side, &mut rng);
            for round in 0..4 {
                match round {
                    1 => f.overlay = (0..w * h).map(|_| Overlay { light: V3::splat(rng.f()), left: rng.f() }).collect(),
                    2 => {
                        let told = (0..6).map(|_| Told { met: rng.f(), ..Told::default() }).collect();
                        f.rush = vec![Cut { at: [1, 2], frame: any(2, 3, 1, &mut rng), told }];
                    }
                    3 => f.overlay.clear(),
                    _ => (),
                }
                let all = f.beauty();
                assert!((0..w * h).all(|i| all[i] == f.radiance(i)), "{w}x{h}, squares of {side}, {round}");
                let mut lines = Lines::new(&f);
                for y in 0..h {
                    let places: Vec<V3x8> = lines.places(y).collect();
                    for x in 0..w {
                        let (i, at) = (y * w + x, |v: &[V3x8]| v[x / LANES].lane(x % LANES));
                        assert_eq!(at(&places), f.place(i), "pixel {x},{y} of {w}x{h}");
                        assert_eq!(Part::LIT.map(|p| f.light(p, i)), lines.lit(y).each_ref().map(|l| at(l)), "pixel {x},{y} of {w}x{h}");
                    }
                }
                assert!(f.clone().into_beauty() == all);
            }
        }
    }
}
