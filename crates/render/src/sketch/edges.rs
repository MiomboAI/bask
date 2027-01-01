//! Edges without steps.
//!
//! A pixel in which one thing ends and another begins shows some of both. What there is
//! at a few more points in it is looked up, and each of these points takes its colour
//! from the pixel next to it that shows the same.

use super::brush::{Brush, Wave};
use super::eye::Eye;
use super::places::Places;
use super::MIDDLE;
use crate::camera::Projection;
use crate::prepare::Prepared;
use em_base::{par, Fx8, V3x8, LANES, V3};
use em_geo::Met;
use std::array::from_fn;

/// Where a pixel is looked up again, from its middle, and what each of these counts.
const AGAIN: [(f32, f32); 4] = [(-0.125, -0.375), (0.375, -0.125), (0.125, 0.375), (-0.375, 0.125)];
const SHARE: f32 = 1.0 / AGAIN.len() as f32;
/// Lines that are gone through together, and pixels side by side in them.
const HIGH: usize = 8;
const WIDE: usize = 32;
/// Where neighbours differ by less than this share nobody sees an edge.
const EVEN: f32 = 0.05;
/// A surface has an edge where its slope changes by more than this from one pixel to
/// the next but one.
const BENT: f32 = 0.6;
/// Points of one thing that are more than so many pixels behind each other lie on
/// different sides of it.
const APART: f32 = 40.0;

/// What a pixel shows: a triangle of an item, and one over how far ahead it is. Below
/// zero stands for what nobody has looked up, because it is one surface all around. Of
/// the numbers half is enough: if two that meet are alike in that, their edge stays hard.
#[derive(Copy, Clone)]
pub struct Seen {
    item: u16,
    tri: u16,
    pub near: f32,
}

impl Seen {
    pub const UNKNOWN: Seen = Seen { item: 0, tri: 0, near: -1.0 };

    /// What eight rays have met that far ahead.
    pub fn eight(met: &Met, near: Fx8) -> [Seen; LANES] {
        let (item, tri, near) = (met.item.to_array(), met.tri.to_array(), near.to_array());
        from_fn(|l| Seen { item: item[l] as u16, tri: tri[l] as u16, near: near[l] })
    }

    /// Is it part of the same thing, as far as is known?
    pub fn is_same(&self, other: &Seen) -> bool {
        self.item == other.item && self.near >= 0.0 && other.near >= 0.0
    }
}

/// A picture as it has been drawn, a pixel at a time.
pub struct Drawn<'a> {
    pub r: &'a Prepared<'a>,
    pub eye: &'a Eye<'a>,
    pub places: &'a Places,
    pub to: &'a Projection,
    pub w: usize,
    pub px: &'a [V3],
    /// What panes mirror, if that is kept apart.
    pub over: &'a [V3],
    pub keep_over: bool,
    pub seen: &'a [Seen],
}

/// A pixel, its colour, and what a pane before it mirrors.
type Edge = (u32, V3, V3);

