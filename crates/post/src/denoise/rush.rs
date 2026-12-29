//! Cleans what rushes by.
//!
//! No other frame shows the same smear. But along its way nothing in it is
//! finer than the way is long: neither how much of a pixel it covers nor what
//! it looks like there. So a mean over a part of the way takes the place of
//! every pixel. It goes by places where something else is in front, and does not
//! spread over that.
//!
//! What such a thing looks like is cleaned as if it covered all of the picture:
//! where it is not, its colours go on. So the light on it is told from its
//! reflectance as in any picture, and knows nothing of outlines. How much of a
//! pixel it covers comes in at the end.

use super::focus;
use super::merge::alone;
use super::nlm;
use super::plane::{self, Plane};
use super::plate::Plate;
use super::signal::Signal;
use em_base::V3;
use em_render::{Cut, Frame, Overlay};

/// How far a mean reaches to each side, as a share of the way. It is taken
/// twice.
const SHARE: f32 = 0.06;
/// How far around a pixel others tell which way things go there, pixels.
const NEAR: isize = 3;
/// Shares of a pixel below this are none.
const NONE: f32 = 1e-3;

/// What lies over the pixels of a frame, things that rush by included; empty
/// if that is nothing.
pub fn lay(f: &Frame) -> Vec<Overlay> {
    let mut all = f.overlay.clone();
    if !f.rush.is_empty() {
        all.resize(f.w * f.h, Overlay::NOTHING);
    }
    for cut in &f.rush {
        for (row, lines) in clean(cut).chunks(cut.frame.w).enumerate() {
            let line = &mut all[(cut.at[1] + row) * f.w + cut.at[0]..];
            line.iter_mut().zip(lines).for_each(|(o, c)| *o = o.on(c));
        }
    }
    all
}

/// The pixels of a cut as if endless samples had been taken.
fn clean(cut: &Cut) -> Vec<Overlay> {
    let f = filled(&cut.frame);
    let ways = Ways::new(cut);
    let met = ways.mean(&ways.mean(&Plane::from_fn(f.w, f.h, |i| cut.told[i].met)));
    // Colours count by how much there is of them.
    let share = ways.mean(&met);
    let along = |c: &Plane| ways.mean(&c.with(&met, |c, m| c * m)).with(&share, |s, m| s / m.max(1e-6));
    let plate = Plate::laid(&f);
    let blur = plate.blur.clone();
    let merged = alone(plate);
    let guides: Vec<Signal> = nlm::filter(&merged.guides, 0.8, 2).into_iter().map(|s| Signal { c: s.c.iter().map(along).collect(), ..s }).collect();
    let light = super::light(merged, &guides, &blur, None);
    let light = plane::colour(f.w, f.h, |i| light[i]).map(|c| along(&c));
    let met = focus::soften(plane::all(f.w, f.h, |i| V3::splat(met.pixel(i))), &focus::nearby(&blur));
    plane::all(f.w, f.h, |i| {
        let met = met[i].x.clamp(0.0, 1.0);
        Overlay { light: plane::pixel(&light, i).max(V3::ZERO) * met, left: 1.0 - met }
    })
}

/// The same with the colours of what is nearby in pixels where no sample has
/// met anything.
fn filled(f: &Frame) -> Frame {
    let mut f = f.clone();
    let there: Vec<bool> = f.air.light.count.iter().map(|n| *n > 0).collect();
    let around = |p: Plane| {
        let near = p.blur(1);
        let far = near.blur(NEAR).blur(NEAR);
        near.with(&far, |a, b| a + 1e-3 * b)
    };
    let (w, h) = (f.w, f.h);
    let all = around(Plane::from_fn(w, h, |i| there[i] as u32 as f32));
    let fill = |c: &mut [V3]| {
        let sums = plane::colour(w, h, |i| if there[i] { c[i] } else { V3::ZERO }).map(around);
        c.iter_mut().enumerate().filter(|(i, _)| !there[*i]).for_each(|(i, c)| *c = plane::pixel(&sums, i) / all.pixel(i).max(1e-9));
    };
    let g = &mut f.guides;
    let mut depth: Vec<V3> = g.depth.iter().map(|d| V3::splat(*d)).collect();
    [&mut g.body, &mut g.gloss, &mut g.normal, &mut depth, &mut f.air.light.mean, &mut f.shine.light.mean].into_iter().for_each(|c| fill(c));
    g.depth = depth.iter().map(|d| d.x).collect();
    f
}

