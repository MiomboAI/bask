//! Nothing out of focus is finer than its blur disc. What the filter has left
//! of noise there is finer, and it shows: as teeth on the soft outline of a lamp
//! far behind, as specks on a sofa. So a mean over a part of the smallest disc
//! nearby takes the place of every pixel.
//!
//! This is so for the finished picture only. Light before it is multiplied by
//! the reflectance may change from one side of an edge to the other as sharply
//! as it likes, however soft the edge is.

use super::plane::{self, Plane};
use em_base::{Fx8, V3};
use std::array::from_fn;

/// How far a mean reaches, in radii of the disc. It weighs less towards its
/// end: this much of it cannot be told from the blur that is there already.
const SHARE: f32 = 0.5;
/// Pixels beyond which it need not go: there is little noise left so wide.
const MOST: isize = 6;

/// A picture but for the noise that is finer than the smallest blur disc
/// `nearby`.
pub fn soften(px: Vec<V3>, nearby: &Plane) -> Vec<V3> {
    let (w, h) = (nearby.w, nearby.h);
    let reach = nearby.map(|b| (b * SHARE).min(MOST as f32));
    let from = plane::colour(w, h, |i| px[i]);
    let mut to: [Plane; 3] = from_fn(|_| Plane::new(w, h));
    for (to, from) in to.iter_mut().zip(&from) {
        to.fill_rows(|y, row| {
            for (v, o) in row.chunks_mut(8).enumerate() {
                let (x, y) = (8 * v as isize, y as isize);
                o.copy_from_slice(&mean(from, reach.load(x, y), x, y).to_array()[..o.len()]);
            }
        });
    }
    (0..w * h).map(|i| plane::pixel(&to, i)).collect()
}

/// The smallest `blur` disc of anything that a mean might reach from a pixel. If
/// one is missed that belongs to a lamp, its light lies around it as a ring.
pub fn nearby(blur: &Plane) -> Plane {
    least(&least(blur, (1, 0)), (0, 1))
}

/// The smallest value along a line of pixels, as long as a mean may be wide.
fn least(p: &Plane, (dx, dy): (isize, isize)) -> Plane {
    let mut out = Plane::new(p.w, p.h);
    out.fill_rows(|y, row| {
        for (v, o) in row.chunks_mut(8).enumerate() {
            let (x, y) = (8 * v as isize, y as isize);
            let least = (1 - MOST..MOST).fold(p.load(x, y), |least, d| least.min(p.load(x + d * dx, y + d * dy)));
            o.copy_from_slice(&least.to_array()[..o.len()]);
        }
    });
    out.pad();
    out
}

/// Mean around eight pixels, as far as each `reach`es.
#[inline(always)]
fn mean(p: &Plane, reach: Fx8, x: isize, y: isize) -> Fx8 {
    let own = p.load(x, y);
    // Nothing is nearer than the next pixel.
    let most = reach.to_array().into_iter().fold(0.0, f32::max).ceil() as isize - 1;
    if most < 1 {
        return own;
    }
    let per = reach.sq().max(Fx8::splat(1.0)).recip();
    let (mut sum, mut all) = (own, Fx8::one());
    for dy in -most..=most {
        for dx in -most..=most {
            if (dx, dy) == (0, 0) {
                continue;
            }
            let share = (Fx8::one() - per * (dx * dx + dy * dy) as f32).max(Fx8::zero()).sq();
            sum = share.mul_add(p.load(x + dx, y + dy), sum);
            all += share;
        }
    }
    sum * all.recip()
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    /// Behind a post in focus, one pixel wide, lies a noisy ramp out of focus.
    /// The noise goes, the ramp stays, and so does all of the post.
    #[test]
    fn noise_goes_where_nothing_is_sharp() {
        let (w, h, post) = (96, 48, 40);
        let ramp = |i: usize| 1.0 + 0.02 * (i % w) as f32;
        let mut rng = Rng::new(5);
        let noisy: Vec<V3> = (0..w * h).map(|i| V3::splat(if i % w == post { 9.0 } else { ramp(i) + 0.2 * (rng.f() - 0.5) })).collect();
        let blur = Plane::from_fn(w, h, |i| if i % w == post { 0.0 } else { 30.0 });
        let out = soften(noisy.clone(), &nearby(&blur));
        assert!((0..h).all(|y| (post - 3..=post + 3).all(|x| out[y * w + x] == noisy[y * w + x])), "the post is touched");
        let far: Vec<usize> = (0..w * h).filter(|i| (60..w - 8).contains(&(i % w))).collect();
        let off = |px: &[V3]| (far.iter().map(|i| (px[*i].x - ramp(*i)).powi(2)).sum::<f32>() / far.len() as f32).sqrt();
        assert!(off(&out) < 0.25 * off(&noisy), "{} of {}", off(&out), off(&noisy));
    }

    /// Around a lamp in focus the night far behind it stays dark on all sides.
    #[test]
    fn sharp_lamps_have_no_ring() {
        let (w, h, lamp) = (64, 48, 24 * 64 + 31);
        let blur = Plane::from_fn(w, h, |i| if i == lamp { 0.0 } else { 30.0 });
        let light: Vec<V3> = (0..w * h).map(|i| V3::splat(if i == lamp { 1e4 } else { 1e-3 })).collect();
        let out = soften(light.clone(), &nearby(&blur));
        assert!(out.iter().zip(&light).all(|(o, l)| (o.x / l.x - 1.0).abs() < 1e-3));
    }
}
