//! From clean light by squares of four pixels to light by pixels.
//!
//! On a surface that goes on smoothly light is interpolated between the
//! squares. A pixel that differs from what its surroundings would make it takes
//! the light of those squares that look most like it does: at the edge of a
//! thing in the shade they hold some of the light behind it, but those next to
//! them do not.

use super::plane::Plane;
use em_base::{par, Fx8};

/// Squared difference of a guide that means nothing.
const SAME: f32 = 1e-4;
/// The same for a guide that changes evenly, by how much it varies around the
/// pixel.
const EVEN: f32 = 40.0;
/// By how much less it is where the pixel is off by as much as the guide varies.
const EDGE: f32 = 1000.0;

/// Channels of `light` with the guides `small` of its size, in the size of the
/// `guides`.
pub fn enlarge(light: &[Plane], small: &[&Plane], guides: &[&Plane]) -> Vec<Plane> {
    let (w, h) = (guides[0].w, guides[0].h);
    let half = light[0].w;
    let len = half.next_multiple_of(8);
    // Pixels at the same corner of their squares lie side by side.
    let rows = par::map(h, |y| {
        let mut out = vec![0.0; 2 * light.len() * len];
        let mut own = vec![0.0; guides.len() * len];
        for corner in 0..2 {
            for (g, own) in guides.iter().zip(own.chunks_mut(len)) {
                own.iter_mut().enumerate().for_each(|(x, v)| *v = g.at((2 * x + corner) as isize, y as isize));
            }
            for x in (0..half).step_by(8) {
                let near = around(corner, y % 2);
                // How unlike the pixel every square is.
                let mut apart = [Fx8::splat(1.0); 9];
                for (g, own) in small.iter().zip(own.chunks(len)) {
                    let own = Fx8::load(&own[x..][..8]);
                    let there = near.map(|(dx, dy, _)| g.load(x as isize + dx, (y / 2) as isize + dy) - own);
                    let tell = tell(&there, &near);
                    for (apart, d) in apart.iter_mut().zip(&there) {
                        *apart = (*d * *d).mul_add(tell, *apart);
                    }
                }
                let mut sum = [Fx8::zero(); 3];
                let mut all = Fx8::zero();
                for ((dx, dy, near), apart) in near.iter().zip(&apart) {
                    let (x, y) = (x as isize + dx, (y / 2) as isize + dy);
                    let share = (*apart * *apart).recip() * *near;
                    for (s, l) in sum.iter_mut().zip(light) {
                        *s = share.mul_add(l.load(x, y), *s);
                    }
                    all += share;
                }
                let share = all.recip();
                for (c, s) in sum.iter().enumerate().take(light.len()) {
                    (*s * share).store(&mut out[(2 * c + corner) * len + x..][..8]);
                }
            }
        }
        out
    });
    let channel = |c: usize| {
        let mut p = Plane::new(w, h);
        p.fill_rows(|y, row| row.iter_mut().enumerate().for_each(|(x, v)| *v = rows[y][(2 * c + x % 2) * len + x / 2]));
        p.pad();
        p
    };
    (0..light.len()).map(channel).collect()
}

/// What a squared difference of a guide says, from how it differs in the
/// squares around a pixel.
fn tell(there: &[Fx8; 9], near: &[(isize, isize, f32); 9]) -> Fx8 {
    let (mut mean, mut squares) = (Fx8::zero(), Fx8::zero());
    for (d, (_, _, near)) in there.iter().zip(near) {
        mean = d.mul_add(Fx8::splat(*near), mean);
        squares = (*d * *d).mul_add(Fx8::splat(*near), squares);
    }
    let off = mean * mean;
    let vary = (squares - off).max(Fx8::zero());
    // Of a guide that neither varies nor is off, nothing is divided by nothing.
    let same = vary * vary * EVEN / (off.mul_add(Fx8::splat(EDGE), vary) + 1e-12) + SAME;
    same.recip()
}

/// The squares around a pixel at a corner of its own, and what they count for
/// by where they are: weights of a spline, which leaves even slopes even.
fn around(x: usize, y: usize) -> [(isize, isize, f32); 9] {
    let near = |d: isize, corner: usize| match d * (2 * corner as isize - 1) {
        1 => 0.28125,
        0 => 0.6875,
        _ => 0.03125,
    };
    std::array::from_fn(|k| (k as isize % 3 - 1, k as isize / 3 - 1)).map(|(dx, dy)| (dx, dy, near(dx, x) * near(dy, y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 48;
    const H: usize = 32;

    /// Root mean square error of light that is known by squares.
    fn error(light: impl Fn(usize) -> f32 + Sync, guide: impl Fn(usize) -> f32 + Sync) -> f32 {
        let (light, guide) = (Plane::from_fn(W, H, light), Plane::from_fn(W, H, guide));
        let out = &enlarge(&[light.half()], &[&guide.half()], &[&guide])[0];
        let inner = (0..W * H).filter(|i| (2..W - 2).contains(&(i % W)) && (2..H - 2).contains(&(i / W)));
        (inner.clone().map(|i| (out.pixel(i) - light.pixel(i)).powi(2)).sum::<f32>() / inner.count() as f32).sqrt()
    }

    /// The outline of a thing in the shade, before a wall in the light, goes
    /// through the middle of squares. None of the light may be left on it.
    #[test]
    fn outlines_stay_sharp() {
        let thing = |i: usize| i % W < 21 && i / W < 17;
        let off = error(|i| if thing(i) { 1.0 } else { 10.0 }, |i| if thing(i) { 0.0 } else { 0.2 });
        assert!(off < 0.05, "off by {off}");
    }

    /// Light that rises evenly does so without steps, on a wall as well as on
    /// something round, where the guides change along with it.
    #[test]
    fn slopes_are_no_stairs() {
        let slope = |i: usize| 1.0 + 0.1 * (i % W) as f32;
        let round = |i: usize| ((i % W) as f32 / W as f32).asin();
        for off in [error(slope, |_| 0.5), error(slope, round)] {
            assert!(off < 0.01, "off by {off}");
        }
    }
}
