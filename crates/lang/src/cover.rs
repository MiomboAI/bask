//! Copies set into a surface on all sides: seeds in a berry, sesame on a
//! bun, drops on a cold glass, studs in leather.

mod rooted;

use crate::arrange::{Many, SPIRAL, VARIANTS};
use crate::ast::{Arg, Cmd, Expr, Span};
use crate::build::{Builder, Names};
use crate::error::{err, Result};
use crate::group::{Group, Solid};
use crate::limits;
use crate::place::Place;
use crate::value::Val;
use em_base::{hash, v3, Aabb, Xf, V3};
use em_geo::{Mesh, Ray, Shape};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::rc::Rc;
use std::sync::Arc;

/// A dimple pressed into a surface by what sits there.
#[derive(Clone)]
pub struct Dent {
    pub p: V3,
    pub radius: f32,
    pub depth: f32,
}

impl Builder<'_> {
    /// Lay out a `cover` statement onto `base`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn cover(
        &mut self,
        base: &Rc<Solid>,
        many: &Many,
        c: &Cmd,
        n: usize,
        varied: bool,
        at: Span,
        vals: &HashMap<String, Val>,
        fields: &HashMap<String, (Expr, Span)>,
        place: &Place,
        names: &Names,
        seed: u64,
        rnd: &mut impl FnMut() -> f32,
    ) -> Result<Group> {
        let mut out = Group::default();
        let field = match fields.get("where") {
            Some((e, span)) => Some(self.field(e, *span, 1..=1)?),
            None => None,
        };
        // Copies change with what they sit on.
        self.env.timed |= names.is_timed(base);
        let has_solids = base.group.solids().next().is_some();
        if self.cache.proof || !has_solids {
            if n > 0 {
                let before = self.busy;
                let g = self.copy(many, c, 0, varied, at)?;
                self.foresee(before, n, at, |b, i| drop(b.copy(many, c, i, varied, at)))?;
                let emit = if !g.vistas.is_empty() || !g.sims.is_empty() { n } else { usize::from(has_solids) };
                (0..emit).for_each(|i| out.repeat(&g, i));
            }
            return Ok(out);
        }
        let gap = place.gap.map_or(0.0, |g| 0.5 * g.x);
        let reach_of = |g: &Group| 0.25 * (g.bounds().size().x + g.bounds().size().z) + gap;
        let reuse = varied && many.item.as_ref().is_some_and(|cmd| cmd.body.is_empty() && !args_use_i(&cmd.args));
        let (parts, variants, reach): (Vec<Group>, Vec<Option<Group>>, Vec<f32>) = if reuse && n > VARIANTS as usize {
            let (before, before_timed) = (self.busy, self.env.timed);
            let mut vars: Vec<Option<(Group, f32)>> = vec![None; VARIANTS as usize];
            let mut reach = Vec::with_capacity(n);
            let mut fast = true;
            for i in 0..n {
                let v = (hash::combine64(seed, i as u64) % VARIANTS) as usize;
                if let Some((_, r)) = &vars[v] {
                    self.things += 1;
                    if self.things > limits::THINGS {
                        return err(at, format!("no more fits: one shot holds {} things, the parts of things among them", limits::THINGS));
                    }
                    reach.push(*r);
                } else {
                    let t_before = std::mem::replace(&mut self.env.timed, false);
                    let g = self.copy(many, c, i, varied, at)?;
                    let item_timed = std::mem::replace(&mut self.env.timed, t_before);
                    self.env.timed |= item_timed;
                    if i == 0 {
                        self.foresee(before, n, at, |b, j| drop(b.copy(many, c, j, varied, at)))?;
                    }
                    if item_timed || !g.is_solid() || !g.sounds.is_empty() || !g.parts.is_empty() {
                        fast = false;
                        break;
                    }
                    let r = reach_of(&g);
                    reach.push(r);
                    vars[v] = Some((g, r));
                }
            }
            if fast {
                (vec![], vars.into_iter().map(|v| v.map(|(g, _)| g)).collect(), reach)
            } else {
                self.env.timed |= before_timed;
                let parts = self.copies(many, c, n, varied, at)?;
                let reach = parts.iter().map(reach_of).collect();
                (parts, vec![], reach)
            }
        } else {
            let parts = self.copies(many, c, n, varied, at)?;
            let reach = parts.iter().map(reach_of).collect();
            (parts, vec![], reach)
        };
        let keep = |p: V3| field.as_ref().map_or(1.0, |f| f.eval_points(&[p], 0.0)[0]);
        let spots: Arc<[Option<Xf>]> = match vals.get(SPIRAL) {
            Some(_) => spiral(base, n, keep, rnd).into(),
            None if self.env.timed => {
                let ckey = cover_key(base, &reach, field.as_ref().map(|f| f.key()), seed);
                if let Some(hit) = self.cache.covers[0].get(&ckey).cloned() {
                    hit
                } else if let Some(hit) = self.cache.covers[1].remove(&ckey) {
                    self.cache.covers[0].insert(ckey, hit.clone());
                    hit
                } else {
                    let keep = |p: &[V3]| field.as_ref().map_or(vec![1.0; p.len()], |f| f.eval_points(p, 0.0));
                    let made: Arc<[Option<Xf>]> = rooted::rooted_in(base, &reach, field.as_ref(), keep, seed).into();
                    self.cache.covers[0].insert(ckey, made.clone());
                    made
                }
            }
            None => strewn(base, &reach, keep, rnd).into(),
        };
        let press = vals.get("press").and_then(|v| v.nums()).unwrap_or_default();
        let depth = press.first().copied().unwrap_or(0.0);
        if variants.is_empty() {
            for (i, (mut g, &m)) in parts.into_iter().zip(spots.iter()).enumerate() {
                let Some(m) = m else { continue };
                if depth > 0.0 {
                    let radius = press.get(1).copied().unwrap_or(2.4 * reach[i]);
                    base.dents.borrow_mut().push(Dent { p: m.o, radius, depth });
                }
                g.transform(&(m * Xf::translate(v3(0.0, -depth, 0.0))));
                out.repeat(&g, i);
            }
        } else {
            for (i, &m) in spots.iter().enumerate() {
                let Some(m) = m else { continue };
                if depth > 0.0 {
                    let radius = press.get(1).copied().unwrap_or(2.4 * reach[i]);
                    base.dents.borrow_mut().push(Dent { p: m.o, radius, depth });
                }
                let v = (hash::combine64(seed, i as u64) % VARIANTS) as usize;
                let mut g = variants[v].as_ref().expect("built above").clone();
                g.transform(&(m * Xf::translate(v3(0.0, -depth, 0.0))));
                out.repeat(&g, i);
            }
        }
        Ok(out)
    }
}

