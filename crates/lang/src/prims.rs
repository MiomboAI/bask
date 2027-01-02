//! Built-in shapes. Like every object they stand on y = 0, centred in x, z.

use crate::bodies::BODIES;
use crate::forms::FORMS;
use crate::holes::Hole;
use crate::letters;
use crate::limits;
use crate::machines::MACHINES;
use crate::plants::PLANTS;
use crate::sizes::told;
use crate::solid::Functions;
use crate::value::Val;
use em_base::{v3, Xf, V3};
use em_field::Program;
use em_geo::profile::{crossing, fillet, glanced, pieces, shell, spline, spline3, unseen, Rounded, P2};
use em_geo::beads::{self, Bead};
use em_geo::shapes::{self, Seat};
use em_geo::Mesh;
use std::cell::Cell;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

/// Default of a parameter.
#[derive(Copy, Clone)]
pub enum D {
    /// A number that must be given.
    Req,
    /// One to so many lengths, which must be given.
    Size(usize),
    /// Letters, which must be given.
    Text,
    Num(f32),
    /// How much there is of something that may be left out: a rounding, a hole.
    /// A default below nothing leaves it to the shape, which nobody can ask for.
    Much(f32),
    /// A switch, off unless named.
    Off,
    /// An expression over `p`, compiled rather than evaluated.
    Field,
    /// One or more of them.
    Fields,
    /// A second material, for mesh slot 1.
    Mat,
    /// Any number of holes in an outline.
    Holes,
}

pub struct Prim {
    pub name: &'static str,
    pub params: &'static [(&'static str, D)],
    /// Accepts any number of points before the named parameters.
    pub points: bool,
    pub make: fn(&Args) -> Result<Mesh, String>,
}

/// Evaluated arguments of one primitive.
#[derive(Clone, Default)]
pub struct Args {
    pub vals: HashMap<String, Val>,
    pub points: Vec<Vec<f32>>,
    pub holes: Vec<Hole>,
    /// The points lie close together and need no smoothing.
    pub traced: bool,
    /// It has this shape for good. What changes has to be made of the same
    /// corners at every moment, or none of them could be seen moving.
    pub still: bool,
    /// The film itself asks for it and is told what cannot be. What the
    /// library is made of gives way instead: a cup of any size is a cup.
    pub asked: bool,
    /// For a quick sketch, in which nobody looks at an edge from close by.
    pub coarse: bool,
    /// The size of what it is a part of, if that is the larger one.
    pub whole: f32,
    /// Only surveying a shot in words, without drawing it.
    pub check: bool,
    /// Only checking for mistakes, not building a picture.
    pub proof: bool,
    pub fields: HashMap<String, Program>,
    /// Those of all parameters that take one or more.
    pub functions: Option<Functions>,
    /// How far the surface may be from where it should be, cm, and whether
    /// that made anything coarser than it is in a film.
    pub leeway: f32,
    pub fewer: Cell<bool>,
}

/// What has no more sides than these has them for all to see.
const FACETS: usize = 12;

