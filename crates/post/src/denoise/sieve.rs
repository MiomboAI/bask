//! A filter that does the same to every moment of light under way.
//!
//! The pictures of such a shot are sums over the same paths (`em_render::late`),
//! so their noise stands still, and there is one picture that knows best what
//! belongs together: the last one, with all the light there is. It tells the
//! weights by which neighbours are averaged, once, and every moment goes through
//! the same weights. What two moments differ by comes out as if it had been
//! filtered by itself, and nothing is lost or made up between them.
//!
//! Only light that came by way of other things is averaged at every moment. Of what
//! comes straight from a lamp only the end is, when all of it is there: where there
//! are many lamps, paths ask now for one and now for another. Which part of that a
//! pixel has got at some moment its own paths tell, and so every edge stays where it
//! is. And no light runs ahead of an edge: what a pixel would get from neighbours to
//! whom light has come sooner is left out until there can be some.

use em_base::{par, V3};
use em_render::{Frame, Kind, Moment, Noise};
use std::array::from_fn;

/// How light of one kind is averaged.
struct Way {
    /// Several times, each time with neighbours twice as far apart.
    rounds: usize,
    /// Differences of light that still count as noise, in deviations of it, and the
    /// share of the light itself that does.
    noise: f32,
    same: f32,
    /// Whether pixels on outlines are mended.
    mends: bool,
    /// Whether sparks are taken out.
    calms: bool,
    /// How far off light is by chance is told by the pixels around too, in so many rounds:
    /// one that has not found what few do seems to know very well that there is nothing.
    /// But in a shadow light is not as unsure as beside it.
    doubts: usize,
}

/// For `Kind::Air`, `Kind::Body` and `Kind::Gloss`, whose reflections are finer.
const WAYS: [Way; 3] = [
    Way { rounds: 6, noise: 4.0, same: 0.02, mends: true, calms: true, doubts: 3 },
    Way { rounds: 6, noise: 4.0, same: 0.02, mends: true, calms: true, doubts: 3 },
    Way { rounds: 4, noise: 3.0, same: 0.02, mends: true, calms: true, doubts: 3 },
];
/// A pixel may be so many times as bright as all but `RANK` of those up to `NEXT` from it.
/// Light that hardly any path finds is a spark otherwise, and as nothing around it is like
/// it, it would stay. Light with an edge is spared: that of a lamp in a glass is as small.
const GAIN: f32 = 1.5;
const RANK: usize = 5;
const NEXT: usize = 3;

/// For `Kind::BodyEdge` and `Kind::GlossEdge`. Of these it is known well how far they are
/// off, and mostly that is next to nothing: shadows stay as sharp as they are.
const EDGES: [Way; 2] = [
    Way { rounds: 5, noise: 3.0, same: 0.002, mends: true, calms: false, doubts: 0 },
    Way { rounds: 4, noise: 3.0, same: 0.002, mends: true, calms: false, doubts: 0 },
];
/// How soon surfaces that face other ways are left out.
const FACING: f32 = 48.0;
/// The part of the distance by which depths may differ, beyond what a surface
/// that runs on would bring.
const NEAR: f32 = 0.01;
/// Pixels on an outline show a little of what is on both sides of it and are like
/// none of their neighbours. When these are clean, so many more rounds give such a
/// pixel the light of those that it is most like, as far as it is not sure of its own:
/// what it differs from them by counts as noise up to `UNSURE` deviations. If it were
/// always that of one side the outline would be a stair.
const MENDED: usize = 2;
const UNSURE: f32 = 2.0;
/// A pixel is one of those if a smaller share of the eight around it is like it.
/// Along a straight outline those next to it have three.
const KIN: f32 = 0.3;
/// Reflectance below which a surface tells nothing about the light on it.
const BLACK: f32 = 1e-3;

/// A pixel and those around it.
const TAPS: usize = 9;