/// Which way things go, for every pixel of a cut.
struct Ways {
    w: usize,
    h: usize,
    /// A step of one pixel along it, and how many of these a mean reaches.
    steps: Vec<([f32; 2], f32)>,
    /// Share of a pixel in which nothing else is in front.
    open: Plane,
}

impl Ways {
    fn new(cut: &Cut) -> Ways {
        let (w, h, told) = (cut.frame.w, cut.frame.h, &cut.told);
        let met = Plane::from_fn(w, h, |i| told[i].met);
        let ways = [0, 1].map(|k| Plane::from_fn(w, h, |i| told[i].way[k]));
        // Those around tell it where few samples have met something, and those
        // further away where none has.
        let around = |p: &Plane| {
            let near = p.blur(NEAR);
            let far = near.blur(NEAR).blur(NEAR);
            near.with(&far, |a, b| a + 1e-3 * b)
        };
        let (met, ways) = (around(&met), ways.each_ref().map(around));
        let step = |i: usize| {
            let n = met.pixel(i).max(1e-9);
            let way = [ways[0].pixel(i) / n, ways[1].pixel(i) / n];
            let long = way[0].hypot(way[1]).max(1e-6);
            (way.map(|v| v / long), long * SHARE)
        };
        // Where nobody has looked, it is as it is beside.
        let looked = Plane::from_fn(w, h, |i| told[i].looks.min(1.0));
        let hid = around(&Plane::from_fn(w, h, |i| told[i].hid)).with(&around(&looked), |a, n| a / n.max(1e-9));
        let open = Plane::from_fn(w, h, |i| 1.0 - if looked.pixel(i) > 0.0 { told[i].hid } else { hid.pixel(i) });
        Ways { w, h, steps: plane::all(w, h, step), open }
    }

    /// Mean along the way around every pixel.
    fn mean(&self, p: &Plane) -> Plane {
        Plane::from_fn(self.w, self.h, |i| self.at(p, i % self.w, i / self.w))
    }

    fn at(&self, p: &Plane, x: usize, y: usize) -> f32 {
        let ([dx, dy], reach) = self.steps[y * self.w + x];
        let own = self.open.at(x as isize, y as isize);
        if own < NONE {
            return 0.0;
        }
        let (mut sum, mut all) = (p.at(x as isize, y as isize), own);
        for k in 1..reach.ceil() as usize {
            let far = k as f32;
            let share = (1.0 - (far / reach).powi(2)).max(0.0).powi(2);
            for far in [far, -far] {
                let (x, y) = (x as f32 + dx * far, y as f32 + dy * far);
                sum += share * between(p, x, y);
                all += share * between(&self.open, x, y);
            }
        }
        sum / all * own
    }
}

