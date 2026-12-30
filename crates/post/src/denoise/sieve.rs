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
/// Reflectance below which a surface tells nothing about the light on it.
const BLACK: f32 = 1e-3;

/// A pixel and those around it.
const TAPS: usize = 9;

/// Weights for the light of one kind.
struct Mesh {
    /// By rounds: for every line those of the first tap, then of the next.
    rounds: Vec<Vec<f32>>,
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
            par::map(h, |y| {
                let step = |x: usize| {
                    let i = y * w + x;
                    let next = (x + dx < w && y + dy < h).then(|| depth[i + dy * w + dx] - depth[i]);
                    let last = (x >= dx && y >= dy).then(|| depth[i] - depth[i - dy * w - dx]);
                    match (last, next) {
                        (Some(a), Some(b)) => if a.abs() < b.abs() { a } else { b },
                        (a, b) => a.or(b).unwrap_or(0.0),
                    }
                };
                (0..w).map(step).collect::<Vec<_>>()
            })
            .concat()
        });
        Guides { normal: f.guides.normal.iter().map(|n| *n / n.len().max(1e-6)).collect(), depth: depth.clone(), slope }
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
        for round in 0..ROUNDS[kind] {
            let step = 1usize << round;
            let calm = even(&var, w, h);
            let weights: Vec<f32> = par::map(h, |y| {
                let mut row = vec![0.0; TAPS * w];
                for x in 0..w {
                    let i = y * w + x;
                    let far = NOISE[kind] * calm[i].sqrt() + SAME * now[i].abs() + 1e-9;
                    let mut sum = 0.0;
                    for (t, (dx, dy)) in taps().enumerate() {
                        let (a, b) = (x as i32 + dx * step as i32, y as i32 + dy * step as i32);
                        if a < 0 || b < 0 || a >= w as i32 || b >= h as i32 {
                            continue;
                        }
                        let k = b as usize * w + a as usize;
                        let near = [0.5, 0.25][dx.unsigned_abs() as usize] * [0.5, 0.25][dy.unsigned_abs() as usize];
                        let off = guides.apart(i, k, ((dx * step as i32) as f32, (dy * step as i32) as f32)) + (now[k] - now[i]).abs() / far;
                        // What is black says little, and that loudly.
                        let trust = (bright[k] / BLACK - 1.0).clamp(1e-3, 1.0);
                        let v = if t == TAPS / 2 { near } else { near * trust * (-off).exp() };
                        row[t * w + x] = v;
                        sum += v;
                    }
                    (0..TAPS).for_each(|t| row[t * w + x] /= sum);
                }
                row
            })
            .concat();
            now = pass(&weights, &now, w, h, step, |v| v);
            var = pass(&weights, &var, w, h, step, |v| v * v);
            met = met.map(|m| pass(&weights, &m, w, h, step, |v| v));
            rounds.push(weights);
        }
        let shown = planes(shown);
        let over = from_fn(|c| shown[c].iter().zip(&met[c]).map(|(s, m)| if *m > 0.0 { s / m } else { 0.0 }).collect());
        Mesh { rounds, over }
    }

    fn filter(&self, light: Plane3, w: usize, h: usize) -> Plane3 {
        let mut light = light;
        for (round, weights) in self.rounds.iter().enumerate() {
            light = light.map(|c| pass(weights, &c, w, h, 1 << round, |v| v));
        }
        light
    }
}

/// Steps to the neighbours, the pixel itself in the middle.
fn taps() -> impl Iterator<Item = (i32, i32)> {
    (0..TAPS as i32).map(|t| (t % 3 - 1, t / 3 - 1))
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
    par::map(h, |y| {
        let rows = near(y, h);
        (0..w).map(|x| {
            let cols = near(x, w);
            (0..TAPS).map(|t| k[t / 3] * k[t % 3] * v[rows[t / 3] * w + cols[t % 3]]).sum()
        })
        .collect::<Vec<f32>>()
    })
    .concat()
}