/// Weights for the light of one kind.
struct Mesh {
    /// The part of its light that a pixel may keep; nothing if that is all of it.
    keep: Vec<f32>,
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
    /// What is there of them before any light has come or gone, clean.
    before: [Option<Plane3>; 3],
    /// For `Kind::BodyEdge` and `Kind::GlossEdge` all light that there will be, as traced
    /// and clean.
    edges: [[Vec<V3>; 2]; 2],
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
    /// From the picture with `all` light, as traced, what it is made of and how much
    /// `noise` the edges have; and from what is there `before` any light has come or
    /// gone.
    pub fn new(f: &Frame, all: &Moment, noise: &Noise, before: &Moment) -> Sieve {
        let (w, h) = (f.w, f.h);
        let guides = Guides::new(f);
        let ones = || vec![V3::ONE; w * h];
        let lit = |k: usize| (f.lit[k].met.clone(), if k == 0 { f.guides.body.clone() } else { f.guides.gloss.clone() });
        let kinds = [Kind::Air, Kind::Body, Kind::Gloss].map(|kind| {
            let light = &all[kind as usize];
            if light.is_empty() {
                return None;
            }
            let ((met, shown), var) = match kind {
                Kind::Body => (lit(0), &f.lit[0].var),
                Kind::Gloss => (lit(1), &f.lit[1].var),
                _ => ((ones(), ones()), &f.air.var),
            };
            Some(Mesh::new([w, h], &WAYS[kind as usize], light, &met, &shown, var, &guides))
        });
        let dark = |light: &[V3]| light.iter().all(|c| *c == V3::ZERO);
        let before = from_fn(|k| {
            let mesh = kinds[k].as_ref().filter(|_| k != Kind::Air as usize)?;
            Some(if dark(&before[k]) { from_fn(|_| vec![0.0; w * h]) } else { mesh.filter(planes(&before[k]), w, h) })
        });
        let edges = from_fn(|k| {
            let light = &all[Kind::BodyEdge as usize + k];
            if dark(light) {
                return [vec![], vec![]];
            }
            let (met, shown) = lit(k);
            let mesh = Mesh::new([w, h], &EDGES[k], light, &met, &shown, &noise[k], &guides);
            let clean = mesh.filter(planes(light), w, h);
            [light.clone(), (0..w * h).map(|i| mesh.lit(&clean, i)).collect()]
        });
        Sieve { w, h, kinds, before, edges }
    }

