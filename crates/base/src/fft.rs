//! Fast Fourier transform for power-of-two lengths, on separate real and
//! imaginary arrays so the compiler can vectorise the butterflies.

use crate::Fx8;
use std::ops::{Add, Mul, Sub};

/// One number, or eight that go through the same transform side by side.
pub trait Lanes: Copy + Add<Output = Self> + Sub<Output = Self> + Mul<f32, Output = Self> {}
impl<T: Copy + Add<Output = T> + Sub<Output = T> + Mul<f32, Output = T>> Lanes for T {}

#[derive(Clone)]
pub struct Fft {
    n: usize,
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Fft {
    pub fn new(n: usize) -> Fft {
        assert!(n.is_power_of_two());
        // Twiddles of every stage in a row, so inner loops read them in order.
        let (mut cos, mut sin) = (Vec::with_capacity(n), Vec::with_capacity(n));
        let mut half = 1;
        while half < n {
            for k in 0..half {
                let a = -std::f64::consts::PI * k as f64 / half as f64;
                cos.push(a.cos() as f32);
                sin.push(a.sin() as f32);
            }
            half *= 2;
        }
        Fft { n, cos, sin }
    }

    /// In-place transform, `X[k] = sum x[j] exp(-2 pi i jk / n)`.
    pub fn forward<T: Lanes>(&self, re: &mut [T], im: &mut [T]) {
        let n = self.n;
        assert!(re.len() == n && im.len() == n);
        let shift = usize::BITS - n.trailing_zeros();
        if n > 1 {
            for i in 0..n {
                let j = i.reverse_bits() >> shift;
                if i < j {
                    re.swap(i, j);
                    im.swap(i, j);
                }
            }
        }
        let mut half = 1;
        while half < n {
            let (c, s) = (&self.cos[half - 1..][..half], &self.sin[half - 1..][..half]);
            for (re, im) in re.chunks_exact_mut(2 * half).zip(im.chunks_exact_mut(2 * half)) {
                let (ra, rb) = re.split_at_mut(half);
                let (ia, ib) = im.split_at_mut(half);
                for k in 0..half {
                    let x = rb[k] * c[k] - ib[k] * s[k];
                    let y = rb[k] * s[k] + ib[k] * c[k];
                    rb[k] = ra[k] - x;
                    ib[k] = ia[k] - y;
                    ra[k] = ra[k] + x;
                    ia[k] = ia[k] + y;
                }
            }
            half *= 2;
        }
    }

    /// Transform along one axis of a box: numbers that belong together lie
    /// `step` apart, and there are at least eight along every axis.
    pub fn along(&self, re: &mut [f32], im: &mut [f32], step: usize) {
        let n = self.n;
        // Eight that lie next to each other, or in eight rows.
        let (block, apart) = if step == 1 { (8 * n, n) } else { (step * n, 1) };
        assert!((step == 1 || step % 8 == 0) && re.len() % block == 0 && im.len() == re.len());
        let (mut a, mut b) = (vec![Fx8::zero(); n], vec![Fx8::zero(); n]);
        for (re, im) in re.chunks_exact_mut(block).zip(im.chunks_exact_mut(block)) {
            for first in (0..step).step_by(8) {
                let pick = |v: &[f32], k: usize| {
                    let i = first + k * step;
                    if apart == 1 { Fx8::load(&v[i..i + 8]) } else { Fx8::from_array(std::array::from_fn(|l| v[i + l * apart])) }
                };
                for k in 0..n {
                    (a[k], b[k]) = (pick(re, k), pick(im, k));
                }
                self.forward(&mut a, &mut b);
                let place = |v: &mut [f32], k: usize, x: Fx8| {
                    let i = first + k * step;
                    if apart == 1 {
                        x.store(&mut v[i..i + 8]);
                    } else {
                        x.to_array().into_iter().enumerate().for_each(|(l, x)| v[i + l * apart] = x);
                    }
                };
                for k in 0..n {
                    place(re, k, a[k]);
                    place(im, k, b[k]);
                }
            }
        }
    }

    /// Inverse of `forward`, scaled so that a round trip is the identity.
    pub fn inverse(&self, re: &mut [f32], im: &mut [f32]) {
        self.forward(im, re);
        let k = 1.0 / self.n as f32;
        re.iter_mut().chain(im.iter_mut()).for_each(|v| *v *= k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::Rng;

    #[test]
    fn matches_the_definition_and_inverts() {
        let n = 32;
        let mut r = Rng::new(3);
        let (a, b): (Vec<f32>, Vec<f32>) = (0..n).map(|_| (r.f() - 0.5, r.f() - 0.5)).unzip();
        let (mut re, mut im) = (a.clone(), b.clone());
        let fft = Fft::new(n);
        fft.forward(&mut re, &mut im);
        for k in 0..n {
            let (mut x, mut y) = (0.0f64, 0.0f64);
            for j in 0..n {
                let w = -std::f64::consts::TAU * (j * k) as f64 / n as f64;
                x += a[j] as f64 * w.cos() - b[j] as f64 * w.sin();
                y += a[j] as f64 * w.sin() + b[j] as f64 * w.cos();
            }
            assert!((re[k] as f64 - x).abs() < 1e-5 && (im[k] as f64 - y).abs() < 1e-5);
        }
        // Along either axis of a sheet it comes to the same.
        let row = |v: &[f32]| [vec![0.0; 3 * n], v.to_vec(), vec![0.0; 4 * n]].concat();
        let column = |v: &[f32]| (0..8 * n).map(|i| if i % 8 == 3 { v[i / 8] } else { 0.0 }).collect::<Vec<f32>>();
        let (mut ra, mut rb, mut ca, mut cb) = (row(&a), row(&b), column(&a), column(&b));
        fft.along(&mut ra, &mut rb, 1);
        fft.along(&mut ca, &mut cb, 8);
        for k in 0..n {
            for (x, y) in [(ra[3 * n + k], re[k]), (rb[3 * n + k], im[k]), (ca[8 * k + 3], re[k]), (cb[8 * k + 3], im[k])] {
                assert!((x - y).abs() < 1e-5);
            }
        }
        fft.inverse(&mut re, &mut im);
        assert!(re.iter().zip(&a).chain(im.iter().zip(&b)).all(|(x, y)| (x - y).abs() < 1e-6));
    }
}