/// Fraction of a turn between neighbours on a plant's spiral.
const GOLDEN: f32 = 0.381_966;
/// How far one may be off its place there, in distances to the next.
const LOOSE: f32 = 0.2;

/// Pose of something at `p` that stands along `n` with its front downhill.
fn stand(p: V3, n: V3) -> Xf {
    let down = -V3::Y + n * n.y;
    let z = if down.len2() > 1e-6 { down.norm() } else { n.basis().0 };
    Xf { x: n.cross(z), y: n, z, o: p }
}

/// What already sits somewhere, so that the next keeps its distance.
struct Taken {
    cell: f32,
    near: HashMap<[i32; 3], Vec<(V3, f32)>>,
}

impl Taken {
    /// For copies with these radii.
    fn new(reach: &[f32]) -> Taken {
        Taken { cell: reach.iter().fold(1e-3f32, |m, r| m.max(2.0 * r)), near: HashMap::new() }
    }

    fn key(&self, p: V3) -> [i32; 3] {
        [p.x, p.y, p.z].map(|c| (c / self.cell).floor() as i32)
    }

    fn is_free(&self, p: V3, r: f32) -> bool {
        let c = self.key(p);
        let around = (0..27).map(|i| [c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1]);
        around.filter_map(|c| self.near.get(&c)).flatten().all(|(q, s)| (*q - p).len() > (r + s) * 0.9)
    }

    fn take(&mut self, p: V3, r: f32) {
        self.near.entry(self.key(p)).or_default().push((p, r));
    }
}

