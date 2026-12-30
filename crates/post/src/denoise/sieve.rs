//! A filter that does the same to every moment of light under way.
//!
//! The pictures of such a shot are sums over the same paths (`em_render::late`),
//! so their noise stands still, and there is one picture that knows best what
//! belongs together: the last one, with all the light there is. It tells the
//! weights by which neighbours are averaged, once, and every moment goes through
//! the same weights. What two moments differ by comes out as if it had been
//! filtered by itself, and nothing is lost or made up between them.
//!
//! Only light that came by way of other things is averaged. What comes straight
//! from a lamp is left as it is, and so every edge of it stays where it is.

use em_base::{par, V3};
use em_render::{Frame, Kind, Moment};
use std::array::from_fn;

/// Neighbours are averaged several times, each time twice as far apart: by so
/// many rounds, for haze, for matte light and for gloss, whose reflections are
/// finer.
const ROUNDS: [usize; 3] = [6, 6, 4];
/// Differences of light that still count as noise, in deviations of it, and the
/// share of the light itself that does.
const NOISE: [f32; 3] = [4.0, 4.0, 3.0];
const SAME: f32 = 0.02;
/// How soon surfaces that face other ways are left out.
const FACING: f32 = 48.0;
/// The part of the distance by which depths may differ, beyond what a surface
/// that runs on would bring.
const NEAR: f32 = 0.01;
/// Pixels on an outline show a little of what is on both sides of it and are like
/// none of their neighbours. When these are clean, so many more rounds give such a
/// pixel the light of those that it is most like.
const MENDED: usize = 2;
/// A pixel is one of those if a smaller share of the eight around it is like it.
/// Along a straight outline those next to it have three.
const KIN: f32 = 0.3;
/// Reflectance below which a surface tells nothing about the light on it.
const BLACK: f32 = 1e-3;

/// A pixel and those around it.
const TAPS: usize = 9;

/// Weights for the light of one kind.
struct Mesh {
    /// By rounds: how far apart neighbours are, and for every line the weights of
    /// the first tap, then of the next.
    rounds: Vec<(usize, Vec<f32>)>,
    /// What the light is to be multiplied by in the end: the reflectance of the
    /// pixel over what the averaged light has met.
    over: [Vec<f32>; 3],
}

pub struct Sieve {
    w: usize,
    h: usize,
    /// For `Kind::Air`, `Kind::Body` and `Kind::Gloss`, where there is any.
    kinds: [Option<Mesh>; 3],
}

/// What tells whether two pixels show the same thing.
struct Guides {
    normal: Vec<V3>,
    depth: Vec<f32>,
    /// By how much the depth of a pixel changes to the right and downwards.
    slope: [Vec<f32>; 2],
    /// Whether it is on an outline, from 0 to 1.
    lone: Vec<f32>,
}

type Plane3 = [Vec<f32>; 3];

fn planes(v: &[V3]) -> Plane3 {
    [v.iter().map(|c| c.x).collect(), v.iter().map(|c| c.y).collect(), v.iter().map(|c| c.z).collect()]
}

impl Sieve {
    /// From the picture with all light, as traced, and what it is made of.
    pub fn new(f: &Frame, all: &Moment) -> Sieve {
        let (w, h) = (f.w, f.h);
        let guides = Guides::new(f);
        let kinds = [Kind::Air, Kind::Body, Kind::Gloss].map(|kind| {
            let light = &all[kind as usize];
            if light.is_empty() {
                return None;
            }
            let (met, shown, var) = match kind {
                Kind::Body => (f.lit[0].met.clone(), f.guides.body.clone(), &f.lit[0].var),
                Kind::Gloss => (f.lit[1].met.clone(), f.guides.gloss.clone(), &f.lit[1].var),
                _ => (vec![V3::ONE; w * h], vec![V3::ONE; w * h], &f.air.var),
            };
            Some(Mesh::new([w, h], kind as usize, light, &met, &shown, var, &guides))
        });
        Sieve { w, h, kinds }
    }

