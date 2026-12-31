//! Steam and smoke as something to look at: how dense it is from place to
//! place while the shutter is open.
//!
//! What has not mixed with the air stays sharp however far it is stretched and
//! folded; what has is soft over its whole width. Motes of both kinds are drawn
//! on a stack of nets, each twice as coarse as the one before and each mote on
//! those two that are about as coarse as it is wide, and then all are added up
//! on the finest.

use crate::bake::{Bake, RATE};
use crate::plume::{Mote, Plume};
use em_base::{par, Aabb, V3};
use em_field::Lattice;

/// Greatest density drawn, where the source's is 1.
const MOST: f32 = 1.5;
/// Moments that stand for the whole time the shutter is open. An instant is only one.
const MOMENTS: usize = 4;
/// How wide a mote comes out on a net, in steps of it.
const BLUR: f32 = 0.76;

/// A net, its points in steps of its own from the corner of all of them.
struct Net {
    n: [usize; 3],
    v: Vec<f32>,
}

/// How dense it is while the shutter is open, 1 being as dense as fresh from
/// the source.
pub fn exposed(bake: &mut Bake<Plume>, open: f32, close: f32) -> Option<Lattice> {
    let means = bake.process().means;
    // Its ticks may be longer than those of other simulations.
    let [open, close] = [open, close].map(|t| t * (means.rate / RATE));
    bake.run(open);
    bake.run(close);
    let moments = if close > open { MOMENTS } else { 1 };
    let at = |k: usize| open + (close - open) * (k as f32 + 0.5) / moments as f32;
    let seen: Vec<(&[Mote], f32)> = (0..moments).map(|k| bake.get(at(k))).map(|(_, m, f)| (&m[..], f)).collect();
    let mut b = Aabb::EMPTY;
    for m in seen.iter().flat_map(|s| s.0) {
        let around = V3::splat(2.5 * m.wide);
        [m.p, m.was].into_iter().for_each(|p| b = b.union(&Aabb::new(p - around, p + around)));
    }
    if b.lo.x > b.hi.x {
        return None;
    }
    let (size, plume) = (b.size(), bake.process());
    let h = plume.fine().max((size.x * size.y * size.z / means.points).cbrt());
    let lo = b.lo - V3::splat(4.0 * h);
    let n = ((b.hi - lo) / h).map(|v| v.ceil() + 4.0);
    let mut nets = vec![Net::new([n.x as usize, n.y as usize, n.z as usize])];
    let each = plume.each() / moments as f32;
    for (motes, f) in seen {
        for q in motes {
            let p = q.was.mix(q.p, f);
            let level = (q.wide / (BLUR * h)).max(1.0).log2();
            let (k, coarser) = (level as usize, level.fract());
            for (k, share) in [(k, 1.0 - coarser), (k + 1, coarser)] {
                if share > 0.0 {
                    while nets.len() <= k {
                        nets.push(nets[nets.len() - 1].coarser());
                    }
                    let h = h * (1 << k) as f32;
                    nets[k].splat((p - lo) / h, share * q.left * plume.formed(p) * each / h.powi(3));
                }
            }
        }
    }
    let mut all = nets.pop()?;
    while let Some(finer) = nets.pop() {
        all = finer.plus(&all);
    }
    all.even();
    // Air cannot be squeezed, so nothing in it gets denser than it was at the
    // source; motes that bunch up a little would say otherwise.
    all.v.iter_mut().filter(|v| **v > 0.0).for_each(|v| *v = MOST * (1.0 - (-*v / MOST).exp()));
    Some(Lattice::new(lo, h, all.n, all.v))
}

impl Net {
    fn new(n: [usize; 3]) -> Net {
        Net { n, v: vec![0.0; n.iter().product()] }
    }

    /// An empty one that covers the same with steps twice as long.
    fn coarser(&self) -> Net {
        Net::new(self.n.map(|n| n.div_ceil(2) + 2))
    }

