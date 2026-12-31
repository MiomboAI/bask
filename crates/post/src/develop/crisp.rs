//! What a camera does to its own picture to make it crisp.
//!
//! Light of three colours falls on photosites that see one each, behind a glass that blurs a
//! little, and what comes of that is softer than the lens was. So cameras for snapshots add to a pixel
//! some of what sets it apart from those around it, once the picture has its tones: edges get
//! steeper, and thin lines stand out more. Those of the cinema leave it be, and so does a look that
//! does not ask for it, as it makes noise and edges in motion flicker. It is as fine as pixels are. Wider bells leave a dark line around
//! whatever is bright, and in 39 photographs of lamps it is hardly there: in the middle one of them
//! the ground is no darker beside a disc than further out.
//!
//! Cameras tell noise from edges by how much stands out, and let no edge go far beyond what lies
//! on both sides of it.

use super::lines;
use em_base::{Fx8, V3x8, LANES, V3};

/// How much of that is added at the setting that cameras are sold with.
const USUAL: f32 = 0.6;
/// What stands out by less than this, of a code value of 1, stays as it is.
const NOISE: f32 = 0.004;
/// And no pixel gets brighter or darker by more than this.
const MOST: f32 = 0.05;
/// How bright each colour is to the eye, in code values.
const BRIGHT: V3 = V3::new(0.2126, 0.7152, 0.0722);

/// A picture in code values, `w` pixels wide, sharpened so many times as strongly as usual.
pub fn sharpen(px: &mut [V3], w: usize, amount: f32) {
    if amount <= 0.0 {
        return;
    }
    let (last, strong, bright) = (px.len() / w - 1, amount * USUAL, V3x8::splat(BRIGHT));
    // Bells of 1, 2 and 1 across and down.
    lines::change(px, w, 1, || (), |_, y, old, line| {
        let rows = [(y.saturating_sub(1), 1.0), (y, 2.0), ((y + 1).min(last), 1.0)].map(|(y, much)| (old.line(y), much));
        for (g, px) in line.chunks_mut(LANES).enumerate() {
            let at = |x: isize| (g * LANES) as isize + x;
            let c = rows[1].0.at(at(0));
            let around = rows.iter().fold(V3x8::zero(), |sum, (row, much)| sum + (row.at(at(-1)) + row.at(at(1)) + row.at(at(0)) * 2.0) * (much / 16.0));
            let apart = ((c - around) * bright).total();
            let size = (apart.abs() - NOISE).max(Fx8::zero()) * strong;
            // Colours stay what they are beside each other.
            let more = size.min(Fx8::splat(MOST)).copysign(apart);
            (c + V3x8::gray(more)).max(V3x8::zero()).min(V3x8::splat(V3::ONE)).store(px);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grey picture of `h` lines.
    fn picture(w: usize, h: usize, of: impl Fn(usize, usize) -> f32) -> Vec<V3> {
        (0..w * h).map(|i| V3::splat(of(i % w, i / w))).collect()
    }

    /// The soft edge of a disc gets steeper, across and down alike, without a line beside it that
    /// one could see. What is even, and what stands out as little as noise does, stays as it was.
    #[test]
    fn edges_get_steeper_and_noise_stays() {
        let (w, h) = (53, 31);
        let edge = |d: f32| 0.1 + 0.6 / (1.0 + (-d * 1.6).exp());
        let across = |amount: f32| {
            let mut px = picture(w, h, |x, _| edge(x as f32 - 26.0));
            sharpen(&mut px, w, amount);
            px[w * 15..w * 16].iter().map(|p| p.y).collect::<Vec<_>>()
        };
        let (was, now) = (across(0.0), across(1.0));
        let steep = |v: &[f32]| v[27] - v[25];
        assert!((1.05..1.25).contains(&(steep(&now) / steep(&was))), "{} {}", steep(&was), steep(&now));
        assert!(now.iter().all(|v| (0.1 - 0.02..0.7 + 0.02).contains(v)) && (now[4], now[48]) == (was[4], was[48]), "{now:?}");
        let mut down = picture(h, w, |_, y| edge(y as f32 - 26.0));
        sharpen(&mut down, h, 1.0);
        assert!((0..w).all(|y| (down[y * h + 15].y - now[y]).abs() < 1e-5));
        let grain = |x: usize, y: usize| 0.4 + 0.002 * ((x * 7 + y * 13) % 3) as f32;
        let (mut px, noise) = (picture(w, h, grain), picture(w, h, grain));
        sharpen(&mut px, w, 1.0);
        assert!(px == noise);
    }

    /// Red beside green gets no other hue, only brighter or darker, and nothing goes beyond white
    /// or below black.
    #[test]
    fn colours_stay_and_white_is_the_most() {
        let (red, green) = (V3::new(0.5, 0.2, 0.2), V3::new(0.2, 0.5, 0.2));
        let mut px: Vec<V3> = (0..16 * 9).map(|i| if i % 16 < 8 { red } else { green }).collect();
        sharpen(&mut px, 16, 2.0);
        let (a, b) = (px[4 * 16 + 7] - red, px[4 * 16 + 8] - green);
        assert!(a.x < -1e-3 && b.y > 1e-3 && (a.x - a.y).abs() < 1e-6 && (b.y - b.z).abs() < 1e-6, "{a:?} {b:?}");
        let mut px = picture(16, 9, |x, _| if x < 8 { 0.0 } else { 1.0 });
        sharpen(&mut px, 16, 4.0);
        assert!(px.iter().all(|p| p.y == 0.0 || p.y == 1.0));
    }
}