    /// A moment made clean.
    pub fn clean(&self, now: &Moment) -> Vec<V3> {
        let mut sum = now[Kind::Apart as usize].clone();
        for (mesh, light) in self.kinds.iter().zip(now).filter_map(|(m, l)| Some((m.as_ref()?, l))) {
            let light = mesh.filter(planes(light), self.w, self.h);
            par::chunks_mut(&mut sum, self.w, |y, row| {
                let at = y * self.w;
                for (x, s) in row.iter_mut().enumerate() {
                    let [r, g, b] = from_fn(|c| light[c][at + x] * mesh.over[c][at + x]);
                    *s += V3::new(r, g, b);
                }
            });
        }
        sum
    }
}

impl Guides {
    fn new(f: &Frame) -> Guides {
        let (w, h, depth) = (f.w, f.h, &f.guides.depth);
        // The smaller step of those to both sides: the other may lead over an edge.
        let slope = [(1, 0), (0, 1)].map(|(dx, dy)| {
            by_lines(w, h, |x, y| {
                let i = y * w + x;
                let next = (x + dx < w && y + dy < h).then(|| depth[i + dy * w + dx] - depth[i]);
                let last = (x >= dx && y >= dy).then(|| depth[i] - depth[i - dy * w - dx]);
                match (last, next) {
                    (Some(a), Some(b)) => if a.abs() < b.abs() { a } else { b },
                    (a, b) => a.or(b).unwrap_or(0.0),
                }
            })
        });
        let mut g = Guides { normal: f.guides.normal.iter().map(|n| *n / n.len().max(1e-6)).collect(), depth: depth.clone(), slope, lone: vec![] };
        g.lone = by_lines(w, h, |x, y| {
            let like: f32 = around(x, y, 1, w, h).filter(|n| n.tap != TAPS / 2).map(|n| (-g.apart(y * w + x, n.at, n.off)).exp()).sum();
            (1.0 - like / (KIN * (TAPS - 1) as f32)).max(0.0)
        });
        g
    }

    /// How little the pixels `i` and `k` have in common, `k` lying `(dx, dy)`
    /// from `i`.
    fn apart(&self, i: usize, k: usize, (dx, dy): (f32, f32)) -> f32 {
        let (along, across) = (self.slope[0][i] * dx, self.slope[1][i] * dy);
        let deep = (self.depth[k] - self.depth[i] - along - across).abs() / (NEAR + 0.5 * (along.abs() + across.abs()));
        // The sky has none, and is told by its depth.
        let turned = (self.normal[i].len2() * self.normal[k].len2() - self.normal[i].dot(self.normal[k])).max(0.0) * FACING;
        deep + turned
    }
}

