//! Non-local means: every pixel becomes a mean of the pixels around it that
//! look the same, judged by a noisy signal (patch by patch, allowing for its
//! known variance) and by guides (pixel by pixel).
//!
//! Work is ordered by shift, not by pixel: for one offset the difference of a
//! whole tile to its shifted self is computed, summed over patches and turned
//! into weights, so a pixel never compares the same patch twice.

use super::plane::Plane;
use em_base::{par, Fx8};

/// A noisy signal to compare patch by patch.
pub struct Look<'a> {
    pub c: &'a [Plane],
    /// Variance summed over the channels.
    pub var: &'a Plane,
    /// How many standard deviations of difference still count as equal.
    pub k: f32,
}

/// A group of guide channels to compare pixel by pixel.
pub struct Check<'a> {
    pub c: &'a [Plane],
    pub var: &'a Plane,
    /// One over the squared difference that is tolerated.
    pub tight: &'a Plane,
}

#[derive(Copy, Clone)]
pub struct Window {
    pub radius: isize,
    pub patch: isize,
}

const TW: usize = 64;
const TH: usize = 32;

/// Filter `signal`, whose variance is `var`; returns the result and the
/// variance that is left in it.
pub fn filter(signal: &[Plane], var: &Plane, look: &Look, checks: &[Check], win: Window) -> (Vec<Plane>, Plane) {
    let (w, h) = (var.w, var.h);
    let tx = w.div_ceil(TW);
    let tiles = par::map(tx * h.div_ceil(TH), |t| {
        let (x0, y0) = (t % tx * TW, t / tx * TH);
        Tile { x: x0 as isize, y: y0 as isize, vecs: TW.min(w - x0).div_ceil(8), h: TH.min(h - y0) }.run(signal, var, look, checks, win)
    });
    let paste = |k: usize| {
        let mut p = Plane::new(w, h);
        p.fill_rows(|y, row| {
            for (i, part) in row.chunks_mut(TW).enumerate() {
                part.copy_from_slice(&tiles[y / TH * tx + i][k][y % TH * TW..][..part.len()]);
            }
        });
        p.pad();
        p
    };
    ((0..signal.len()).map(paste).collect(), paste(signal.len()))
}

struct Tile {
    x: isize,
    y: isize,
    vecs: usize,
    h: usize,
}

impl Tile {
    fn run(&self, signal: &[Plane], var: &Plane, look: &Look, checks: &[Check], win: Window) -> Vec<Vec<f32>> {
        let f = win.patch;
        // Differences cover the tile grown by the patch radius, in whole vectors.
        let (dw, dh) = (self.vecs * 8 + 16, self.h + 2 * f as usize);
        let mut diff = vec![0.0f32; dw * dh];
        // Weighted sums of the signal, of its variance, and of the weights.
        let n = signal.len();
        let mut acc = vec![vec![0.0f32; TW * TH]; n + 2];
        let norm = 1.0 / ((2 * f + 1) * (2 * f + 1)) as f32;
        for dy in -win.radius..=win.radius {
            for dx in -win.radius..=win.radius {
                let k2 = Fx8::splat(look.k * look.k);
                for (j, row) in diff.chunks_exact_mut(dw).enumerate() {
                    let y = self.y + j as isize - f;
                    for (v, d) in row.chunks_exact_mut(8).enumerate() {
                        let x = self.x + 8 * (v as isize - 1);
                        let (vp, vq) = (look.var.load(x, y), look.var.load(x + dx, y + dy));
                        let gap = apart(look.c, x, y, dx, dy) - (vp + vp.min(vq));
                        (gap / k2.mul_add(vp + vq, Fx8::splat(1e-12))).store(d);
                    }
                }
                for j in 0..self.h {
                    let y = self.y + j as isize;
                    for v in 0..self.vecs {
                        let x = self.x + 8 * v as isize;
                        let mut sum = Fx8::zero();
                        for row in 0..=2 * f as usize {
                            for col in 0..=2 * f as usize {
                                sum += Fx8::load(&diff[(j + row) * dw + 8 + 8 * v + col - f as usize..]);
                            }
                        }
                        let mut far = (sum * norm).max(Fx8::zero());
                        for g in checks {
                            let (vp, vq) = (g.var.load(x, y), g.var.load(x + dx, y + dy));
                            let gap = apart(g.c, x, y, dx, dy) - (vp + vp.min(vq));
                            far = far.max(gap * g.tight.load(x, y));
                        }
                        let k = (-far).exp();
                        let at = j * TW + 8 * v;
                        for (c, a) in signal.iter().zip(&mut acc) {
                            c.load(x + dx, y + dy).mul_add(k, Fx8::load(&a[at..])).store(&mut a[at..]);
                        }
                        let a = &mut acc[n];
                        (k * k).mul_add(var.load(x + dx, y + dy), Fx8::load(&a[at..])).store(&mut a[at..]);
                        let a = &mut acc[n + 1];
                        (Fx8::load(&a[at..]) + k).store(&mut a[at..]);
                    }
                }
            }
        }
        let sum = acc.pop().unwrap();
        for (i, a) in acc.iter_mut().enumerate() {
            for (v, s) in a.iter_mut().zip(&sum) {
                *v /= if i == n { s * s } else { *s };
            }
        }
        acc
    }
}

/// Squared distance between the pixels at `(x, y)` and those `(dx, dy)` away.
#[inline(always)]
fn apart(c: &[Plane], x: isize, y: isize, dx: isize, dy: isize) -> Fx8 {
    c.iter().fold(Fx8::zero(), |s, p| {
        let d = p.load(x, y) - p.load(x + dx, y + dy);
        d.mul_add(d, s)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash;

    /// A step edge under noise of known variance: the filter must take most
    /// of the noise away on both sides and leave the step where it is.
    #[test]
    fn removes_noise_and_keeps_edges() {
        let (w, h, sigma) = (70, 45, 0.1f32);
        let truth = |i: usize| if i % w < 31 { 1.0 } else { 3.0 };
        let noise = |i: usize| hash::Rng::new(i as u32).gauss() * sigma;
        let c = [Plane::from_fn(w, h, |i| truth(i) + noise(i))];
        let var = Plane::from_fn(w, h, |_| sigma * sigma);
        let (out, left) = filter(&c, &var, &Look { c: &c, var: &var, k: 0.6 }, &[], Window { radius: 4, patch: 1 });
        let (mut before, mut after, mut told) = (0.0, 0.0, 0.0);
        for i in 0..w * h {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            before += (c[0].at(x, y) - truth(i)).powi(2);
            after += (out[0].at(x, y) - truth(i)).powi(2);
            told += left.at(x, y);
        }
        assert!(after < before * 0.1, "{before} -> {after}");
        assert!(told < before * 0.1 && told > 0.0, "variance said to be left: {told} of {before}");
    }
}