impl Drawn<'_> {
    /// Pixels that show an edge, and the colours that they get.
    pub fn edges(&self) -> Vec<Vec<Edge>> {
        let n = self.seen.len().div_ceil(self.w * HIGH);
        if self.seen.len() < 16_384 || par::threads() <= 1 {
            (0..n).map(|k| self.band(k * HIGH)).collect()
        } else {
            par::map(n, |k| self.band(k * HIGH))
        }
    }

    fn band(&self, top: usize) -> Vec<Edge> {
        let lines = top..(top + HIGH).min(self.seen.len() / self.w);
        let (mut at, mut told, mut wave): (Vec<u32>, Vec<[V3; 2]>, _) = (vec![], vec![], Wave::default());
        for x in (0..self.w).step_by(WIDE) {
            let first = at.len();
            for y in lines.clone() {
                let line = y * self.w;
                at.extend((line + x..line + (x + WIDE).min(self.w)).filter(|i| self.is_edge(*i)).map(|i| i as u32));
            }
            told.resize(at.len(), [V3::ZERO; 2]);
            let mut from = first;
            while from < at.len() {
                let (some, told) = (&at[from..], &mut told[from..]);
                from += match some.len() {
                    0..=8 => self.look::<4>(from, some, told, &mut wave),
                    9..=16 => self.look::<8>(from, some, told, &mut wave),
                    _ => self.look::<16>(from, some, told, &mut wave),
                };
            }
        }
        let mut brush = Brush::new(self.r, self.eye, self.places, self.to);
        brush.keep_over = self.keep_over;
        let mut drawn: Vec<V3> = told.iter().map(|t| t[0]).collect();
        if !self.over.is_empty() {
            brush.over = told.iter().map(|t| t[1]).collect();
        }
        brush.follow(wave, 0, &mut drawn, |k| self.pixel(at[k as usize]));
        let over = brush.over.into_iter().chain(std::iter::repeat(V3::ZERO));
        at.into_iter().zip(drawn).zip(over).map(|((i, c), over)| (i, c, over)).collect()
    }

    /// Look up some of the pixels `at`, of which the first has the number `first`, by `N`
    /// times eight rays. What is known of their colour is `told`, the rest goes into the
    /// `wave`. Tells how many that were.
    fn look<const N: usize>(&self, first: usize, at: &[u32], told: &mut [[V3; 2]], wave: &mut Wave) -> usize {
        let count = (N / AGAIN.len() * LANES).min(at.len());
        let number = |k: usize, l: usize| k / AGAIN.len() * LANES + l;
        let d: [V3x8; N] = from_fn(|k| {
            let middle: [(usize, usize); LANES] = from_fn(|l| self.pixel(at[number(k, l).min(count - 1)]));
            let (dx, dy) = AGAIN[k % AGAIN.len()];
            self.eye.ways(Fx8::from_array(middle.map(|p| p.0 as f32 + 0.5 + dx)), Fx8::from_array(middle.map(|p| p.1 as f32 + 0.5 + dy)))
        });
        let (met, _) = self.r.view.fan(&self.r.matter.world, self.eye.at, &d, None, MIDDLE);
        for (k, (met, d)) in met.iter().zip(&d).enumerate() {
            let near = met.some().select((met.t * d.dot(V3x8::splat(self.eye.ahead))).recip(), Fx8::zero());
            let (seen, hits) = (Seen::eight(met, near), met.hits());
            for l in (0..LANES).filter(|l| number(k, *l) < count) {
                let of = number(k, l);
                match self.like(self.pixel(at[of]), AGAIN[k % AGAIN.len()], &seen[l]) {
                    Some(i) => {
                        told[of][0] += self.px[i] * SHARE;
                        told[of][1] += self.over.get(i).map_or(V3::ZERO, |c| *c * SHARE);
                    }
                    None => wave.push_met((first + of) as u32, V3::splat(SHARE), self.eye.at, d.lane(l), hits[l]),
                }
            }
        }
        count
    }

    fn pixel(&self, i: u32) -> (usize, usize) {
        (i as usize % self.w, i as usize / self.w)
    }

    /// Does pixel `i` lie next to something else, or on an edge of what it shows?
    fn is_edge(&self, i: usize) -> bool {
        let (own, x, count) = (self.seen[i], i % self.w, self.seen.len());
        if own.near < 0.0 {
            return false;
        }
        let ends = [(x > 0 && x + 1 < self.w, 1), (i >= self.w && i + self.w < count, self.w)];
        ends.into_iter().filter(|e| e.0).any(|(_, step)| {
            let (a, b) = (self.seen[i - step], self.seen[i + step]);
            let other = |s: &Seen| s.near >= 0.0 && s.item != own.item;
            let both = a.near >= 0.0 && b.near >= 0.0;
            let edge = other(&a) || other(&b) || both && (a.near + b.near - 2.0 * own.near).abs() > BENT * 2.0 * self.eye.spread * own.near;
            edge && [i - step, i + step].into_iter().any(|k| {
                let (a, b) = (self.px[i], self.px[k]);
                (a - b).map(f32::abs).max_comp() > EVEN * (a + b).max_comp()
            })
        })
    }

    /// The pixel that has the colour of what is seen at a point `from` the middle of one, if
    /// that or one around it shows it too.
    fn like(&self, (x, y): (usize, usize), from: (f32, f32), what: &Seen) -> Option<usize> {
        let h = self.seen.len() / self.w;
        let mut best = (f32::INFINITY, None);
        for (j, i) in (0..3).flat_map(|j| (0..3).map(move |i| (j, i))) {
            if x + i == 0 || x + i > self.w || y + j == 0 || y + j > h {
                continue;
            }
            let at = (y + j - 1) * self.w + x + i - 1;
            let seen = &self.seen[at];
            if !what.is_same(seen) {
                continue;
            }
            let behind = (seen.near - what.near).abs() / (what.near * 2.0 * self.eye.spread).max(1e-20);
            if behind > APART {
                continue;
            }
            let (dx, dy) = (i as f32 - 1.0 - from.0, j as f32 - 1.0 - from.1);
            let other = if seen.tri == what.tri { 0.0 } else { 1.0 };
            let cost = dx * dx + dy * dy + other + 0.25 * behind;
            if cost < best.0 {
                best = (cost, Some(at));
            }
        }
        best.1
    }
}
