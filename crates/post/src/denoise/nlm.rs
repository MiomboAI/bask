//! Non-local means: every pixel becomes a mean of the pixels around it that
//! look the same, patch by patch, allowing for their known variance.

use super::signal::Signal;
use super::tile::{assemble, Mean, Rimmed, Sum, Tile};
use em_base::Fx8;

/// Average some signals, each by itself, over a window of `radius`; `k` is how
/// many standard deviations of difference still count as equal.
pub fn filter(all: &[Signal], k: f32, radius: isize) -> Vec<Signal> {
    let Some(first) = all.first() else { return vec![] };
    let channels: Vec<usize> = all.iter().map(|s| s.c.len()).collect();
    let means = assemble(first.var.w, first.var.h, &channels, |tile| all.iter().map(|s| around(s, k, radius, &tile)).collect());
    means.into_iter().map(|t| t.mean).collect()
}

/// The same for a tile of one signal.
fn around(s: &Signal, k: f32, radius: isize, tile: &Tile) -> Mean {
    let k2 = Fx8::splat(k * k);
    let (mut diff, mut sum) = (Rimmed::new(), Sum::new(s.c.len()));
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            tile.rimmed::<3>(|x, y, at| {
                let (vp, vq) = (s.var.load(x, y), s.var.load(x + dx, y + dy));
                let mut d2 = Fx8::zero();
                for p in &s.c {
                    let d = p.load(x, y) - p.load(x + dx, y + dy);
                    d2 = d.mul_add(d, d2);
                }
                diff.put(at, (d2 - (vp + vp.min(vq))) / k2.mul_add(vp + vq, Fx8::splat(1e-12)));
            });
            let diff = diff.patches::<3>(tile);
            tile.cells(|x, y, at| {
                let (x, y) = (x + dx, y + dy);
                let k = (-diff.at(at).max(Fx8::zero())).exp();
                sum.add(at, k, s.c.iter().map(|c| c.load(x, y)), s.var.load(x, y));
            });
        }
    }
    sum.mean()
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
        let s = Signal::scalar(w, h, |i| truth(i) + noise(i), |_| sigma * sigma);
        let out = filter(std::slice::from_ref(&s), 0.6, 4).remove(0);
        let (mut before, mut after, mut told) = (0.0, 0.0, 0.0);
        for i in 0..w * h {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            before += (s.c[0].at(x, y) - truth(i)).powi(2);
            after += (out.c[0].at(x, y) - truth(i)).powi(2);
            told += out.var.at(x, y);
        }
        assert!(after < before * 0.1, "{before} -> {after}");
        assert!(told < before * 0.1 && told > 0.0, "variance said to be left: {told} of {before}");
    }
}