impl Args {
    pub(crate) fn num(&self, n: &str) -> f32 {
        self.vals.get(n).and_then(|v| v.num()).unwrap_or(0.0)
    }
    /// A whole number up to `most`.
    pub(crate) fn count(&self, n: &str, most: usize) -> Result<usize, String> {
        let v = self.num(n) + 0.5;
        if self.asked && v >= most as f32 + 1.0 {
            return Err(format!("{n} {}: {most} at most", told(self.num(n))));
        }
        Ok((v.max(0.0) as usize).min(most))
    }
    /// The distance between the points of a net: what `res` says, which is not
    /// less than the `least`, or else the `usual` one, if there is time for that.
    fn res(&self, usual: f32, least: f32) -> Result<f32, String> {
        match self.num("res") {
            r if r <= 0.0 => Ok(usual.max(least)),
            r if self.asked && r < least => Err(format!("res {} is too fine: {} is the finest for this size", told(r), told(1.005 * least))),
            r => Ok(r.max(least)),
        }
    }
    pub(crate) fn on(&self, n: &str) -> bool {
        self.num(n) != 0.0
    }
    /// One to three sizes; missing ones repeat the last.
    fn size(&self, n: &str) -> V3 {
        let v = self.vals.get(n).and_then(|v| v.nums()).unwrap_or(vec![1.0]);
        let g = |i: usize| v[i.min(v.len() - 1)];
        v3(g(0), g(1), g(2))
    }
    fn pairs(&self) -> Result<Vec<P2>, String> {
        self.points
            .iter()
            .map(|p| if p.len() == 2 { Ok((p[0], p[1])) } else { Err("points here are pairs: x,y".to_string()) })
            .collect()
    }
    /// An outline that crosses itself has no inside.
    pub(crate) fn uncrossed(&self, p: &[P2], closed: bool) -> Result<(), String> {
        match self.asked.then(|| crossing(p, closed)).flatten() {
            Some((x, y)) => Err(format!("the outline crosses itself at {},{}: give its points in order, once around", told(x), told(y))),
            None => Ok(()),
        }
    }
    /// An outline with its corners rounded by `r`, if they have room for that. The
    /// usual rounding, which nobody asked for, takes what there is.
    pub(crate) fn rounded(&self, p: &[P2], r: f32, closed: bool) -> Result<Vec<P2>, String> {
        match fillet(p, r, closed) {
            Rounded { short: Some(((x, y), most)), .. } if self.asked && self.num("round") >= 0.0 => {
                Err(format!("round corners of {} find no room at {},{}: {} is the most there", told(r), told(x), told(y), told(most)))
            }
            rounded => Ok(rounded.p),
        }
    }
    /// The outline of a ring, closed and with all its corners rounded by `r`.
    fn ring(&self, points: &[P2], r: f32) -> Result<Vec<P2>, String> {
        let mut line = self.rounded(open(points), r, true)?;
        line.push(line[0]);
        Ok(line)
    }
    pub(crate) fn path(&self, radius: f32) -> Result<Vec<(V3, f32)>, String> {
        self.points
            .iter()
            .map(|p| match p[..] {
                [x, y, z] => Ok((v3(x, y, z), radius)),
                [_, _, _, r] if self.asked && r < 0.0 => Err(format!("the radius at a point is 0 or more, not {}", told(r))),
                [x, y, z, r] => Ok((v3(x, y, z), r.max(0.0))),
                _ => Err("path points are x,y,z or x,y,z,radius".to_string()),
            })
            .collect()
    }
    /// Segments for something round of radius `r` in a thing of this size, by fours,
    /// so that it is as wide as it should be along both axes: fine enough for
    /// close-ups, unless it is only sketched.
    pub(crate) fn segments(&self, r: f32, size: f32) -> Result<usize, String> {
        let fine = match self.num("seg") {
            0.0 => (pieces(r, TAU, unseen(size.max(self.whole))) / if self.coarse { 2 } else { 1 }).max(24).next_multiple_of(4),
            n if self.asked && !(3.0..=1024.0).contains(&n) => return Err(format!("seg {n}: what is round has 3 to 1024 sides")),
            n => (n as usize).clamp(3, 1024),
        };
        Ok(self.enough(fine, self.few(r).max(FACETS)))
    }
    /// How far a round thing of radius `r` with `seg` sides may lie off its
    /// course: as far as it does around, where its sides are straight. With
    /// leeway its course has been thinned before.
    pub(crate) fn off(&self, r: f32, seg: usize) -> f32 {
        if self.still && self.leeway == 0.0 { r * (1.0 - (PI / seg as f32).cos()) } else { 0.0 }
    }
    /// What an outline of radii and heights makes when it turns.
    fn turned(&self, outline: Vec<P2>) -> Result<Mesh, String> {
        let r = outline.iter().fold(0.0f32, |m, q| m.max(q.0));
        let seg = self.segments(r, (2.0 * r).max(extent(&outline)))?;
        Ok(shapes::turned(&self.outline(outline), seg, self.off(r, seg)))
    }
    /// What stands on `outline`, less the holes in it, its edges as `round` as they
    /// should be if they have room for that.
    fn prism(&self, outline: Vec<P2>, height: f32, round: f32) -> Result<Mesh, String> {
        self.pierced(outline, None, height, round)
    }
    /// The same with one more hole, which is its own.
    pub(crate) fn pierced(&self, outline: Vec<P2>, own: Option<Vec<P2>>, height: f32, round: f32) -> Result<Mesh, String> {
        let mut holes = self.outlines(&outline)?;
        holes.extend(own.map(|o| self.outline(o)));
        let (outline, seats, edge) = (self.outline(outline), self.seats(height)?, self.edge(round));
        let body = shapes::sunk(&outline, &holes, &seats, height, edge);
        self.sure(body.fault.is_none())?;
        if let Some(stray) = body.fault.and_then(|k| self.stray(k)) {
            return Err(stray);
        }
        // Whether there is room for it counts where it is left out, too.
        let asked = if self.asked { self.num("round") } else { 0.0 };
        let most = if asked > edge { shapes::rounding(&outline, &holes, &seats, height, asked) } else { body.round };
        if most < 0.995 * asked {
            return Err(format!("round {} finds no room: {} is the most there", told(asked), told(most)));
        }
        Ok(body.mesh)
    }
    /// What turns out wrong may be so only for lack of a finer outline. Then
    /// it is made once more.
    pub(crate) fn sure(&self, right: bool) -> Result<(), String> {
        if right || self.leeway == 0.0 { Ok(()) } else { Err("too coarse".into()) }
    }
    /// As `fine` as in a film, or as `few` as the leeway allows.
    pub(crate) fn enough<T: PartialOrd>(&self, fine: T, few: T) -> T {
        let less = self.leeway > 0.0 && few < fine;
        self.fewer.set(self.fewer.get() || less);
        if less { few } else { fine }
    }
    /// The fewest sides that the leeway allows something round of radius `r`.
    fn few(&self, r: f32) -> usize {
        pieces(r, TAU, self.leeway).next_multiple_of(4)
    }
    /// A line that does without the points that nobody would miss.
    fn thin<const D: usize>(&self, line: Vec<[f32; D]>) -> Vec<[f32; D]> {
        let few = glanced(&line, self.leeway);
        self.fewer.set(self.fewer.get() || few.len() < line.len());
        few
    }
    pub(crate) fn outline(&self, p: Vec<P2>) -> Vec<P2> {
        self.thin(p.into_iter().map(|(x, y)| [x, y]).collect()).into_iter().map(|[x, y]| (x, y)).collect()
    }
    pub(crate) fn course(&self, p: Vec<(V3, f32)>) -> Vec<(V3, f32)> {
        self.thin(p.into_iter().map(|(p, r)| [p.x, p.y, p.z, r]).collect()).into_iter().map(|[x, y, z, r]| (v3(x, y, z), r)).collect()
    }
    /// The radius of a rounded edge: none if the edge stands out by less than
    /// anybody can see where it is left sharp.
    fn edge(&self, r: f32) -> f32 {
        self.enough(r, if 0.5 * r > self.leeway { r } else { 0.0 })
    }
    /// The outlines of its holes, which are in what stands on this one.
    pub(crate) fn outlines(&self, around: &[P2]) -> Result<Vec<Vec<P2>>, String> {
        self.holes.iter().map(|h| Ok(h.outline(self.segments(h.sunk.map_or(h.r, |s| s.0), extent(around))?))).collect()
    }
    /// Which of its holes have a seat for the head of a screw, if any has, in what is
    /// `height` high.
    fn seats(&self, height: f32) -> Result<Vec<Option<Seat>>, String> {
        let seat = |h: &Hole| {
            let Some((wide, deep)) = h.sunk else { return Ok(None) };
            let by = wide - h.r;
            let far = deep.unwrap_or(by);
            if self.asked && !(0.0..height).contains(&far) {
                return Err(format!("a seat {} deep goes through what is {} high", told(far), told(height)));
            }
            Ok(Some(Seat { by, deep: far.clamp(0.0, 0.99 * height), funnel: deep.is_none() }))
        };
        if self.holes.iter().any(|h| h.sunk.is_some()) { self.holes.iter().map(seat).collect() } else { Ok(vec![]) }
    }
    /// What to say if hole number `k`, counted from 1, turned out to be none.
    pub(crate) fn stray(&self, k: usize) -> Option<String> {
        let h = self.holes.get(k.checked_sub(1)?).filter(|_| self.asked)?;
        Some(format!("the hole at {},{} runs over the edge or into another one, or lies outside", told(h.at[0].0), told(h.at[0].1)))
    }
    /// The shape, and whether it is coarser than in a film. What cannot be made so
    /// coarsely is made as a film has it, or else it is told what is wrong with it.
    pub fn make(&self, p: &Prim) -> Result<(Mesh, bool), String> {
        match (p.make)(self) {
            Err(_) if self.leeway > 0.0 => (p.make)(&Args { leeway: 0.0, ..self.clone() }).map(|m| (m, false)),
            made => made.map(|m| (m, self.fewer.get())),
        }
    }
}