impl Mesh {
    fn new([w, h]: [usize; 2], kind: usize, light: &[V3], met: &[V3], shown: &[V3], var: &[f32], guides: &Guides) -> Mesh {
        let n = w * h;
        // Light by itself, without the pattern of what it falls on, and how far it
        // may be off by chance.
        let bright: Vec<f32> = met.iter().map(|m| m.luma().max(BLACK)).collect();
        let mut now: Vec<f32> = (0..n).map(|i| light[i].luma() / bright[i]).collect();
        let mut var: Vec<f32> = (0..n).map(|i| var[i] / 3.0 / bright[i].powi(2)).collect();
        let mut met = planes(met);
        let mut rounds = vec![];
        // What is black says little, and that loudly.
        let trust = |k: usize| (bright[k] / BLACK - 1.0).clamp(1e-3, 1.0);
        let steps = (0..ROUNDS[kind]).map(|r| 1usize << r).chain([1; MENDED]);
        for (round, step) in steps.enumerate() {
            let calm = even(&var, w, h);
            let weigh = |x: usize, y: usize, row: &mut [f32]| {
                let i = y * w + x;
                let far = NOISE[kind] * calm[i].sqrt() + SAME * now[i].abs() + 1e-9;
                around(x, y, step, w, h).for_each(|n| {
                    let off = guides.apart(i, n.at, n.off) + (now[n.at] - now[i]).abs() / far;
                    row[n.tap * w + x] = if n.tap == TAPS / 2 { n.near } else { n.near * trust(n.at) * (-off).exp() };
                });
            };
            let mend = |x: usize, y: usize, row: &mut [f32]| {
                let i = y * w + x;
                row[TAPS / 2 * w + x] = 1.0 - guides.lone[i];
                if guides.lone[i] == 0.0 {
                    return;
                }
                let others = || around(x, y, step, w, h).filter(|n| n.tap != TAPS / 2);
                let off = |n: &Next| guides.apart(i, n.at, n.off);
                let least = others().map(|n| off(&n)).fold(f32::INFINITY, f32::min).max(1e-3);
                let mut sum = 1e-9;
                others().for_each(|n| {
                    let v = n.near * trust(n.at) * (1.05 - guides.lone[n.at]) * (-off(&n) / least).exp();
                    row[n.tap * w + x] = v;
                    sum += v;
                });
                others().for_each(|n| row[n.tap * w + x] *= guides.lone[i] / sum);
            };
            let weights = par::map(h, |y| {
                let mut row = vec![0.0; TAPS * w];
                for x in 0..w {
                    if round < ROUNDS[kind] { weigh(x, y, &mut row) } else { mend(x, y, &mut row) }
                    let sum: f32 = (0..TAPS).map(|t| row[t * w + x]).sum();
                    (0..TAPS).for_each(|t| row[t * w + x] /= sum.max(1e-30));
                }
                row
            })
            .concat();
            now = pass(&weights, &now, w, h, step, |v| v);
            var = pass(&weights, &var, w, h, step, |v| v * v);
            met = met.map(|m| pass(&weights, &m, w, h, step, |v| v));
            rounds.push((step, weights));
        }
        let shown = planes(shown);
        let over = from_fn(|c| shown[c].iter().zip(&met[c]).map(|(s, m)| if *m > 0.0 { s / m } else { 0.0 }).collect());
        Mesh { rounds, over }
    }

    fn filter(&self, light: Plane3, w: usize, h: usize) -> Plane3 {
        let mut light = light;
        for (step, weights) in &self.rounds {
            light = light.map(|c| pass(weights, &c, w, h, *step, |v| v));
        }
        light
    }
}

/// Steps to the neighbours, the pixel itself in the middle.
fn taps() -> impl Iterator<Item = (i32, i32)> {
    (0..TAPS as i32).map(|t| (t % 3 - 1, t / 3 - 1))
}

/// A pixel that another is averaged with.
struct Next {
    tap: usize,
    at: usize,
    /// How far it is, in pixels, and what it counts for that is so far.
    off: (f32, f32),
    near: f32,
}

/// The pixel `(x, y)` and those `step` from it, as far as there are any.
fn around(x: usize, y: usize, step: usize, w: usize, h: usize) -> impl Iterator<Item = Next> {
    taps().enumerate().filter_map(move |(tap, (dx, dy))| {
        let (a, b) = (x as i32 + dx * step as i32, y as i32 + dy * step as i32);
        let inside = a >= 0 && b >= 0 && a < w as i32 && b < h as i32;
        let near = [0.5, 0.25][dx.unsigned_abs() as usize] * [0.5, 0.25][dy.unsigned_abs() as usize];
        inside.then(|| Next { tap, at: b as usize * w + a as usize, off: ((dx * step as i32) as f32, (dy * step as i32) as f32), near })
    })
}

/// One number for every pixel.
fn by_lines(w: usize, h: usize, of: impl Fn(usize, usize) -> f32 + Sync) -> Vec<f32> {
    par::map(h, |y| (0..w).map(|x| of(x, y)).collect::<Vec<_>>()).concat()
}

/// Average by `weights`, of which `by` tells what they count for.
fn pass(weights: &[f32], v: &[f32], w: usize, h: usize, step: usize, by: impl Fn(f32) -> f32 + Sync) -> Vec<f32> {
    let mut out = vec![0.0; w * h];
    par::chunks_mut(&mut out, w, |y, row| {
        for (t, (dx, dy)) in taps().enumerate() {
            let line = y as i32 + dy * step as i32;
            if line < 0 || line >= h as i32 {
                continue;
            }
            let (from, weights) = (&v[line as usize * w..][..w], &weights[(y * TAPS + t) * w..][..w]);
            // The part of the line whose neighbours are in the picture.
            let (first, last) = if dx < 0 { (step.min(w), w) } else if dx > 0 { (0, w.saturating_sub(step)) } else { (0, w) };
            let from = &from[(first as i32 + dx * step as i32).max(0) as usize..];
            for ((o, k), v) in row[first..last].iter_mut().zip(&weights[first..last]).zip(from) {
                *o += by(*k) * v;
            }
        }
    });
    out
}

