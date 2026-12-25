//! Fast Fourier transform for power-of-two lengths, on separate real and
//! imaginary arrays so the compiler can vectorise the butterflies.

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
    pub fn forward(&self, re: &mut [f32], im: &mut [f32]) {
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
                    ra[k] += x;
                    ia[k] += y;
                }
            }
            half *= 2;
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
        fft.inverse(&mut re, &mut im);
        assert!(re.iter().zip(&a).chain(im.iter().zip(&b)).all(|(x, y)| (x - y).abs() < 1e-6));
    }
}
