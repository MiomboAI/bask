//! `fall`: things that sink through the air on all sides, snow, leaves, rain.
//!
//! The air carries a few lattices with one thing in each cell. A lattice sinks
//! as a whole, each at its own pace, and what it holds repeats after some
//! metres: far away whole blocks of cells are drawn at once, while near the
//! lens everything swings and tumbles by itself. Where a thing is depends on
//! the clock alone, so any frame can be made without the ones before.

use super::{Conditions, Soil, Thing, Viewpoint, Vista};
use crate::args::Want;
use crate::ast::{Cmd, Span};
use crate::build::{fuse, Builder, Names};
use crate::error::{err, Result};
use crate::group::{Group, Piece};
use crate::place::Place;
use crate::shape::alone;
use crate::sizes::told;
use em_base::hash::{combine64, Rng};
use em_base::{v3, Xf, V3};
use em_field::Program;
use std::f32::consts::TAU;
use std::rc::Rc;

/// Cells after which a lattice repeats, and along the side of a small block.
const PERIOD: i32 = 16;
const BLOCK: i32 = 4;
/// What falls is not all alike: enough kinds that for many small ones there
/// may be a few large ones.
const PACES: [f32; 3] = [0.82, 1.0, 1.22];
const KINDS: u64 = 24;
/// Things that come in blocks have at most so many triangles each.
const LIGHT: f32 = 100.0;
/// Things smaller than this throw no shadow, cm.
const CRUMB: f32 = 1.0;
/// Pixels a thing covers where it stops to move by itself and to be drawn.
const ALONE: f32 = 1.5;
const LEAST: f32 = 0.6;
/// The same as multiples of the distance between neighbours.
const OWN: f32 = 26.0;
const REACH: f32 = 90.0;
/// What glows is there on all sides of the camera up to this share of the way that it is
/// seen: glass, water and mirrors show it.
const AROUND: f32 = 0.35;
/// Things and blocks of them in the air at most.
const MOST: usize = 500_000;

/// A recorded `fall` statement.
pub struct Falling {
    thing: Thing,
    /// Mean distance between neighbours, cm.
    every: f32,
    /// How fast it sinks, cm/s, how far it swings to the sides, cm, and how
    /// often it turns over in a second.
    speed: f32,
    flutter: f32,
    spin: f32,
    /// Share of the places that are taken, over `p`.
    keep: Option<Program>,
    far: Option<f32>,
}

/// What falls during one shot, ready to be put in its places.
pub struct Flock {
    kinds: Vec<Rc<Group>>,
    /// Blocks of `BLOCK` cells, and all cells of a period; none if heavy.
    blocks: Vec<Rc<Group>>,
    size: f32,
    /// Distances up to which things move by themselves and are seen at all.
    alone: f32,
    far: f32,
    /// Distance up to which they are also where the camera does not look.
    around: f32,
}

/// The one thing in a cell.
struct Dweller {
    kind: usize,
    /// Place in the cell, 0 to 1.
    at: V3,
    axis: V3,
    turn: f32,
    size: f32,
    phase: f32,
}

impl Dweller {
    fn of(seed: u64, cell: [i32; 3]) -> Dweller {
        let key = cell.iter().fold(seed, |k, c| combine64(k, c.rem_euclid(PERIOD) as u64));
        let mut r = Rng::new((key ^ key >> 32) as u32);
        let axis = v3(r.gauss(), r.gauss(), r.gauss()).norm();
        Dweller {
            kind: (r.f() * KINDS as f32) as usize % KINDS as usize,
            at: v3(r.f(), r.f(), r.f()),
            axis,
            turn: r.f() * TAU,
            size: r.range(0.7, 1.15),
            phase: r.f(),
        }
    }
}

/// One lattice on its way.
struct Stream {
    seed: u64,
    cell: f32,
    /// Turns the lattice, so that where it repeats does not show.
    frame: Xf,
    /// Velocity of the whole, cm/s.
    v: V3,
    gust: f32,
}

