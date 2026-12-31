//! Edges of what is burnt out.
//!
//! A pixel stands for many grains or photosites that fill up one by one. A
//! pixel of which a tenth sees a lamp a thousand times brighter than paper has
//! a tenth of them full: it is a light grey, not a white one. Averaging the
//! light first and exposing the average would make it white, and the rim of
//! every lamp and glint a staircase.

use super::lines::{self, Line};
use em_base::{Fx8, V3x8, LANES, V3};

/// Light in which all grains of a film are full, mid grey being 0.18: the print
/// is clear there.
pub const FILM: f32 = 12.0;

/// What the grains of each pixel hold that are full at `full`. How much of a
/// pixel is bright follows from where it stands between its darkest and its
/// brightest neighbour.
pub fn hold(px: &mut [V3], w: usize, h: usize, full: f32) {
    among(px, w, h, full, |mean, dark, bright| held(mean, dark, bright, full));
}

/// Let `f` make every pixel, near lines that have something brighter than `limit`, of what it is
/// and of its darkest and its brightest neighbour.
pub fn among(px: &mut [V3], w: usize, h: usize, limit: f32, f: impl Fn(V3x8, V3x8, V3x8) -> V3x8 + Sync) {
    let above = |line: &[V3]| line.chunks(LANES).any(|c| V3x8::load(c).max_comp().gt(Fx8::splat(limit)).any());
    let bright: Vec<bool> = px.chunks(w).map(above).collect();
    if !bright.contains(&true) {
        return;
    }
    lines::change(px, w, 1, || [Line::new(w), Line::new(w)], |[least, most], y, old, line| {
        let near = [y.saturating_sub(1), y, (y + 1).min(h - 1)];
        if !near.iter().any(|&y| bright[y]) {
            return;
        }
        let [a, b, c] = near.map(|y| old.line(y));
        let three = |x: usize| [a, b, c].map(|line| line.at(x as isize));
        least.fill(|x| of_three(three(x), V3x8::min));
        most.fill(|x| of_three(three(x), V3x8::max));
        for (g, p) in line.chunks_mut(LANES).enumerate() {
            let three = |all: &Line| [-1, 0, 1].map(|d| all.at((g * LANES) as isize + d));
            f(b.at((g * LANES) as isize), of_three(three(least), V3x8::min), of_three(three(most), V3x8::max)).store(p);
        }
    });
}

#[inline(always)]
fn of_three([a, b, c]: [V3x8; 3], which: impl Fn(V3x8, V3x8) -> V3x8) -> V3x8 {
    which(which(a, b), c)
}

/// The mean of a mixture of `dark` and `bright` once each grain holds no more
/// than it can, given the mean of the mixture.
#[inline(always)]
pub fn held(mean: V3x8, dark: V3x8, bright: V3x8, full: f32) -> V3x8 {
    let full = Fx8::splat(full);
    let one = |mean: Fx8, dark: Fx8, bright: Fx8| {
        let some = dark + (mean - dark) * (full - dark) / (bright - dark);
        bright.le(full).select(mean, dark.ge(full).select(full, some))
    };
    V3x8 { x: one(mean.x, dark.x, bright.x), y: one(mean.y, dark.y, bright.y), z: one(mean.z, dark.z, bright.z) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: f32 = 12.0;

    /// A lamp with an edge that crosses the pixels at a slant.
    fn slant(w: usize, h: usize, lamp: f32) -> Vec<V3> {
        let covered = |x: usize, y: usize| (x as f32 + 0.3 * y as f32 - 0.5 * w as f32).clamp(0.0, 1.0);
        (0..w * h).map(|i| V3::splat(0.2 + (lamp - 0.2) * covered(i % w, i / w))).collect()
    }

    #[test]
    fn rims_of_lamps_are_as_smooth_as_other_edges() {
        // The lines end in the middle of eight pixels.
        let (w, h) = (21, 16);
        let (mut lamp, paper) = (slant(w, h, 5000.0), slant(w, h, FULL));
        hold(&mut lamp, w, h, FULL);
        for (i, (a, b)) in lamp.iter().zip(&paper).enumerate() {
            assert!((a.x - b.x).abs() < 0.02 * FULL, "pixel {i}: {} instead of {}", a.x, b.x);
        }
    }

    /// The rim may cover so little of a line that nothing in that is burnt out by itself.
    #[test]
    fn a_rim_is_held_beside_the_lines_of_a_lamp() {
        let (w, h) = (9, 6);
        let lit = |lamp: f32| (0..w * h).map(|i| V3::splat(lamp * [0.0, 0.0, 0.001, 1.0, 1.0, 1.0][i / w])).collect::<Vec<_>>();
        let (mut lamp, paper) = (lit(5000.0), lit(FULL));
        hold(&mut lamp, w, h, FULL);
        for (i, (a, b)) in lamp.iter().zip(&paper).enumerate() {
            assert!((a.x - b.x).abs() < 1e-3 * FULL, "pixel {i}: {} instead of {}", a.x, b.x);
        }
    }

    #[test]
    fn what_is_not_burnt_out_stays_as_it_is() {
        let (w, h) = (24, 16);
        let before = slant(w, h, 0.9 * FULL);
        let mut px = before.clone();
        hold(&mut px, w, h, FULL);
        assert!(px.iter().zip(&before).all(|(a, b)| a.x == b.x));
    }
}
