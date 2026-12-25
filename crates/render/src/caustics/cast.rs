//! How many beams to send where: every window starts with coarse tiles, and
//! each tile is divided until its beams land no wider apart than the light's
//! own blur, or than the picture can show.

use super::aim::Window;
use super::follow::{follow, Landing};
use crate::matter::Sight;
use crate::prepare::Prepared;
use em_base::{hash, par, V3};
use em_field::Machine;
use std::ops::Range;

/// Tiles along the longer side of a window.
const TILES: (f32, f32) = (4.0, 28.0);
/// Pixels per tile where the limits above allow.
const TILE: f32 = 10.0;
/// Most cells along the side of a tile.
const FINEST: f32 = 32.0;
/// Widest distance between beams relative to what blurs them.
const GAP: f32 = 0.6;
/// Beams followed together.
const BATCH: u32 = 256;

/// A window in front of a body, the light that shines through it, and how
/// finely its tiles are divided.
pub struct Cast {
    window: Window,
    light: u32,
    item: u32,
    tiles: [usize; 2],
    /// Cells along the side of each tile.
    fine: Vec<u32>,
}

impl Cast {
    /// `px` is the size of a pixel at the body, cm.
    pub fn new(window: Window, light: u32, item: u32, px: f32) -> Cast {
        let long = window.size[0].max(window.size[1]);
        let side = long / (long / (px * TILE)).clamp(TILES.0, TILES.1);
        let tiles = window.size.map(|s| (s / side).ceil().max(1.0) as usize);
        Cast { window, light, item, tiles, fine: vec![1; tiles[0] * tiles[1]] }
    }

    pub fn cells(&self) -> u64 {
        self.fine.iter().map(|&m| (m * m) as u64).sum()
    }

    /// Divide tiles by what their first beams showed. `blur` is the smallest
    /// detail that matters where a beam landed.
    pub fn refine(&mut self, landed: &[Landing], blur: impl Fn(V3) -> f32) {
        let mut need = vec![(0.0f32, 0.0f32); self.fine.len()];
        for Landing { beam: b, .. } in landed {
            let (n, w) = &mut need[b.tile as usize];
            let power = b.power.luma();
            *n += power * b.gap(blur(b.o)) / GAP;
            *w += power;
        }
        let need: Vec<f32> = need.iter().map(|(n, w)| n / w.max(1e-30)).collect();
        // An edge of the pattern may hide in the tile next to a lit one.
        let [nu, nv] = self.tiles;
        for (i, m) in self.fine.iter_mut().enumerate() {
            let (x, y) = (i % nu, i / nu);
            let near = (y.max(1) - 1..=(y + 1).min(nv - 1)).flat_map(|y| (x.max(1) - 1..=(x + 1).min(nu - 1)).map(move |x| y * nu + x));
            *m = near.map(|k| need[k]).fold(1.0, f32::max).ceil().min(FINEST) as u32;
        }
    }

    /// Divide every tile `k` times as finely.
    pub fn scale(&mut self, k: f32) {
        self.fine.iter_mut().for_each(|m| *m = (*m as f32 * k).round().max(1.0) as u32);
    }

    /// Send the beams of some tiles.
    fn send(&self, r: &Prepared, tiles: Range<usize>, key: u32, at: [f32; 2]) -> Vec<Landing> {
        let (w, h) = (1.0 / self.tiles[0] as f32, 1.0 / self.tiles[1] as f32);
        let mut beams = vec![];
        for t in tiles {
            let m = self.fine[t];
            let (x, y, k) = ((t % self.tiles[0]) as f32, (t / self.tiles[0]) as f32, 1.0 / m as f32);
            for c in 0..m * m {
                let (i, j) = ((c % m) as f32 + at[0], (c / m) as f32 + at[1]);
                if let Some(mut b) = self.window.beam((x + i * k) * w, (y + j * k) * h, k * w, k * h) {
                    b.tile = t as u32;
                    b.key = hash::combine(hash::combine(key, t as u32), c);
                    b.s = hash::unit(hash::combine(b.key, 0x5eed));
                    beams.push(b);
                }
            }
        }
        // Beams from the sun start at the body: from outside of a landscape a
        // drop of water could not be aimed at.
        let mut ways: Vec<Sight> = beams.iter().filter_map(|b| self.window.to_sun(b)).collect();
        r.dim(&mut Machine::default(), &mut ways.iter_mut().collect::<Vec<_>>());
        beams.iter_mut().zip(&ways).for_each(|(b, way)| b.power = b.power * way.left);
        let beams = beams.into_iter().filter(|b| b.power != V3::ZERO).map(|b| (b, b.power.luma()));
        follow(r, beams.collect(), r.lights.goal(self.light), self.item)
    }
}

/// Send every beam of `casts` and return where they landed, by cast. Beams run
/// through the middle of their cells so that the lattice rests from frame to
/// frame, unless a `seed` moves it.
pub fn send(r: &Prepared, casts: &[Cast], seed: Option<u32>) -> Vec<Vec<Landing>> {
    let mut jobs: Vec<(usize, Range<usize>)> = vec![];
    for (k, c) in casts.iter().enumerate() {
        let (mut start, mut n) = (0, 0);
        for (t, m) in c.fine.iter().enumerate() {
            n += m * m;
            if n >= BATCH || t + 1 == c.fine.len() {
                jobs.push((k, start..t + 1));
                (start, n) = (t + 1, 0);
            }
        }
    }
    let landed = par::map(jobs.len(), |i| {
        let (k, tiles) = &jobs[i];
        let key = hash::combine(seed.unwrap_or(0) ^ 0xca57, *k as u32);
        let at = seed.map_or([0.5; 2], |_| [1, 2].map(|i| hash::unit(hash::combine(key, i))));
        casts[*k].send(r, tiles.clone(), key, at)
    });
    let mut out: Vec<Vec<Landing>> = casts.iter().map(|_| vec![]).collect();
    jobs.iter().zip(landed).for_each(|((k, _), l)| out[*k].extend(l));
    out
}