impl Stream {
    /// How far the lattice has come after `t` seconds.
    fn way(&self, t: f32) -> V3 {
        // Air pushes along unevenly.
        self.v * t + v3(self.v.x, 0.0, self.v.z) * (0.45 * (0.9 * t + self.gust).sin())
    }

    /// Corner `c` of a cell after `t` seconds.
    fn corner(&self, c: [i32; 3], t: f32) -> V3 {
        self.way(t) + self.frame.vector(v3(c[0] as f32, c[1] as f32, c[2] as f32) * self.cell)
    }
}

impl Falling {
    /// How `d` is turned after `t` seconds.
    fn pose(&self, d: &Dweller, t: f32) -> Xf {
        let turn = if self.spin > 0.0 {
            Xf::rotate(d.axis, d.turn + TAU * self.spin * (0.6 + 0.8 * d.phase) * t)
        } else {
            Xf::rotate(V3::Y, d.turn)
        };
        turn * Xf::scale(V3::splat(d.size))
    }

    /// How far `d` swings away from its straight way.
    fn swing(&self, d: &Dweller, t: f32) -> V3 {
        if self.flutter <= 0.0 {
            return V3::ZERO;
        }
        let a = 0.6 * self.speed.abs() / self.flutter * (0.8 + 0.5 * d.phase) * t + TAU * d.phase;
        let (x, z) = (d.turn.cos(), d.turn.sin());
        (v3(x, 0.0, z) * a.sin() + v3(-z, 0.0, x) * (0.6 * (0.71 * a + 9.0 * d.phase).sin()) + V3::Y * (0.22 * (2.0 * a).cos())) * self.flutter
    }
}

impl Builder<'_> {
    /// `fall NAME [settings of it] every 14 speed 100`.
    pub(super) fn fall(&mut self, c: &Cmd, at: Span, names: &Names) -> Result<(Falling, Place)> {
        let own = [
            ("every", Want::Named),
            ("speed", Want::Named),
            ("flutter", Want::Named),
            ("spin", Want::Named),
            ("where", Want::Field),
            ("to", Want::Named),
        ];
        let (thing, got) = self.thing(c, &own, at, names)?;
        let num = |n: &str| got.vals.get(n).and_then(|v| v.num());
        let Some(every) = num("every").filter(|v| *v > 0.0) else { return err(at, "fall needs a distance between neighbours: every 15") };
        let keep = match got.fields.get("where") {
            Some((e, span)) => Some(self.field(e, *span, 1..=1)?),
            None => None,
        };
        let speed = num("speed").unwrap_or(100.0);
        let falling = Falling {
            thing,
            every,
            speed,
            flutter: num("flutter").unwrap_or(0.09 * speed.abs()),
            spin: num("spin").unwrap_or(0.4),
            keep,
            far: num("to"),
        };
        Ok((falling, got.place))
    }

    /// Make what falls ready for a shot.
    fn flock(&mut self, f: &Falling, seed: u64, view: &Viewpoint) -> Result<Flock> {
        let kinds = (0..KINDS).map(|k| self.specimen(&f.thing, seed, &[], k)).collect::<Result<Vec<_>>>()?;
        let mean = |x: &dyn Fn(&Group) -> f32| kinds.iter().map(|g| x(g)).sum::<f32>() / KINDS as f32;
        let size = mean(&|g| g.bounds().size().max_comp());
        let tris = mean(&|g| g.pieces.iter().map(|p| p.shape.mesh.tri.len() as f32).sum());
        if f.every < size {
            return err(f.thing.at, format!("{} is {} cm wide: closer than that they would fall in each other (every {})", f.thing.name(), told(size), told(2.0 * size)));
        }
        let far = f.far.unwrap_or((size / (LEAST * view.pixel)).min(REACH * f.every));
        // The camera looks at each crumb by itself.
        let alone = if size < CRUMB { far } else { (size / (ALONE * view.pixel)).min(OWN * f.every).min(far) };
        let glows = kinds.iter().flat_map(|g| &g.pieces).any(|p| p.mats.iter().any(|m| m.mat.emits()));
        let around = if glows { AROUND * far } else { 0.0 };
        let mut flock = Flock { kinds, blocks: vec![], size, alone, far, around };
        if tris < LIGHT && alone < far {
            let side = PERIOD / BLOCK;
            let small = |b: i32| [b % side, b / side % side, b / side / side].map(|k| k * BLOCK);
            flock.blocks = (0..side.pow(3)).map(|b| Rc::new(f.block(&flock, seed, small(b), BLOCK))).collect();
            flock.blocks.push(Rc::new(f.block(&flock, seed, [0; 3], PERIOD)));
        }
        Ok(flock)
    }

    pub(super) fn raise_falling(&mut self, f: &Falling, v: &Vista, soil: &Soil, now: &Conditions, out: &mut Group) -> Result<()> {
        // Both ends of an exposure have to agree on what is there: that is
        // decided for the moment in which the shutter closes.
        let (t, close) = (self.env.clock.t, self.env.clock.t + now.exposure.unwrap_or(0.0));
        let flock = match self.cache.flocks.get(&v.id) {
            Some(k) => k.clone(),
            None => {
                let k = Rc::new(self.flock(f, v.id, now.view)?);
                self.cache.flocks.insert(v.id, k.clone());
                k
            }
        };
        for (k, pace) in PACES.iter().enumerate() {
            let v0 = (now.wind.drift(f.speed) - V3::Y * f.speed) * *pace;
            let frame = Xf::rotate(V3::Y, 2.1 * k as f32);
            let cell = f.every * (PACES.len() as f32).cbrt();
            let stream = Stream { seed: combine64(v.id, k as u64), cell, frame, v: v0, gust: 2.0 * k as f32 };
            if !f.place(&flock, &stream, v.id, soil, now.view, (t, close), out) {
                let nearer = f.far.map_or(String::new(), |far| format!(", or less far (to {})", told(0.5 * far.min(REACH * f.every))));
                return err(f.thing.at, format!("too many of {} in the air: let them fall farther apart (every {}){nearer}", f.thing.name(), told(2.0 * f.every)));
            }
        }
        Ok(())
    }
}