/// `n` places spread evenly over `base`, no closer than the copies' radii
/// allow. `keep` is the share of places wanted at a point.
pub fn strewn(base: &Solid, reach: &[f32], keep: impl Fn(V3) -> f32, rnd: &mut impl FnMut() -> f32) -> Vec<Option<Xf>> {
    // Triangles are picked by area through a running sum.
    let mut sum = 0.0;
    let mut table: Vec<(f32, usize, usize)> = vec![];
    for (k, piece) in base.group.pieces.iter().enumerate().filter(|p| !p.1.slight) {
        for t in 0..piece.shape.mesh.tri.len() {
            sum += twice_area(&piece.shape.mesh, &piece.xf, t);
            table.push((sum, k, t));
        }
    }
    let mut taken = Taken::new(reach);
    let mut place = |r: f32| -> Option<Xf> {
        for _ in 0..60 {
            let u = rnd() * sum;
            let &(_, k, t) = table.get(table.partition_point(|e| e.0 < u))?;
            let (mut u, mut v) = (rnd(), rnd());
            if u + v > 1.0 {
                (u, v) = (1.0 - u, 1.0 - v);
            }
            let piece = &base.group.pieces[k];
            let (p, n) = surface_at(&piece.shape.mesh, &piece.xf, t, u, v);
            let free = taken.is_free(p, r);
            if rnd() < keep(p) && free {
                taken.take(p, r);
                return Some(stand(p, n));
            }
        }
        None
    };
    reach.iter().map(|&r| place(r)).collect()
}

/// The same over something that changes its shape. Its triangles are others in every frame, so
/// each copy has straight lines of its own instead, always the same ones, and sits where the
/// first of them goes through the surface in a place that is wanted. Lines that come from all
/// sides alike meet every part of a surface as often as it is large. `keep` answers for many
/// points at once.
pub fn rooted(base: &Solid, reach: &[f32], keep: impl Fn(&[V3]) -> Vec<f32> + Sync, seed: u64) -> Vec<Option<Xf>> {
    rooted::rooted_in(base, reach, None, keep, seed)
}

fn cover_key(base: &Solid, reach: &[f32], field: Option<u64>, seed: u64) -> u64 {
    let mut k = hash::combine64(seed, field.unwrap_or(0));
    k = hash::combine64(k, reach.len() as u64);
    for &r in reach {
        k = hash::combine64(k, r.to_bits() as u64);
    }
    for (p, xf) in base.group.solids() {
        k = hash::combine64(k, p.shape.key());
        for v in [xf.x, xf.y, xf.z, xf.o] {
            for c in [v.x, v.y, v.z] {
                k = hash::combine64(k, c.to_bits() as u64);
            }
        }
    }
    k
}

fn args_use_i(args: &[Arg]) -> bool {
    args.iter().any(|a| expr_uses_i(&a.e))
}

fn expr_uses_i(e: &Expr) -> bool {
    match e {
        Expr::Name(n) => n == "i",
        Expr::Neg(a) | Expr::Member(a, _) => expr_uses_i(a),
        Expr::Bin(_, a, b) | Expr::Range(a, b) => expr_uses_i(a) || expr_uses_i(b),
        Expr::Call(_, args) | Expr::Tuple(args) => args.iter().any(expr_uses_i),
        Expr::Num(..) | Expr::Color(_) | Expr::Str(_) => false,
    }
}

/// One of the lines that fill space evenly from all sides, told by four numbers from 0 to 1, or
/// nothing if it passes `b` by. It is the same line wherever `b` lies and however it grows: of a
/// lattice of parallels so far apart that no more than one meets `b`, the nearest. Only what
/// outgrows that distance, a power of four, gets other lines.
pub fn line_by(b: &Aabb, u: [f32; 4]) -> Option<Ray> {
    let (middle, far) = (b.center(), 0.5 * b.size().len());
    let apart = 4f32.powf((2.0 * far.max(1e-6)).log(4.0).ceil());
    let (y, a) = (2.0 * u[0] - 1.0, TAU * u[1]);
    let flat = (1.0 - y * y).max(0.0).sqrt();
    let d = v3(flat * a.cos(), y, flat * a.sin());
    let (side, up) = d.basis();
    let off = |axis: V3, u: f32| {
        let past = u - middle.dot(axis) / apart;
        (past - past.round()) * apart
    };
    let (x, z) = (off(side, u[2]), off(up, u[3]));
    (x * x + z * z < far * far).then(|| Ray { o: middle + side * x + up * z - d * (1.01 * far), d, tmin: 0.0, tmax: 2.02 * far })
}

/// Twice the area of triangle `t`.
fn twice_area(m: &Mesh, xf: &Xf, t: usize) -> f32 {
    let [a, b, c] = m.tri[t].map(|i| xf.point(m.p[i as usize]));
    (b - a).cross(c - a).len()
}

