//! Edges of what is burnt out.
//!
//! A pixel stands for many grains or photosites that fill up one by one. A
//! pixel of which a tenth sees a lamp a thousand times brighter than paper has
//! a tenth of them full: it is a light grey, not a white one. Averaging the
//! light first and exposing the average would make it white, and the rim of
//! every lamp and glint a staircase.

use em_base::{par, v3, V3};

/// Light in which all grains of a film are full, mid grey being 0.18: the print
/// is clear there.
pub const FILM: f32 = 12.0;

/// What the grains of each pixel hold that are full at `full`. How much of a
/// pixel is bright follows from where it stands between its darkest and its
/// brightest neighbour.
pub fn hold(px: &mut [V3], w: usize, h: usize, full: f32) {
    let bright: Vec<bool> = px.chunks(w).map(|row| row.iter().any(|p| p.max_comp() > full)).collect();
    if !bright.contains(&true) {
        return;
    }
    let light = px.to_vec();
    par::chunks_mut(px, w, |y, row| {
        let near = [y.saturating_sub(1), y, (y + 1).min(h - 1)];
        if !near.iter().any(|&y| bright[y]) {
            return;
        }
        let [a, b, c] = near.map(|y| &light[y * w..][..w]);
        let tall: Vec<[V3; 2]> = (0..w).map(|x| [a[x].min(b[x]).min(c[x]), a[x].max(b[x]).max(c[x])]).collect();
        for (x, p) in row.iter_mut().enumerate() {
            let [l, m, r] = [tall[x.saturating_sub(1)], tall[x], tall[(x + 1).min(w - 1)]];
            let most = l[1].max(m[1]).max(r[1]);
            if most.max_comp() > full {
                let least = l[0].min(m[0]).min(r[0]);
                let held = |mean, dark, bright| held(mean, dark, bright, full);
                *p = v3(held(p.x, least.x, most.x), held(p.y, least.y, most.y), held(p.z, least.z, most.z));
            }
        }
    });
}

/// The mean of a mixture of `dark` and `bright` once each grain holds no more
/// than it can, given the mean of the mixture.
fn held(mean: f32, dark: f32, bright: f32, full: f32) -> f32 {
    if bright <= full {
        return mean;
    }
    if dark >= full {
        return full;
    }
    dark + (mean - dark) * (full - dark) / (bright - dark)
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
        let (w, h) = (24, 16);
        let (mut lamp, paper) = (slant(w, h, 5000.0), slant(w, h, FULL));
        hold(&mut lamp, w, h, FULL);
        for (i, (a, b)) in lamp.iter().zip(&paper).enumerate() {
            assert!((a.x - b.x).abs() < 0.02 * FULL, "pixel {i}: {} instead of {}", a.x, b.x);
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