impl Falling {
    /// All that `n` cells along each side hold, from cell `from` on.
    fn block(&self, flock: &Flock, seed: u64, from: [i32; 3], n: i32) -> Group {
        let cell = self.every * (PACES.len() as f32).cbrt();
        let mut g = Group::default();
        for i in 0..n * n * n {
            let c = [i % n, i / n % n, i / n / n];
            let d = Dweller::of(seed, [0, 1, 2].map(|k| from[k] + c[k]));
            let mut one = (*flock.kinds[d.kind]).clone();
            one.transform(&(Xf::translate((v3(c[0] as f32, c[1] as f32, c[2] as f32) + d.at) * cell) * self.pose(&d, 0.0)));
            g.append(&one, i as u64);
        }
        fuse(g, combine64(seed, n as u64), alone)
    }

    /// Put one lattice in the air at time `t`, all of it that can be seen
    /// when the shutter closes. Whether that is no more than can be held.
    fn place(&self, flock: &Flock, s: &Stream, seed: u64, soil: &Soil, view: &Viewpoint, (t, close): (f32, f32), out: &mut Group) -> bool {
        let put = |out: &mut Group, g: &Group, xf: Xf, id: u64| {
            for p in &g.pieces {
                out.pieces.push(Piece { xf: xf * p.xf, id: combine64(id, p.id), no_shadow: p.no_shadow || flock.size < CRUMB, ..p.clone() });
            }
        };
        let share = |p: &[V3]| self.keep.as_ref().map_or(vec![1.0; p.len()], |f| f.eval_points(p, close));
        let is_shown = |p: V3, r: f32| view.distance(p) - r < flock.around || view.sees(p, r);
        // Everything around the ways of the lens, in periods of the lattice.
        let local = |p: V3| s.frame.inverse().vector(p - s.way(close)) / (s.cell * PERIOD as f32);
        let reach = flock.far / (s.cell * PERIOD as f32);
        let lo = view.eyes().map(local).fold(V3::splat(f32::INFINITY), V3::min) - V3::splat(reach);
        let hi = view.eyes().map(local).fold(V3::splat(f32::NEG_INFINITY), V3::max) + V3::splat(reach);
        let range = |a: f32, b: f32| a.floor() as i32..=b.floor() as i32;
        let across = (hi - lo).map(|n| n + 1.0);
        if across.x * across.y * across.z > MOST as f32 {
            return false;
        }
        let mut stack = vec![];
        for x in range(lo.x, hi.x) {
            for y in range(lo.y, hi.y) {
                stack.extend(range(lo.z, hi.z).map(|z| ([x, y, z].map(|k| k * PERIOD), PERIOD, f32::NEG_INFINITY)));
            }
        }
        while let Some((c, n, mut floor)) = stack.pop().filter(|_| out.pieces.len() <= MOST) {
            let id = c.iter().fold(combine64(s.seed, n as u64), |k, &c| combine64(k, c as u32 as u64));
            if n == 1 {
                let d = Dweller::of(seed, c);
                let at = |t: f32| s.corner(c, t) + s.frame.vector(d.at * s.cell);
                let p = at(close);
                let far = view.distance(p);
                let chance = (id >> 40) as f32 / (1u64 << 24) as f32;
                let fade = (2.0 - 2.0 * far / flock.far).min(1.0);
                if p.y < floor || !is_shown(p, flock.size + self.flutter) || chance >= fade || chance >= share(&[p])[0] {
                    continue;
                }
                let own = if flock.blocks.is_empty() { 1.0 } else { ((flock.alone - far) / (0.4 * flock.alone)).clamp(0.0, 1.0) };
                put(out, &flock.kinds[d.kind], Xf::translate(at(t) + self.swing(&d, t) * own) * s.frame * self.pose(&d, t), id);
                continue;
            }
            let half = 0.5 * n as f32 * s.cell;
            let mid = s.corner(c, close) + s.frame.vector(V3::splat(half));
            let r = half * 1.74 + flock.size + self.flutter;
            let near = view.distance(mid) - r;
            if near > flock.far || !is_shown(mid, r) {
                continue;
            }
            if n >= BLOCK {
                // Nothing falls through the ground, or is seen under water.
                floor = soil.lie(mid.x, mid.z, half).0;
                floor += soil.depth(v3(mid.x, floor, mid.z)).max(0.0);
                if mid.y + r < floor {
                    continue;
                }
            }
            if (n == BLOCK || n == PERIOD) && near > flock.alone && !flock.blocks.is_empty() {
                let e = half * 1.74;
                let around = [V3::ZERO, V3::X, -V3::X, V3::Y, -V3::Y, V3::Z, -V3::Z].map(|a| mid + a * e);
                let share = share(&around);
                if share.iter().all(|s| *s <= 0.0) {
                    continue;
                }
                if share.iter().all(|s| *s >= 1.0) {
                    let chance = (id >> 40) as f32 / (1u64 << 24) as f32;
                    if chance < 2.0 - 2.0 * near / flock.far {
                        let which = if n == PERIOD { flock.blocks.len() - 1 } else { block_number(c) };
                        put(out, &flock.blocks[which], Xf::translate(s.corner(c, t)) * s.frame, id);
                    }
                    continue;
                }
            }
            let h = n / 2;
            stack.extend((0..8).map(|k| ([c[0] + (k & 1) * h, c[1] + (k >> 1 & 1) * h, c[2] + (k >> 2) * h], h, floor)));
        }
        out.pieces.len() <= MOST
    }
}

/// Which of the small blocks of a period begins at cell `c`.
fn block_number(c: [i32; 3]) -> usize {
    let side = PERIOD / BLOCK;
    let [x, y, z] = c.map(|k| k.rem_euclid(PERIOD) / BLOCK);
    (x + side * (y + side * z)) as usize
}