/// `n` places along the spiral plants grow by, around the vertical axis: twice
/// as many on the same surface where `keep` is twice as much, and none where it
/// is 0. No plant grows by the ruler, so each is a little off.
pub fn spiral(base: &Solid, n: usize, keep: impl Fn(V3) -> f32, rnd: &mut impl FnMut() -> f32) -> Vec<Option<Xf>> {
    const RINGS: usize = 200;
    const AROUND: usize = 6;
    let (c, size) = (base.bounds.center(), base.bounds.size());
    let far = size.len();
    let from = |y: f32, a: f32| {
        let d = v3(a.cos(), 0.0, a.sin());
        base.touch(v3(c.x, y, c.z) + d * far, -d)
    };
    let height = |k: f32| base.bounds.lo.y + size.y * k / RINGS as f32;
    // Radius of the outline at each height, and how many are wanted there.
    let ring = |k: usize| {
        let there = (0..AROUND).filter_map(|a| from(height(k as f32 + 0.5), TAU * a as f32 / AROUND as f32));
        let sum = there.fold((0.0, 0.0), |s, (p, _)| (s.0 + (p.x - c.x).hypot(p.z - c.z), s.1 + keep(p).max(0.0)));
        (sum.0 / AROUND as f32, sum.1 / AROUND as f32)
    };
    let outline: Vec<(f32, f32)> = (0..RINGS).map(ring).collect();
    let radius = |k: isize| usize::try_from(k).ok().and_then(|k| outline.get(k)).map_or(0.0, |r| r.0);
    // As much surface, weighed so, lies between any two.
    let mut sum = vec![0.0];
    for (k, (r, wanted)) in outline.iter().enumerate() {
        let k = k as isize;
        let slant = (size.y / RINGS as f32).hypot((radius(k + 1) - radius(k - 1)) * 0.5);
        sum.push(sum[k as usize] + r * slant * wanted);
    }
    let each = sum[RINGS] / n as f32;
    (0..n)
        .map(|i| {
            let want = (i as f32 + 0.5) * each;
            let k = sum.partition_point(|&a| a < want).clamp(1, RINGS) - 1;
            let part = (want - sum[k]) / (sum[k + 1] - sum[k]).max(1e-9);
            // The distance to the next on all sides, if they were evenly spread.
            let (r, wanted) = outline[k];
            let apart = (TAU * each / wanted.max(1e-6)).sqrt();
            let mut off = |most: f32| LOOSE * apart * (2.0 * rnd() - 1.0) / most.max(apart);
            let (up, side) = (off(size.y), off(r));
            let (p, n) = from(height(k as f32 + part) + up * size.y, TAU * (i as f32 * GOLDEN).fract() + side)?;
            (keep(p) > 0.0).then(|| stand(p, n))
        })
        .collect()
}

/// Point and normal inside triangle `t`.
pub fn surface_at(m: &Mesh, xf: &Xf, t: usize, u: f32, v: f32) -> (V3, V3) {
    let [a, b, c] = m.tri[t].map(|i| i as usize);
    let mix = |q: &[V3]| q[a] * (1.0 - u - v) + q[b] * u + q[c] * v;
    (xf.point(mix(&m.p)), xf.inverse().normal_by_inverse(mix(&m.n)).norm())
}

/// The shape with all dents pressed in to within `leeway`, seen in the space
/// `xf` leads to.
pub fn dented(shape: &Shape, xf: &Xf, dents: &[Dent], leeway: f32) -> Arc<Shape> {
    let cell = dents.iter().fold(1e-3f32, |m, d| m.max(d.radius));
    let key = |p: V3| [p.x, p.y, p.z].map(|c| (c / cell).floor() as i32);
    let mut near: HashMap<[i32; 3], Vec<&Dent>> = HashMap::new();
    for d in dents {
        near.entry(key(d.p)).or_default().push(d);
    }
    let depth = |p: V3| -> f32 {
        let c = key(p);
        let around = (0..27).map(|i| [c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1]);
        let one = |d: &&Dent| {
            let k = (1.0 - (d.p - p).len2() / (d.radius * d.radius)).max(0.0);
            d.depth * k * k
        };
        around.filter_map(|c| near.get(&c)).flatten().map(one).fold(0.0, f32::max)
    };
    let mut m = shape.mesh.clone();
    let scale = xf.mean_scale().max(1e-6);
    m.displace(leeway / scale, |s| s.p.iter().map(|&p| -depth(xf.point(p)) / scale).collect());
    Arc::new(Shape::new(m).roughly(shape.is_rough()))
}