    /// Spread `m` over the 27 points around `q` with quadratic splines.
    fn splat(&mut self, q: V3, m: f32) {
        let n = self.n;
        let cell = |v: f32, n: usize| {
            let i = (v + 0.5).clamp(1.0, n as f32 - 2.0) as usize;
            let d = (v - i as f32).clamp(-0.5, 0.5);
            (i - 1, [0.5 * (0.5 - d).powi(2), 0.75 - d * d, 0.5 * (0.5 + d).powi(2)])
        };
        let ((x, wx), (y, wy), (z, wz)) = (cell(q.x, n[0]), cell(q.y, n[1]), cell(q.z, n[2]));
        for (c, wz) in wz.iter().enumerate() {
            for (b, wy) in wy.iter().enumerate() {
                let i = x + n[0] * (y + b + n[1] * (z + c));
                let w = m * wy * wz;
                self.v[i..i + 3].iter_mut().zip(wx).for_each(|(v, wx)| *v += w * wx);
            }
        }
    }

    /// With what stands on the next coarser net added. That is taken for a
    /// cubic spline and cut in half, axis by axis, so that it has no edges
    /// where its own points are.
    fn plus(self, coarse: &Net) -> Net {
        let halved = (0..3).fold(None, |v: Option<Net>, axis| {
            let v = v.as_ref().unwrap_or(coarse);
            let mut n = v.n;
            n[axis] = self.n[axis];
            let (step, long): (usize, usize) = (n[..axis].iter().product(), v.n[axis]);
            let row = |i: usize| {
                let (before, k, after) = (i % step, i / step % n[axis], i / step / n[axis]);
                let at = |k: usize| v.v[before + step * (k.min(long - 1) + long * after)];
                let j = k / 2;
                if k % 2 == 1 { 0.5 * (at(j) + at(j + 1)) } else { 0.125 * (at(j.saturating_sub(1)) + 6.0 * at(j) + at(j + 1)) }
            };
            const PART: usize = 1 << 16;
            let len = n.iter().product::<usize>();
            let part = |k: usize| (k * PART..((k + 1) * PART).min(len)).map(row).collect::<Vec<_>>();
            Some(Net { n, v: par::map(len.div_ceil(PART), part).concat() })
        });
        let v = self.v.iter().zip(halved.iter().flat_map(|h| &h.v)).map(|(a, b)| a + b).collect();
        Net { v, ..self }
    }

    /// Take the graininess of single motes out: each point becomes half of
    /// itself and half of its neighbours, along each axis in turn.
    fn even(&mut self) {
        let (n, v) = (self.n, &mut self.v);
        for step in [1, n[0], n[0] * n[1]] {
            // What stood in the layer before.
            let mut before = vec![0.0; step];
            for k in 0..v.len() / step - 1 {
                let (now, next) = v[k * step..].split_at_mut(step);
                for ((v, before), next) in now.iter_mut().zip(&mut before).zip(next) {
                    let was = *v;
                    *v = 0.5 * was + 0.25 * (*before + *next);
                    *before = was;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    #[test]
    fn a_net_twice_as_coarse_adds_as_much_and_no_steps() {
        let fine = Net::new([24, 20, 24]);
        let mut coarse = fine.coarser();
        coarse.splat(v3(5.3, 5.1, 6.2), 1.0);
        let sum = fine.plus(&coarse);
        // Eight fine points for every coarse one.
        assert!((sum.v.iter().sum::<f32>() - 8.0).abs() < 1e-3);
        let row = |x: usize| sum.v[x + 24 * (10 + 20 * 12)];
        let bend = (1..23).map(|x| (row(x - 1) - 2.0 * row(x) + row(x + 1)).abs()).fold(0.0, f32::max);
        // Straight lines from one coarse point to the next would bend by .74.
        assert!(bend < 0.6 * row(11), "{bend} at {}", row(11));
    }
}
