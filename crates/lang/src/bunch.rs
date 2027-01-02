//! `bunch 9 tulip in vase`: long things that stand together. They cross where
//! the vessel is narrowest, lean on it and spread out above; plants bend as
//! far as their heads need room, and what usually lies is stood up.

use crate::arrange::Many;
use crate::ast::{Cmd, Span};
use crate::build::{Builder, Names};
use crate::error::Result;
use crate::group::{Group, Solid};
use crate::place::Place;
use em_base::{hash, v3, Xf, V3};
use em_geo::{Shape, Sites};
use em_sim::vessel::Vessel;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;
use std::sync::Arc;

/// Parameter by which a plant learns how much of its foot the vessel hides:
/// it has no leaves there and grows long enough. Only plants take it.
pub(crate) const CUT: &str = "cut";

/// Share of its length that each thing shows at least.
const SHOWN: f32 = 0.42;
/// Share of the length that belongs to the head.
const HEAD: f32 = 0.12;
/// Room between the heads relative to their width: they touch here and there.
const ROOM: f32 = 0.8;
/// Greatest angle to which plants spread, radians.
const WIDEST: f32 = 0.85;
/// Share of the outer ones that hang their heads, and by how much more they
/// bend over, radians.
const LIMP: f32 = 0.4;
const HANGS: (f32, f32) = (0.5, 1.4);
/// Neighbours in a spiral that fills a disc evenly are so far apart, radians.
const GOLDEN: f32 = 2.399_963;

/// What holds the things together.
struct Hold {
    vessel: Option<Arc<Vessel>>,
    /// Height over the floor at which they cross, and the room there.
    height: f32,
    radius: f32,
}

impl Hold {
    /// The narrowest place in the upper part of a vessel, or its rim if that
    /// is hardly wider.
    fn by(v: Arc<Vessel>) -> Hold {
        let room = |y: f32| (0..16).map(|k| v.wall(y, TAU * k as f32 / 16.0)).fold(f32::INFINITY, f32::min);
        let neck = |k: i32| {
            let y = v.deep * (0.35 + 0.65 * k as f32 / 20.0);
            (y, room(y))
        };
        let rim = neck(20);
        let tight = (0..20).map(neck).fold(rim, |a, b| if b.1 < a.1 { b } else { a });
        let (height, radius) = if rim.1 < 1.15 * tight.1 { rim } else { tight };
        Hold { vessel: Some(v), height, radius }
    }

    /// As if tied with a string.
    fn tied(parts: &[Rc<Solid>]) -> Hold {
        let long = parts.iter().map(|p| p.bounds.hi.y).sum::<f32>() / parts.len().max(1) as f32;
        let stem = parts.iter().map(|p| width(&p.group, 0.0, 0.3 * long)).fold(0.0, f32::max);
        Hold { vessel: None, height: 0.4 * long, radius: 1.2 * stem * (parts.len() as f32).sqrt() }
    }

    /// Does a stem of thickness `r` that passes through `p` along `d` stay
    /// inside from so far below to the rim?
    fn fits(&self, p: V3, d: V3, below: f32, r: f32) -> bool {
        let Some(v) = &self.vessel else { return true };
        let above = (v.deep - p.y).max(0.0) / d.y;
        (0..=16).all(|k| {
            let q = p + d * (above - (above + below) * k as f32 / 16.0);
            v.wall(q.y.clamp(0.0, v.deep), q.z.atan2(q.x)) >= q.x.hypot(q.z) + r
        })
    }
}

/// The middle of what lies between two heights, and how far it reaches from
/// there to the sides.
fn slice(g: &Group, from: f32, to: f32) -> (V3, f32) {
    let points = || {
        let all = g.solids().flat_map(|(p, xf)| p.shape.mesh.p.iter().map(move |q| xf.point(*q)));
        all.filter(|q| (from..=to).contains(&q.y))
    };
    let (sum, n) = points().fold((V3::ZERO, 0.0), |(s, n), q| (s + q, n + 1.0));
    let c = sum / f32::max(n, 1.0);
    (c, points().map(|q| (q.x - c.x).hypot(q.z - c.z)).fold(0.0, f32::max))
}

fn width(g: &Group, from: f32, to: f32) -> f32 {
    slice(g, from, to).1
}