/// How far letters may be pressed together before they look it.
const NARROWEST: f64 = 0.7;

/// A closed outline without the last point, if that is the first one again.
pub(crate) fn open(points: &[P2]) -> &[P2] {
    match points {
        [a, rest @ .., b] if (a.0 - b.0).hypot(a.1 - b.1) < 1e-4 => &points[..=rest.len()],
        _ => points,
    }
}

/// How far an outline goes across, or up if that is farther.
fn extent(o: &[P2]) -> f32 {
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for p in o {
        (lo, hi) = ((lo.0.min(p.0), lo.1.min(p.1)), (hi.0.max(p.0), hi.1.max(p.1)));
    }
    (hi.0 - lo.0).max(hi.1 - lo.1)
}

fn lift(mut m: Mesh, y: f32) -> Mesh {
    m.transform(&Xf::translate(v3(0.0, y, 0.0)));
    m
}

use D::*;

pub const PRIMS: &[Prim] = &[
    Prim {
        name: "box",
        params: &[("size", Size(3)), ("round", Much(-1.0)), ("hole", Holes)],
        points: false,
        make: |a| {
            let s = a.size("size");
            // Nothing real has a perfectly sharp edge.
            let r = match a.num("round") {
                r if r < 0.0 => (s.x.min(s.y).min(s.z) * 0.04).min(0.3),
                r => r,
            };
            let most = 0.5 * s.x.min(s.y).min(s.z);
            if a.asked && r > most * 1.001 + 1e-3 {
                return Err(format!("round {} is more than half of its smallest side, {}", told(r), told(most)));
            }
            if !a.holes.is_empty() {
                let (x, z) = (s.x * 0.5, s.z * 0.5);
                return a.prism(fillet(&[(-x, -z), (x, -z), (x, z), (-x, z)], r, true).p, s.y, r);
            }
            let r = a.edge(r);
            let steps = if r > 0.0 { a.enough(4, a.few(r).div_ceil(8)) } else { 0 };
            Ok(shapes::rounded_box(s, r, steps))
        },
    },
    Prim {
        name: "ball",
        params: &[("radius", Req), ("seg", Num(0.0))],
        points: false,
        make: |a| {
            let r = a.num("radius");
            Ok(lift(shapes::sphere(r, a.segments(r, 2.0 * r)?), r))
        },
    },
    Prim {
        name: "cyl",
        params: &[("radius", Req), ("height", Req), ("top", Much(-1.0)), ("round", Much(-1.0)), ("hole", Holes), ("seg", Num(0.0))],
        points: false,
        make: |a| {
            let (r, h) = (a.num("radius"), a.num("height"));
            let top = if a.num("top") < 0.0 { r } else { a.num("top") };
            let edge = if a.num("round") < 0.0 { (r.min(h) * 0.04).min(0.2) } else { a.num("round") };
            let round = Hole::round((0.0, 0.0), r);
            let hole = match &a.holes[..] {
                [] => 0.0,
                [h] if h.at == round.at && h.sunk.is_none() => h.r,
                _ if top == r => return a.prism(round.outline(a.segments(r, h.max(2.0 * r))?), h, edge),
                _ => return Err("what is narrower at the top has one plain hole, in the middle".into()),
            };
            if a.asked && hole > 0.0 && hole >= r.min(top) {
                return Err(format!("hole {} is as wide as the cylinder or wider: its radius is {}", told(hole), told(r.min(top))));
            }
            let i = hole.min(r.min(top) * 0.99);
            match i > 0.0 {
                true => a.turned(a.ring(&[(i, 0.0), (r, 0.0), (top, h), (i, h)], edge)?),
                false => a.turned(a.rounded(&[(0.0, 0.0), (r, 0.0), (top, h), (0.0, h)], edge, false)?),
            }
        },
    },
    Prim {
        // Letters standing on their line, facing the front, or sunk into a
        // slab. Thin ones laid on a surface look printed. A line that would be
        // wider than `within` is set narrower, and smaller if that is not enough.
        name: "text",
        params: &[
            ("line", Text),
            ("height", Req),
            ("depth", Much(-1.0)),
            ("round", Much(-1.0)),
            ("track", Num(0.02)),
            ("within", Much(0.0)),
            ("serif", Off),
            ("bold", Off),
            ("light", Off),
            ("flat", Off),
            ("engraved", Off),
        ],
        points: false,
        make: |a| {
            let Some(Val::Text(line)) = a.vals.get("line") else { return Err("text takes letters in quotes".into()) };
            let weight = if a.on("bold") { 1.6 } else if a.on("light") { 0.68 } else { 1.0 };
            let face = if a.on("serif") { em_type::Face::serif(weight) } else { em_type::Face::sans(weight) };
            letters::check(line, &face)?;
            let mut line = em_type::set(line, &face, a.num("track") as f64 * em_type::CAPS);
            let (mut height, sunk) = (a.num("height"), a.on("engraved"));
            if a.num("within") > 0.0 {
                let fits = (a.num("within") as f64 * em_type::CAPS / (line.width * height as f64)).min(1.0);
                let narrow = fits.max(NARROWEST);
                line.squeeze(narrow);
                height *= (fits / narrow) as f32;
            }
            let or = |name: &str, usual: f32| if a.num(name) < 0.0 { usual } else { a.num(name) };
            let depth = or("depth", if sunk { 0.06 } else { 0.15 } * height);
            // What is as thin as print has no edges that could catch light.
            let edge = if depth < 0.06 * height { 0.0 } else { (0.012 * height).min(0.2 * depth) };
            let round = or("round", edge);
            let make = if sunk { letters::engraved } else { letters::raised };
            Ok(letters::posed(make(&line, height, depth, round), a.on("flat")))
        },
    },
    Prim {
        // Water that sits on something: length and width of its foot, and how
        // high it would stand if it weighed nothing. Where that leans, it goes
        // down along x, and with a `tail` its foot narrows uphill, .5 to a
        // point. The line of its foot may be `uneven`, each `seed` in its own
        // way.
        name: "bead",
        params: &[("size", Size(3)), ("slope", Num(0.0)), ("tail", Much(0.0)), ("uneven", Much(0.0)), ("seed", Num(0.0)), ("seg", Much(0.0))],
        points: false,
        make: |a| {
            let s = a.size("size");
            let least = s.x.min(s.y).min(s.z);
            if least <= 0.0 {
                return Err("bead needs a foot and a height: bead .4,.3,.2".into());
            }
            let seg = if a.on("seg") { a.count("seg", 384)? } else { 48 };
            let shape = Bead {
                foot: [s.x, s.y],
                high: s.z,
                slope: a.num("slope"),
                deep: 0.05 * least,
                tail: a.num("tail").clamp(0.0, 1.0),
                line: beads::ragged(a.num("uneven").clamp(0.0, 0.5), a.num("seed") as u32),
            };
            beads::bead(&shape, seg).ok_or_else(|| "so much water does not hold there: a lower bead, or a larger foot".into())
        },
    },
    Prim {
        name: "disc",
        params: &[("radius", Req), ("hole", Much(0.0)), ("seg", Num(0.0))],
        points: false,
        make: |a| a.turned(vec![(a.num("radius"), 0.0), (a.num("hole"), 0.0)]),
    },
    Prim {
        name: "sheet",
        params: &[("size", Size(2))],
        points: false,
        make: |a| {
            let v = a.size("size");
            Ok(shapes::plane(v.x, v.y))
        },
    },
    Prim {
        name: "lathe",
        params: &[("shell", Much(0.0)), ("round", Much(0.0)), ("smooth", Off), ("seg", Num(0.0))],
        points: true,
        make: |a| {
            let mut p = a.pairs()?;
            if p.len() < 2 {
                return Err("lathe needs at least two points: radius,height".into());
            }
            if let Some((r, y)) = p.iter().find(|q| a.asked && q.0 < -1e-3) {
                return Err(format!("{},{} lies beyond the axis: a point of a lathe is how far from it, 0 or more, and how high", told(*r), told(*y)));
            }
            p.iter_mut().for_each(|q| q.0 = q.0.max(0.0));
            // Away from the axis at both ends it is the section of a ring.
            let ring = a.num("shell") <= 0.0 && p.len() > 2 && p[0].0.min(p[p.len() - 1].0) > 1e-3;
            a.uncrossed(&p, ring)?;
            if a.on("smooth") {
                let raw: Vec<[f32; 2]> = p.iter().map(|p| [p.0, p.1]).collect();
                p = spline(&raw, 12).into_iter().map(|[r, y]| (r.max(0.0), y)).collect();
            }
            let round = a.num("round");
            if a.num("shell") > 0.0 {
                p = shell(&a.rounded(&p, round, false)?, a.num("shell"));
            } else if ring {
                p = a.ring(&p, round)?;
            } else {
                p = a.rounded(&p, round, false)?;
            }
            a.turned(p)
        },
    },
    Prim {
        name: "extrude",
        params: &[("height", Req), ("round", Much(0.0)), ("smooth", Off), ("corner", Much(0.0)), ("hole", Holes)],
        points: true,
        make: |a| {
            let mut p = open(&a.pairs()?).to_vec();
            if p.len() < 3 {
                return Err("extrude needs at least three x,z points".into());
            }
            a.uncrossed(&p, true)?;
            if a.on("smooth") {
                let n = p.len();
                let raw: Vec<[f32; 2]> = (0..n + 5).map(|i| p[(i + n - 2) % n]).map(|q| [q.0, q.1]).collect();
                let s = spline(&raw, 10);
                p = s[20..20 + n * 10].iter().map(|q| (q[0], q[1])).collect();
            }
            a.prism(a.rounded(&p, a.num("corner"), true)?, a.num("height"), a.num("round"))
        },
    },
    Prim {
        // Its course is drawn in x,y and its width lies along z: folded cloth,
        // turning pages, straps, coils.
        name: "band",
        params: &[("width", Req), ("thick", Much(0.1)), ("smooth", Off)],
        points: true,
        make: |a| {
            let mut p = a.pairs()?;
            if p.len() < 2 {
                return Err("band needs at least two x,y points".into());
            }
            if a.on("smooth") {
                let raw: Vec<[f32; 2]> = p.iter().map(|p| [p.0, p.1]).collect();
                p = spline(&raw, 10).into_iter().map(|[x, y]| (x, y)).collect();
            }
            Ok(shapes::band(&a.outline(p), a.num("width"), a.num("thick")))
        },
    },
    Prim {
        name: "tube",
        params: &[("radius", Much(1.0)), ("flat", Much(1.0)), ("straight", Off), ("seg", Num(0.0))],
        points: true,
        make: |a| {
            let p = a.path(a.num("radius"))?;
            if p.len() < 2 {
                return Err("tube needs at least two x,y,z points".into());
            }
            let p = if a.on("straight") || a.traced || p.len() == 2 { p } else { spline3(&p, 12) };
            let r = p.iter().fold(0.0f32, |m, q| m.max(q.1));
            let seg = if a.on("seg") { a.segments(r, 2.0 * r)? } else { (12.0 + 14.0 * r.sqrt()).min(64.0) as usize };
            let seg = a.enough(seg, a.few(r));
            Ok(shapes::tube(&a.course(p), a.num("flat").max(0.01), seg, a.off(r, seg)))
        },
    },
    Prim {
        name: "height",
        params: &[("size", Size(2)), ("field", Field), ("res", Much(0.0))],
        points: false,
        make: |a| {
            let s = a.size("size");
            let f = a.fields.get("field").ok_or("height needs an expression over p, like fbm(p*.1)*5")?;
            let n = ((s.x / a.res(s.x / 512.0, limits::ridges(s.x, s.y))?) as usize).clamp(2, 4096);
            let n = a.enough(n, ((s.x / (7.0 * a.leeway)) as usize).saturating_add(16));
            let nz = ((n as f32 * s.y / s.x) as usize).clamp(2, 4096);
            let pts: Vec<V3> = (0..=nz)
                .flat_map(|j| (0..=n).map(move |i| (i, j)))
                .map(|(i, j)| v3((i as f32 / n as f32 - 0.5) * s.x, 0.0, (j as f32 / nz as f32 - 0.5) * s.y))
                .collect();
            let rows = em_base::par::map(nz + 1, |j| f.eval_points(&pts[j * (n + 1)..][..n + 1], 0.0));
            Ok(shapes::height_grid(s.x, s.y, n, nz, &rows))
        },
    },
    Prim {
        // The set of points where an expression over p is negative; a list of
        // expressions is their intersection. `cut` takes away where it is
        // positive and shows the `inner` material there.
        name: "solid",
        params: &[("size", Size(3)), ("field", Fields), ("cut", Fields), ("inner", Mat), ("res", Much(0.0))],
        points: false,
        make: |a| {
            let functions = a.functions.as_ref().ok_or("solid takes expressions over p")?;
            let size = a.size("size");
            let most = size.max_comp();
            let finest = limits::net([size.x, size.y, size.z], functions.count() + 1, functions.time());
            let res = a.res(most / 140.0, finest)?;
            // Fewer and larger cells, though not so large that a part of it is missed.
            let cells = a.enough(most / res, (most / (16.0 * a.leeway)).max(24.0));
            if a.proof && a.num("res") <= 0.0 {
                if let Some(m) = functions.probe(size)? {
                    return Ok(m);
                }
            }
            // A film has them to the last digit as they were asked for.
            if a.fewer.get() { functions.solid(size, most / cells, a.leeway) } else { functions.solid(size, res, 0.0) }
        },
    },
];

/// Every built-in shape.
pub fn all() -> impl Iterator<Item = &'static Prim> {
    PRIMS.iter().chain(FORMS).chain(BODIES).chain(PLANTS).chain(MACHINES)
}

pub fn find(name: &str) -> Option<&'static Prim> {
    all().find(|p| p.name == name)
}