/// The value between the four pixels around a place; those of the border go on
/// outside.
fn between(p: &Plane, x: f32, y: f32) -> f32 {
    let (x, y) = (x.clamp(0.0, (p.w - 1) as f32), y.clamp(0.0, (p.h - 1) as f32));
    let (left, up) = (x.floor(), y.floor());
    let (u, v) = (x - left, y - up);
    let (left, up) = (left as isize, up as isize);
    let row = |y: isize| p.at(left, y) * (1.0 - u) + p.at(left + 1, y) * u;
    row(up) * (1.0 - v) + row(up + 1) * v
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;
    use em_render::{Squares, Told};

    const W: usize = 120;
    const H: usize = 48;
    /// How far things get, how long they are, and how many samples a pixel has.
    const WAY: f32 = 50.0;
    const LONG: f32 = 20.0;
    const LOOKS: usize = 16;
    /// What they reflect of an even light.
    const PALE: f32 = 0.6;

    /// How much of the time a thing covers the place `x` that starts at 20 and
    /// ends at `WAY` further on.
    fn there(x: f32) -> f32 {
        let (from, to) = ((x - 20.0 - LONG) / WAY, (x - 20.0) / WAY);
        (to.min(1.0) - from.max(0.0)).max(0.0)
    }

    /// A pale board that flies to the right between the rows 12 and 36, behind
    /// a post that hides it from the column `post` on, ten pixels wide.
    fn cut(post: usize) -> Cut {
        let mut frame = Frame { squares: Squares::new(W, H, 1), ..Frame::new(W, H) };
        let mut told = vec![Told::default(); W * H];
        let mut rng = Rng::new(5);
        for i in 0..W * H {
            let (x, y) = (i % W, i / W);
            let hidden = (post..post + 10).contains(&x);
            let on = |t: f32| (12..36).contains(&y) && (0.0..LONG).contains(&(x as f32 + 0.5 - 20.0 - WAY * t)) && !hidden;
            let met: Vec<bool> = (0..LOOKS).map(|_| on(rng.f())).collect();
            let count = |some: &[bool]| some.iter().filter(|m| **m).count() as u32;
            let (all, lit) = (count(&met), count(&met[..LOOKS / 2]));
            let share = all as f32 / LOOKS as f32;
            told[i] = Told { met: share, hid: hidden as u32 as f32, way: [WAY * share, 0.0], looks: LOOKS as f32 };
            let pale = |n: u32| V3::splat(if n > 0 { PALE } else { 0.0 });
            frame.air.light.count[i] = all;
            frame.guides.body[i] = pale(all);
            frame.lit[0].light.count[i] = lit;
            frame.lit[0].light.mean[i] = pale(lit);
            frame.lit[0].light.peak[0][i] = pale(lit);
            frame.lit[0].met[i] = pale(lit);
        }
        Cut { at: [0, 0], frame, told }
    }

    /// How far pixels in the middle rows are off, root mean square: how much
    /// they show of what lies behind, and what light they add.
    fn off(what: impl Fn(usize) -> Overlay) -> [f32; 2] {
        let pixels = 16 * W..32 * W;
        let mean = |f: &dyn Fn(usize) -> f32| (pixels.clone().map(|i| f(i).powi(2)).sum::<f32>() / pixels.len() as f32).sqrt();
        let covered = |i: usize| there((i % W) as f32 + 0.5);
        [mean(&|i| 1.0 - what(i).left - covered(i)), mean(&|i| what(i).light.y - PALE * covered(i))]
    }

    #[test]
    fn a_smear_loses_its_noise_and_keeps_its_shape() {
        let cut = cut(W);
        let clean = clean(&cut);
        let (before, after) = (off(|i| cut.raw(i % W, i / W)), off(|i| clean[i]));
        assert!(before.iter().all(|b| *b > 0.04), "hardly any noise: {before:?}");
        assert!(after.iter().zip(&before).all(|(a, b)| *a < 0.5 * b), "{after:?}, {before:?} before");
        // Its sides stay hard.
        let row = |y: usize| (60..80).map(|x| 1.0 - clean[y * W + x].left).sum::<f32>() / 20.0;
        assert!(row(12) > 0.8 * row(20) && row(11) < 0.05 * row(20), "outside {}, first row {}, inside {}", row(11), row(12), row(20));
    }

    /// Behind a post there is nothing of it, and beside the post no less than
    /// anywhere.
    #[test]
    fn what_is_in_front_stays_clear() {
        let clean = clean(&cut(60));
        let on: Vec<f32> = (0..H).map(|y| 1.0 - clean[y * W + 65].left).collect();
        assert!(on.iter().all(|c| *c < 1e-3), "the post is smeared over: {on:?}");
        for x in [58, 59, 70, 71] {
            let covered = (13..35).map(|y| 1.0 - clean[y * W + x].left).sum::<f32>() / 22.0;
            let right = there(x as f32 + 0.5);
            assert!((covered - right).abs() < 0.04, "column {x} is covered by {covered} instead of {right}");
        }
    }
}