/// Stand something up that is modelled lying, on the thinner of its ends, as
/// spoons and brushes go into a jar; a pencil points upwards.
fn upright(mut g: Group) -> Group {
    let size = g.bounds().size();
    if size.y > 0.6 * size.x.max(size.z) {
        return g;
    }
    let long = size.x.max(size.z);
    let axis = if size.z > size.x { V3::X } else { V3::Z };
    let mut stand = |by: f32| {
        g.transform(&Xf::rotate(axis, by));
        g.transform(&Xf::translate(-V3::Y * g.bounds().lo.y));
        // Ends: how wide they are, and how blunt.
        [(0.0, 0.25, 0.04), (0.75, 1.0, 0.96)].map(|(a, b, tip): (f32, f32, f32)| {
            let end = if tip < 0.5 { (0.0, tip) } else { (tip, 1.0) };
            (width(&g, a * long, b * long), width(&g, end.0 * long, end.1 * long))
        })
    };
    let [below, above] = stand(FRAC_PI_2);
    let alike = (above.0 / below.0.max(1e-6)).ln().abs() < 0.15;
    if if alike { above.1 > below.1 } else { above.0 < below.0 } {
        stand(PI);
    }
    let foot = slice(&g, 0.0, 0.1 * long).0;
    g.transform(&Xf::translate(-v3(foot.x, 0.0, foot.z)));
    g
}

/// The part of a stem from a height on, bent over towards +x like an arc.
struct Bow {
    from: f32,
    long: f32,
    angle: f32,
}

impl Bow {
    /// Where a point comes to lie, and how far it is turned.
    fn at(&self, p: V3) -> (V3, f32) {
        let s = (p.y - self.from).max(0.0);
        let k = self.angle / self.long;
        let a = k * s.min(self.long);
        let over = s - s.min(self.long);
        let (sn, cs) = a.sin_cos();
        let mid = v3((1.0 - cs) / k, p.y.min(self.from) + sn / k, p.z);
        (mid + v3(cs, -sn, 0.0) * p.x + v3(sn, cs, 0.0) * over, a)
    }

    fn mesh(&self, s: &Shape, xf: &Xf) -> Shape {
        let back = xf.inverse();
        let mut m = s.mesh.clone();
        m.warp(0.0, |sites: &Sites| {
            let bent = |q: &V3| {
                let (p, a) = self.at(xf.point(*q));
                let turn = back * Xf::rotate(V3::Z, -a) * *xf;
                [back.point(p), turn.vector(V3::X), turn.vector(V3::Y), turn.vector(V3::Z)]
            };
            sites.p.iter().map(bent).collect()
        });
        Shape::new(m).roughly(s.is_rough())
    }
}

/// How one of them stands: turned about itself, bent, and moved to its place.
struct Stand {
    turn: f32,
    bow: Option<Bow>,
    xf: Xf,
}

/// How each of `parts` stands, seen from the foot of the vessel.
fn spread(parts: &[Rc<Solid>], hold: &Hold, soft: bool, rnd: &mut impl FnMut() -> f32) -> Vec<Stand> {
    let n = parts.len() as f32;
    let mean = |f: &dyn Fn(&Solid) -> f32| parts.iter().map(|p| f(p)).sum::<f32>() / n;
    let long = |p: &Solid| p.bounds.hi.y;
    let above = mean(&|p| (long(p) - hold.height).max(SHOWN * long(p)));
    let head = mean(&|p| 2.0 * width(&p.group, (1.0 - HEAD) * long(p), long(p)));
    // As far apart as heads of this size need side by side on a dome.
    let widest = if soft { ((n / PI).sqrt() * ROOM * head / above).clamp(0.08, WIDEST) } else { WIDEST };
    let first = rnd() * TAU;
    let place = |(k, part): (usize, &Rc<Solid>)| {
        let q = ((k as f32 + 0.5) / n).sqrt();
        let a = first + k as f32 * GOLDEN + 0.4 * (rnd() - 0.5);
        let out = v3(a.cos(), 0.0, a.sin());
        let stem = width(&part.group, 0.0, 0.5 * hold.height);
        let p = out * (q * 0.9 * (hold.radius - stem).max(0.0)) + V3::Y * hold.height;
        // Its lowest corner, not its middle, comes to stand on the floor.
        let low = -part.bounds.lo.y;
        let below = |d: V3| ((hold.height - low - stem * d.x.hypot(d.z)) / d.y).min((1.0 - SHOWN) * long(part));
        let along = |lean: f32| out * lean.sin() + V3::Y * lean.cos();
        let hangs = if soft && rnd() < LIMP * q { q * (HANGS.0 + (HANGS.1 - HANGS.0) * rnd()) } else { 0.0 };
        let wanted = widest * q * (0.85 + 0.3 * rnd()) + hangs;
        let mut lean = wanted;
        while lean > 0.01 && !hold.fits(p, along(lean), below(along(lean)), stem) {
            lean *= 0.92;
        }
        // Stiff things lean on the vessel, some more and some less.
        lean *= if soft { 1.0 } else { 0.35 + 0.6 * rnd() };
        let d = along(lean);
        let from = below(d) + 0.02 * long(part);
        let bow = Bow { from, long: ((1.0 - HEAD) * long(part) - from).max(1.0), angle: wanted - lean + 0.15 * rnd() };
        let side = v3(out.z, 0.0, -out.x);
        Stand {
            turn: rnd() * TAU,
            bow: (soft && bow.angle > 0.02).then_some(bow),
            xf: Xf::translate(p - d * below(d)) * Xf::rotate(side, lean) * Xf::rotate(V3::Y, -a),
        }
    };
    parts.iter().enumerate().map(place).collect()
}