    /// A moment made clean, with the lamps going on or `off`. No light can have come to or
    /// gone from what the pixels show that still wait for it. Where nothing is known of that
    /// there is nothing that light with an edge could fall on.
    pub fn clean(&self, now: &Moment, off: bool, waits: impl Fn(usize) -> Option<bool> + Sync) -> Vec<V3> {
        let mut sum = now[Kind::Apart as usize].clone();
        for (k, mesh) in self.kinds.iter().enumerate().filter_map(|(k, m)| Some((k, m.as_ref()?))) {
            let light = mesh.filter(planes(&now[k]), self.w, self.h);
            par::chunks_mut(&mut sum, self.w, |y, row| {
                for (s, i) in row.iter_mut().zip(y * self.w..) {
                    let before = self.before[k].as_ref().filter(|_| waits(i) == Some(true));
                    *s += mesh.lit(before.unwrap_or(&light), i);
                }
            });
        }
        for ([all, clean], now) in self.edges.iter().zip(&now[Kind::BodyEdge as usize..]).filter(|(e, _)| !e[0].is_empty()) {
            // A pixel that has found nothing at all but gets some from its neighbours gets
            // that as soon as it can.
            let none = |i: usize| if waits(i) == Some(off) { 1.0 } else { 0.0 };
            let part = |now: f32, all: f32, i: usize| if all > 0.0 { now / all } else { none(i) };
            par::chunks_mut(&mut sum, self.w, |y, row| {
                for (s, i) in row.iter_mut().zip(y * self.w..) {
                    let (n, a) = (now[i], all[i]);
                    *s += clean[i] * V3::new(part(n.x, a.x, i), part(n.y, a.y, i), part(n.z, a.z, i));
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

    /// Weights of neighbours by that alone.
    fn alike(&self, step: usize, w: usize, h: usize) -> Vec<f32> {
        let rows = par::map(h, |y| {
            let mut row = vec![0.0; TAPS * w];
            for x in 0..w {
                around(x, y, step, w, h).for_each(|n| row[n.tap * w + x] = n.near * (-self.apart(y * w + x, n.at, n.off)).exp());
                let sum: f32 = (0..TAPS).map(|t| row[t * w + x]).sum();
                (0..TAPS).for_each(|t| row[t * w + x] /= sum);
            }
            row
        });
        rows.concat()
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

/// Which part of its light the pixel `(x, y)` may keep.
fn believed(light: &[f32], x: usize, y: usize, w: usize, h: usize) -> f32 {
    let mut top = [0.0f32; RANK + 1];
    for b in y.saturating_sub(NEXT)..(y + NEXT + 1).min(h) {
        for a in (x.saturating_sub(NEXT)..(x + NEXT + 1).min(w)).filter(|a| (*a, b) != (x, y)) {
            let mut v = light[b * w + a];
            for t in &mut top {
                (*t, v) = (t.max(v), t.min(v));
            }
        }
    }
    (GAIN * top[RANK] / light[y * w + x].max(1e-30)).min(1.0)
}

impl Mesh {
    fn new([w, h]: [usize; 2], way: &Way, light: &[V3], met: &[V3], shown: &[V3], var: &[f32], guides: &Guides) -> Mesh {
        let n = w * h;
        // Light by itself, without the pattern of what it falls on, and how far it
        // may be off by chance.
        let bright: Vec<f32> = met.iter().map(|m| m.luma().max(BLACK)).collect();
        let mut now: Vec<f32> = (0..n).map(|i| light[i].luma() / bright[i]).collect();
        let mut var: Vec<f32> = (0..n).map(|i| var[i] / 3.0 / bright[i].powi(2)).collect();
        let keep = if way.calms { by_lines(w, h, |x, y| believed(&now, x, y, w, h)) } else { vec![] };
        for ((now, var), keep) in now.iter_mut().zip(&mut var).zip(&keep) {
            (*now, *var) = (*now * keep, *var * keep * keep);
        }
        let own = var.clone();
        for step in (0..way.doubts).map(|r| 1usize << r) {
            var = pass(&guides.alike(step, w, h), &var, w, h, step, |v| v);
        }
        // A spark knows best how unsure it is.
        var.iter_mut().zip(&own).for_each(|(v, own)| *v = v.max(*own));
        // On an outline that is not told by pixels like it, for there are none.
        let doubt = even(&var, w, h);
        let mut met = planes(met);
        let mut rounds = vec![];
        // What is black says little, and that loudly.
        let trust = |k: usize| (bright[k] / BLACK - 1.0).clamp(1e-3, 1.0);
        let steps = (0..way.rounds).map(|r| 1usize << r).chain([1; MENDED].into_iter().filter(|_| way.mends));
        for (round, step) in steps.enumerate() {
            let calm = even(&var, w, h);
            let weigh = |x: usize, y: usize, row: &mut [f32]| {
                let i = y * w + x;
                let far = way.noise * calm[i].sqrt() + way.same * now[i].abs() + 1e-9;
                around(x, y, step, w, h).for_each(|n| {
                    let off = guides.apart(i, n.at, n.off) + (now[n.at] - now[i]).abs() / far;
                    row[n.tap * w + x] = if n.tap == TAPS / 2 { n.near } else { n.near * trust(n.at) * (-off).exp() };
                });
            };
            let mend = |x: usize, y: usize, row: &mut [f32]| {
                let i = y * w + x;
                row[TAPS / 2 * w + x] = 1.0;
                if guides.lone[i] == 0.0 {
                    return;
                }
                let others = || around(x, y, step, w, h).filter(|n| n.tap != TAPS / 2);
                let off = |n: &Next| guides.apart(i, n.at, n.off);
                let least = others().map(|n| off(&n)).fold(f32::INFINITY, f32::min).max(1e-3);
                let (mut sum, mut light) = (1e-9, 0.0);
                others().for_each(|n| {
                    let v = n.near * trust(n.at) * (1.05 - guides.lone[n.at]) * (-off(&n) / least).exp();
                    row[n.tap * w + x] = v;
                    sum += v;
                    light += v * now[n.at];
                });
                let far = (now[i] - light / sum).powi(2);
                let part = guides.lone[i] * (UNSURE.powi(2) * doubt[i] / far.max(1e-30)).min(1.0);
                row[TAPS / 2 * w + x] = 1.0 - part;
                others().for_each(|n| row[n.tap * w + x] *= part / sum);
            };
            let weights = par::map(h, |y| {
                let mut row = vec![0.0; TAPS * w];
                for x in 0..w {
                    if round < way.rounds { weigh(x, y, &mut row) } else { mend(x, y, &mut row) }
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
        Mesh { keep, rounds, over }
    }

    /// The light of pixel `i`, on the surface that it shows, if that averaged is `light`.
    #[inline(always)]
    fn lit(&self, light: &Plane3, i: usize) -> V3 {
        V3::new(light[0][i] * self.over[0][i], light[1][i] * self.over[1][i], light[2][i] * self.over[2][i])
    }

    fn filter(&self, light: Plane3, w: usize, h: usize) -> Plane3 {
        let mut light = light;
        light.iter_mut().for_each(|c| c.iter_mut().zip(&self.keep).for_each(|(c, keep)| *c *= keep));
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
        let none = || vec![V3::ZERO; n];
        let of = |body: Vec<V3>, apart: Vec<V3>| -> Moment { [vec![], body, vec![], apart, none(), none()] };
        let sieve = Sieve::new(&f, &of(noisy.clone(), edge.clone()), &[vec![0.0; n], vec![0.0; n]], &of(none(), none()));
        let clean_now = |now: &Moment| sieve.clean(now, false, |_| Some(false));
        assert!(clean_now(&of(none(), edge.clone())) == edge);
        let all = clean_now(&of(noisy.clone(), none()));
        let off = |a: &[V3]| (a.iter().zip(&clean).map(|(a, b)| (a.x / b.x - 1.0).powi(2)).sum::<f32>() / n as f32).sqrt();
        assert!(off(&all) < 0.1 * off(&noisy), "{} after {}", off(&all), off(&noisy));
        for (i, (a, b)) in all.iter().zip(&clean).enumerate() {
            assert!((a.x / b.x - 1.0).abs() < 0.12, "pixel {} of line {}: {} instead of {}", i % W, i / W, a.x, b.x);
        }
        let part = |k: u32| noisy.iter().enumerate().map(|(i, c)| *c * (k as f32 - unit(combine(2, i as u32))).abs()).collect::<Vec<_>>();
        let two = [0, 1].map(|k| clean_now(&of(part(k), none())));
        for i in 0..n {
            assert!((two[0][i] + two[1][i] - all[i]).map(f32::abs).max_comp() < 1e-4 * all[i].x);
        }
        // Lamps go on, and light has come to the left half: to the right half nothing of it
        // comes from there. Or they go out, and there it is as it was.
        let left = |i: usize| i % W < 12;
        let pick = |of: bool| noisy.iter().enumerate().map(|(i, c)| if left(i) == of { *c } else { V3::ZERO }).collect::<Vec<_>>();
        let on = sieve.clean(&of(pick(true), none()), false, |i| Some(!left(i)));
        assert!((0..n).all(|i| left(i) != (on[i] == V3::ZERO)), "light runs ahead");
        let sieve = Sieve::new(&f, &of(noisy.clone(), edge.clone()), &[vec![0.0; n], vec![0.0; n]], &of(noisy.clone(), none()));
        let out = sieve.clean(&of(pick(false), none()), true, |i| Some(!left(i)));
        assert!((0..n).all(|i| left(i) || out[i] == all[i]), "it goes out too soon");
    }

    /// Light with an edge that few paths have asked for is evened out, and the edge that
    /// runs through it stays between the same pixels. A shadow stays too.
    #[test]
    fn edges_stay_where_they_are() {
        let (f, clean, noisy) = corner();
        let n = W * H;
        let shadow = |i: usize| i / W >= 20;
        let dim = |v: &[V3]| v.iter().enumerate().map(|(i, c)| if shadow(i) { *c * 0.02 } else { *c }).collect::<Vec<_>>();
        let (clean, noisy) = (dim(&clean), dim(&noisy));
        let var: Vec<f32> = clean.iter().map(|c| 3.0 * (0.25 * c.x).powi(2)).collect();
        let none = || vec![V3::ZERO; n];
        let of = |edge: Vec<V3>| -> Moment { [vec![], vec![], vec![], none(), edge, none()] };
        let sieve = Sieve::new(&f, &of(noisy.clone()), &[var.clone(), vec![0.0; n]], &of(none()));
        let has = |i: usize| i % W + i / W < 30;
        let now = sieve.clean(&of(noisy.iter().enumerate().map(|(i, c)| if has(i) { *c } else { V3::ZERO }).collect()), false, |_| Some(false));
        assert!((0..n).all(|i| has(i) != (now[i] == V3::ZERO)), "an edge has moved");
        let off = |a: &[V3], lit: bool| {
            let some: Vec<usize> = (0..n).filter(|i| has(*i) && shadow(*i) != lit && !(18..22).contains(&(i / W))).collect();
            (some.iter().map(|i| (a[*i].x / clean[*i].x - 1.0).powi(2)).sum::<f32>() / some.len() as f32).sqrt()
        };
        // A pixel that shows nothing but a lamp has none of it, neither before it comes nor
        // after, though all around it have some.
        let lamp = 10 * W + 10;
        let holed: Vec<V3> = noisy.iter().enumerate().map(|(i, c)| if i == lamp { V3::ZERO } else { *c }).collect();
        let sieve = Sieve::new(&f, &of(holed.clone()), &[var, vec![0.0; n]], &of(none()));
        for (now, waits) in [(none(), true), (holed, false)] {
            for off in [false, true] {
                let seen = sieve.clean(&of(now.clone()), off, |i| (i != lamp).then_some(waits))[lamp];
                assert!(seen == V3::ZERO, "{seen:?} around a lamp, waiting: {waits}");
            }
        }
        for lit in [true, false] {
            assert!(off(&now, lit) < 0.2 * off(&noisy, lit), "{} after {}, lit: {lit}", off(&now, lit), off(&noisy, lit));
        }
    }

    /// Light that one pixel in three has found, and one in two hundred in heaps, with nothing
    /// to tell those that have not: no dark stains are left, no sparks, and little is lost.
    #[test]
    fn what_few_have_found_is_there_for_all() {
        let (mut f, clean, _) = corner();
        let n = W * H;
        let luck = |i: usize| unit(combine(5, i as u32));
        let found = |i: usize| if luck(i) < 0.005 { 60.0 } else if luck(i) < 0.35 { 1.0 / 0.35 } else { 0.0 };
        let noisy: Vec<V3> = clean.iter().enumerate().map(|(i, c)| *c * found(i)).collect();
        f.lit[0].var = (0..n).map(|i| 3.0 * noisy[i].x.powi(2)).collect();
        let none = || vec![V3::ZERO; n];
        let of = |body: Vec<V3>| -> Moment { [vec![], body, vec![], none(), none(), none()] };
        let sieve = Sieve::new(&f, &of(noisy.clone()), &[vec![0.0; n], vec![0.0; n]], &of(none()));
        let all = sieve.clean(&of(noisy), false, |_| Some(false));
        let [left, right] = [true, false].map(|left| {
            let of: Vec<f32> = (0..n).filter(|i| (i % W < W / 2) == left).map(|i| all[i].x / clean[i].x).collect();
            let mean = of.iter().sum::<f32>() / of.len() as f32;
            (mean, of.iter().map(|v| (v / mean - 1.0).abs()).fold(0.0, f32::max))
        });
        println!("{left:?} {right:?}");
        for (mean, most) in [left, right] {
            assert!((0.8..1.1).contains(&mean) && most < 0.4, "{mean} on average, and up to {most} off that");
        }
    }

    /// A wall ends before another that is lit more brightly, and pixels show a part of both.
    /// They stay between the two as they are, or the outline would be a stair. Those that
    /// have found nothing where others have are no dark dots.
    #[test]
    fn outlines_are_no_stairs() {
        let n = W * H;
        let cover = |i: usize| (W as f32 / 2.0 + (i / W) as f32 * 0.3 - (i % W) as f32).clamp(0.0, 1.0);
        let between = |i: usize, a: f32, b: f32| a * cover(i) + b * (1.0 - cover(i));
        let mut f = Frame::new(W, H);
        for i in 0..n {
            f.guides.normal[i] = V3::new(cover(i), 0.0, 1.0 - cover(i));
            f.guides.depth[i] = between(i, 5.0, 5.6);
            (f.guides.body[i], f.lit[0].met[i]) = (V3::splat(0.5), V3::splat(0.5));
        }
        let clean = |i: usize| between(i, 0.3, 1.0);
        let mixed: Vec<usize> = (0..n).filter(|i| (0.1..0.9).contains(&cover(*i)) && (3..H - 3).contains(&(i / W))).collect();
        let none = || vec![V3::ZERO; n];
        let of = |kind: Kind, light: &[V3]| -> Moment {
            let mut m = [vec![], none(), vec![], none(), none(), none()];
            m[kind as usize] = light.to_vec();
            m
        };
        let sieved = |f: &mut Frame, kind: Kind, light: &[V3], var: Vec<f32>| {
            let noise = if kind == Kind::Body { f.lit[0].var = var; vec![0.0; n] } else { f.lit[0].var = vec![0.0; n]; var };
            Sieve::new(f, &of(kind, light), &[noise, vec![0.0; n]], &of(Kind::Body, &none())).clean(&of(kind, light), false, |_| Some(false))
        };
        for kind in [Kind::Body, Kind::BodyEdge] {
            let light: Vec<V3> = (0..n).map(|i| V3::splat(clean(i) * (1.0 + 0.05 * (2.0 * unit(combine(6, i as u32)) - 1.0)))).collect();
            // What chance and the two sides make of 256 paths.
            let var = (0..n).map(|i| 3.0 * ((0.03 * clean(i)).powi(2) + cover(i) * (1.0 - cover(i)) * 0.49 / 256.0)).collect();
            let out = sieved(&mut f, kind, &light, var);
            let off = mixed.iter().map(|i| (out[*i].x - clean(*i)).abs()).sum::<f32>() / mixed.len() as f32;
            assert!(off < 0.05, "{kind:?}: {off} on average for .7 from side to side");
        }
        let lucky = |i: usize| unit(combine(7, i as u32)) < 0.35;
        let light: Vec<V3> = (0..n).map(|i| V3::splat(if lucky(i) { clean(i) / 0.35 } else { 0.0 })).collect();
        let var = light.iter().map(|c| 3.0 * c.x.powi(2)).collect();
        let out = sieved(&mut f, Kind::Body, &light, var);
        let least = mixed.iter().map(|i| out[*i].x).fold(f32::INFINITY, f32::min);
        assert!(least > 0.2, "{least} where the darker side has .3");
    }
}