/// A little smoother: of few samples the variance is not known better than that.
fn even(v: &[f32], w: usize, h: usize) -> Vec<f32> {
    let k = [0.25, 0.5, 0.25];
    let near = |x: usize, n: usize| [x.saturating_sub(1), x, (x + 1).min(n - 1)];
    by_lines(w, h, |x, y| {
        let (rows, cols) = (near(y, h), near(x, w));
        (0..TAPS).map(|t| k[t / 3] * k[t % 3] * v[rows[t / 3] * w + cols[t % 3]]).sum()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::{combine, unit};

    const W: usize = 48;
    const H: usize = 32;

    /// Two walls that meet in a corner, chequered and of unlike brightness, as so
    /// few paths show them that a pixel is off by a quarter.
    fn corner() -> (Frame, Vec<V3>, Vec<V3>) {
        let mut f = Frame::new(W, H);
        let (mut clean, mut noisy) = (vec![], vec![]);
        for i in 0..W * H {
            let (x, y) = (i % W, i / W);
            let paint = V3::splat(if (x / 3 + y / 3) % 2 == 0 { 0.2 } else { 0.7 });
            f.guides.normal[i] = if x < W / 2 { V3::X } else { V3::Z };
            f.guides.depth[i] = 100.0;
            (f.guides.body[i], f.lit[0].met[i]) = (paint, paint);
            let light = paint * if x < W / 2 { 1.0 } else { 3.0 };
            let off = 0.25 * 3f32.sqrt() * (2.0 * unit(combine(1, i as u32)) - 1.0);
            f.lit[0].var[i] = 3.0 * (0.25 * light.x).powi(2);
            clean.push(light);
            noisy.push(light * (1.0 + off));
        }
        (f, clean, noisy)
    }

    /// Pixels are off by less than a tenth of what they were, and nothing comes
    /// across the corner. Two parts of the light are what they are together, and
    /// what comes straight from a lamp stays as it is.
    #[test]
    fn moments_are_cleaned_alike() {
        let (f, clean, noisy) = corner();
        let n = W * H;
        let edge: Vec<V3> = (0..n).map(|i| V3::splat((i % 7 == 0) as u32 as f32)).collect();
        let of = |body: Vec<V3>, apart: Vec<V3>| -> Moment { [vec![], body, vec![], apart] };
        let sieve = Sieve::new(&f, &of(noisy.clone(), edge.clone()));
        assert!(sieve.clean(&of(vec![V3::ZERO; n], edge.clone())) == edge);
        let all = sieve.clean(&of(noisy.clone(), vec![V3::ZERO; n]));
        let off = |a: &[V3]| (a.iter().zip(&clean).map(|(a, b)| (a.x / b.x - 1.0).powi(2)).sum::<f32>() / n as f32).sqrt();
        assert!(off(&all) < 0.1 * off(&noisy), "{} after {}", off(&all), off(&noisy));
        for (i, (a, b)) in all.iter().zip(&clean).enumerate() {
            assert!((a.x / b.x - 1.0).abs() < 0.12, "pixel {} of line {}: {} instead of {}", i % W, i / W, a.x, b.x);
        }
        let part = |k: u32| noisy.iter().enumerate().map(|(i, c)| *c * (k as f32 - unit(combine(2, i as u32))).abs()).collect::<Vec<_>>();
        let two = [0, 1].map(|k| sieve.clean(&of(part(k), vec![V3::ZERO; n])));
        for i in 0..n {
            assert!((two[0][i] + two[1][i] - all[i]).map(f32::abs).max_comp() < 1e-4 * all[i].x);
        }
    }
}
