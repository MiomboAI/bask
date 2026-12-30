//! What is written over a picture: how a thing is called, and how long something is.

use crate::ink::INK;
use em_type::{ways, CAPS};

/// Half the thickness of a line for every pixel that a capital letter is high, and the least that is still black.
const PEN: f32 = 0.065;
const THIN: f32 = 0.55;
/// How far around a line whatever lies below it is brightened, in pixels, and by how much: letters can be read on anything.
const HALO: f32 = 2.0;
const PALE: f32 = 0.75;

/// Lines from point to point, in pixels from the upper left corner of the picture; a line of one point is a dot.
pub type Lines = Vec<Vec<[f32; 2]>>;

/// A line of text that begins at `at`, with capitals `high` pixels high, and how long it is.
pub fn text(at: [f32; 2], high: f32, words: &str) -> (Lines, f32) {
    let (ways, long) = ways(words);
    let size = high / CAPS as f32;
    let lines = ways.iter().map(|l| l.iter().map(|p| [at[0] + p.0 as f32 * size, at[1] - p.1 as f32 * size]).collect());
    (lines.collect(), long as f32 * size)
}

/// Lines over a part of a picture.
pub struct Mark {
    /// Where that part begins, and how wide it is.
    left: usize,
    top: usize,
    wide: usize,
    pen: f32,
    /// How far the middle of each of its pixels is from the nearest line.
    far: Vec<f32>,
}

impl Mark {
    /// Draw `lines` as thick as those of letters whose capitals are `high` pixels high, over a picture `w` by `h` pixels large.
    pub fn new(lines: &Lines, high: f32, w: usize, h: usize) -> Mark {
        let pen = (PEN * high).max(THIN);
        let reach = pen + HALO + 1.0;
        // The pixels of a span whose middles something within reach of it can come near to.
        let span = |lo: f32, hi: f32, end: usize| ((lo - reach).max(0.0) as usize).min(end)..((hi + reach).max(0.0).ceil() as usize).min(end);
        let around = |of: &mut dyn Iterator<Item = f32>, end: usize| {
            let (lo, hi) = of.fold((f32::MAX, f32::MIN), |e, v| (e.0.min(v), e.1.max(v)));
            span(lo, hi, end)
        };
        let across = around(&mut lines.iter().flatten().map(|p| p[0]), w);
        let down = around(&mut lines.iter().flatten().map(|p| p[1]), h);
        let mut far = vec![f32::MAX; across.len() * down.len()];
        for l in lines {
            for (a, b) in l.iter().zip(l.iter().skip(1).chain((l.len() == 1).then_some(&l[0]))) {
                let way = [b[0] - a[0], b[1] - a[1]];
                let long = (way[0] * way[0] + way[1] * way[1]).max(1e-9);
                let columns = span(a[0].min(b[0]), a[0].max(b[0]), w);
                for y in span(a[1].min(b[1]), a[1].max(b[1]), h) {
                    for x in columns.clone() {
                        let to = [x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]];
                        let t = ((to[0] * way[0] + to[1] * way[1]) / long).clamp(0.0, 1.0);
                        let off = (to[0] - t * way[0]).hypot(to[1] - t * way[1]);
                        let own = &mut far[(y - down.start) * across.len() + x - across.start];
                        *own = own.min(off);
                    }
                }
            }
        }
        Mark { left: across.start, top: down.start, wide: across.len(), pen, far }
    }

    /// The part of the picture it is over: from the left and the top to the right and the bottom.
    #[cfg(test)]
    pub fn around(&self) -> [usize; 4] {
        [self.left, self.top, self.left + self.wide, self.top + self.far.len() / self.wide.max(1)]
    }

    /// Lay it over a row of the picture.
    pub fn lay(&self, row: usize, out: &mut [u8]) {
        let Some(own) = row.checked_sub(self.top).and_then(|y| self.far.get(y * self.wide..(y + 1) * self.wide)) else { return };
        for (px, far) in out[self.left * 3..].chunks_exact_mut(3).zip(own) {
            let share = |wide: f32| (wide + 0.5 - far).clamp(0.0, 1.0);
            let (pale, ink) = (PALE * share(self.pen + HALO), share(self.pen));
            for (v, dark) in px.iter_mut().zip(INK) {
                let light = *v as f32 + (255.0 - *v as f32) * pale;
                *v = (light + (255.0 * dark - light) * ink + 0.5) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 90;
    const H: usize = 30;

    /// How dark every pixel of a grey picture is with a mark over it: above 0 where there is ink, below around it.
    fn written(mark: &Mark) -> Vec<i32> {
        (0..H).flat_map(|y| {
            let mut row = vec![128; W * 3];
            mark.lay(y, &mut row);
            row.chunks(3).map(|c| 128 - c[0] as i32).collect::<Vec<_>>()
        }).collect()
    }

    #[test]
    fn letters_are_dark_and_pale_around() {
        let (lines, long) = text([5.0, 20.0], 10.0, "mug");
        let all = written(&Mark::new(&lines, 10.0, W, H));
        let dark: Vec<(usize, usize)> = (0..W * H).filter(|k| all[*k] > 60).map(|k| (k % W, k / W)).collect();
        let (first, last) = (dark.iter().map(|p| p.0).min().unwrap(), dark.iter().map(|p| p.0).max().unwrap());
        assert!((4..=6).contains(&first) && last.abs_diff((5.0 + long) as usize) < 2, "{first} to {last}, {long}");
        // Small letters are 7 pixels high, and only the g goes below the line.
        assert!(dark.iter().all(|p| p.1 >= 12) && dark.iter().filter(|p| p.1 > 21).all(|p| p.0 > 5 + long as usize / 2), "{dark:?}");
        for (x, y) in dark {
            let pale = (y - 3..=y + 3).any(|v| all[v * W + x - 3..=v * W + x + 3].iter().any(|v| *v < -50));
            assert!(pale, "{x} {y}");
        }
    }

    #[test]
    fn what_reaches_over_the_edge_is_cut_there() {
        let all = written(&Mark::new(&vec![vec![[-9.0, 10.5], [200.0, 10.5]], vec![[45.0, 60.0]]], 10.0, W, H));
        assert!(all[10 * W..11 * W].iter().all(|v| *v > 60) && all[20 * W..].iter().all(|v| *v == 0));
        // Nothing at all does no harm.
        assert!(written(&Mark::new(&vec![vec![[-50.0, -50.0]]], 10.0, W, H)).iter().all(|v| *v == 0));
        assert!(written(&Mark::new(&vec![], 10.0, W, H)).iter().all(|v| *v == 0));
    }
}