impl Builder<'_> {
    /// Copies in the vessel they were put into, or standing by themselves.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn bunch(
        &mut self,
        mut many: Many,
        c: &Cmd,
        at: Span,
        n: usize,
        place: Place,
        support: Option<&Rc<Solid>>,
        names: &Names,
        rnd: &mut impl FnMut() -> f32,
    ) -> Result<(Group, Option<Place>)> {
        let target = match &place.relation {
            Some((w, Some(t))) if matches!(w.as_str(), "on" | "in") => Some(names[t].solid.clone()),
            Some(_) => None,
            None => support.cloned(),
        };
        let vessel = target.and_then(|s| self.cache.bakes.pools.vessel(&s, s.middle(), true));
        let hold = vessel.map(Hold::by);
        let soft = many.item.as_ref().is_some_and(|i| self.asks(&i.head, CUT));
        if let (true, Some(h), Some(item)) = (soft, &hold, &mut many.item) {
            item.set(CUT, h.height, at);
        }
        let parts: Vec<Rc<Solid>> = self.copies(&many, c, n, true, at)?.into_iter().map(|g| Solid::new(upright(g))).collect();
        if self.cache.proof {
            let mut out = Group::default();
            for (i, part) in parts.iter().enumerate() {
                out.repeat(&part.group, i);
            }
            return Ok((out, hold.is_none().then_some(place)));
        }
        let hold = hold.unwrap_or_else(|| Hold::tied(&parts));
        let foot = Xf::translate(hold.vessel.as_ref().map_or(V3::ZERO, |v| v.foot));
        let mut out = Group::default();
        for (i, (part, stand)) in parts.iter().zip(spread(&parts, &hold, soft, rnd)).enumerate() {
            let mut g = part.group.clone();
            g.transform(&Xf::rotate(V3::Y, stand.turn));
            if let Some(bow) = &stand.bow {
                self.bow_over(&mut g, bow);
            }
            g.transform(&(foot * stand.xf));
            out.repeat(&g, i);
        }
        Ok((out, hold.vessel.is_none().then_some(place)))
    }

    fn bow_over(&mut self, g: &mut Group, bow: &Bow) {
        for p in &mut g.pieces {
            let how = [bow.from, bow.long, bow.angle, p.xf.o.x, p.xf.o.y, p.xf.o.z, p.xf.x.x, p.xf.x.y, p.xf.x.z, p.xf.y.x, p.xf.y.y, p.xf.y.z];
            let key = how.iter().fold(p.shape.key(), |k, v| hash::combine64(k, v.to_bits() as u64));
            p.shape = self.cache.bent.entry(key).or_insert_with(|| Arc::new(bow.mesh(&p.shape, &p.xf))).clone();
        }
        g.parts.iter_mut().flat_map(|p| &mut p.1).for_each(|q| *q = bow.at(*q).0);
    }
}
