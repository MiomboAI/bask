//! Built-in shapes. Like every object they stand on y = 0, centred in x, z.

use crate::holes::Hole;
use crate::letters;
use crate::plants::PLANTS;
use crate::value::Val;
use em_base::{v3, Aabb, Xf, V3};
use em_field::{at_point, Program};
use em_geo::profile::{fillet, shell, spline, spline3, P2};
use em_geo::beads::{self, Bead};
use em_geo::{nets, shapes, Mesh};
use std::collections::HashMap;

/// Default of a parameter.
#[derive(Copy, Clone)]
pub enum D {
    /// A number that must be given.
    Req,
    /// One to three lengths, which must be given.
    Size,
    /// Letters, which must be given.
    Text,
    Num(f32),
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
#[derive(Default)]
pub struct Args {
    pub vals: HashMap<String, Val>,
    pub points: Vec<Vec<f32>>,
    pub holes: Vec<Hole>,
    /// The points lie close together and need no smoothing.
    pub traced: bool,
    /// The film itself asks for it and is told what cannot be. What the
    /// library is made of gives way instead: a cup of any size is a cup.
    pub asked: bool,
    /// For a quick sketch, in which nobody looks at an edge from close by.
    pub coarse: bool,
    pub fields: HashMap<String, Program>,
}

impl Args {
    pub(crate) fn num(&self, n: &str) -> f32 {
        self.vals.get(n).and_then(|v| v.num()).unwrap_or(0.0)
    }
    /// A whole number up to `most`.
    pub(crate) fn count(&self, n: &str, most: usize) -> usize {
        ((self.num(n) + 0.5).max(0.0) as usize).min(most)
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
    pub(crate) fn path(&self, radius: f32) -> Result<Vec<(V3, f32)>, String> {
        self.points
            .iter()
            .map(|p| match p[..] {
                [x, y, z] => Ok((v3(x, y, z), radius)),
                [x, y, z, r] => Ok((v3(x, y, z), r)),
                _ => Err("path points are x,y,z or x,y,z,radius".to_string()),
            })
            .collect()
    }
    /// Segments for a round thing of radius `r`: fine enough for close-ups,
    /// unless it is only sketched.
    fn segments(&self, r: f32) -> Result<usize, String> {
        match self.num("seg") {
            0.0 => Ok(((64.0 + 24.0 * r.max(0.0).sqrt()).min(256.0) * if self.coarse { 0.4 } else { 1.0 }) as usize),
            n if self.asked && !(3.0..=1024.0).contains(&n) => Err(format!("seg {n}: what is round has 3 to 1024 sides")),
            n => Ok((n as usize).clamp(3, 1024)),
        }
    }
    /// What stands on `outline`, less the holes in it.
    fn prism(&self, outline: &[P2], height: f32, round: f32) -> Result<Mesh, String> {
        let holes = self.holes.iter().map(|h| Ok(h.outline(self.segments(h.r)?))).collect::<Result<Vec<_>, String>>()?;
        let (mesh, fault) = shapes::pierced(outline, &holes, height, round);
        match fault.filter(|_| self.asked).and_then(|k| self.holes.get(k.checked_sub(1)?)) {
            Some(h) => Err(format!("the hole at {},{} runs over the edge or into another one, or lies outside", short(h.at[0].0), short(h.at[0].1))),
            None => Ok(mesh),
        }
    }
    /// Lengths that are there have to be more than nothing, or nothing for the
    /// moment, as while something grows.
    fn lengths(&self, params: &[(&str, D)]) -> Result<(), String> {
        let all = params.iter().filter(|p| matches!(p.1, D::Req | D::Size));
        let bad = |n: &str| self.vals.get(n).and_then(|v| v.nums()).unwrap_or_default().into_iter().find(|v| *v < -1e-3 || v.is_nan());
        match all.filter_map(|p| Some((p.0, bad(p.0)?))).next() {
            Some((n, v)) if self.asked => Err(format!("{n} is {}: a length is more than 0", short(v))),
            _ => Ok(()),
        }
    }
    /// Make it, unless it cannot be.
    pub fn make(&self, p: &Prim) -> Result<Mesh, String> {
        self.lengths(p.params)?;
        (p.make)(self)
    }
}

/// How far letters may be pressed together before they look it.
const NARROWEST: f64 = 0.7;

/// A number as one would write it down.
fn short(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

fn lift(mut m: Mesh, y: f32) -> Mesh {
    m.transform(&Xf::translate(v3(0.0, y, 0.0)));
    m
}

use D::*;

pub const PRIMS: &[Prim] = &[
    Prim {
        name: "box",
        params: &[("size", Size), ("round", Num(-1.0)), ("hole", Holes)],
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
                return Err(format!("round {} is more than half of its smallest side, {}", short(r), short(most)));
            }
            if !a.holes.is_empty() {
                let (x, z) = (s.x * 0.5, s.z * 0.5);
                return a.prism(&fillet(&[(-x, -z), (x, -z), (x, z), (-x, z)], r, true), s.y, r);
            }
            Ok(shapes::rounded_box(s, r, 4))
        },
    },
    Prim {
        name: "ball",
        params: &[("radius", Req), ("seg", Num(0.0))],
        points: false,
        make: |a| {
            let r = a.num("radius");
            Ok(lift(shapes::sphere(r, a.segments(r)?), r))
        },
    },
    Prim {
        name: "cyl",
        params: &[("radius", Req), ("height", Req), ("top", Num(-1.0)), ("round", Num(-1.0)), ("hole", Holes), ("seg", Num(0.0))],
        points: false,
        make: |a| {
            let (r, h) = (a.num("radius"), a.num("height"));
            let top = if a.num("top") < 0.0 { r } else { a.num("top") };
            let edge = if a.num("round") < 0.0 { (r.min(h) * 0.04).min(0.2) } else { a.num("round") };
            let round = Hole { at: vec![(0.0, 0.0)], r };
            let hole = match &a.holes[..] {
                [] => 0.0,
                [h] if h.at == round.at => h.r,
                _ if top == r => return a.prism(&round.outline(a.segments(r)?), h, edge),
                _ => return Err("what is narrower at the top has one hole, in the middle".into()),
            };
            if a.asked && hole > 0.0 && hole >= r.min(top) {
                return Err(format!("hole {} is as wide as the cylinder or wider: its radius is {}", short(hole), short(r.min(top))));
            }
            // With a hole the outline starts and ends halfway up its wall.
            let i = hole.min(r.min(top) * 0.99);
            let p = match i > 0.0 {
                true => vec![(i, h * 0.5), (i, 0.0), (r, 0.0), (top, h), (i, h), (i, h * 0.5)],
                false => vec![(0.0, 0.0), (r, 0.0), (top, h), (0.0, h)],
            };
            Ok(shapes::lathe(&fillet(&p, edge, false), a.segments(r)?))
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
            ("depth", Num(-1.0)),
            ("round", Num(-1.0)),
            ("track", Num(0.02)),
            ("within", Num(0.0)),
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
        params: &[("size", Size), ("slope", Num(0.0)), ("tail", Num(0.0)), ("uneven", Num(0.0)), ("seed", Num(0.0)), ("seg", Num(0.0))],
        points: false,
        make: |a| {
            let s = a.size("size");
            let least = s.x.min(s.y).min(s.z);
            if least <= 0.0 {
                return Err("bead needs a foot and a height: bead .4,.3,.2".into());
            }
            let seg = if a.on("seg") { a.count("seg", 384) } else { 48 };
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
        params: &[("radius", Req), ("hole", Num(0.0)), ("seg", Num(0.0))],
        points: false,
        make: |a| Ok(shapes::lathe(&[(a.num("radius"), 0.0), (a.num("hole"), 0.0)], a.segments(a.num("radius"))?)),
    },
    Prim {
        name: "sheet",
        params: &[("size", Size)],
        points: false,
        make: |a| {
            let v = a.size("size");
            Ok(shapes::plane(v.x, v.y))
        },
    },
    Prim {
        name: "lathe",
        params: &[("shell", Num(0.0)), ("round", Num(0.0)), ("smooth", Off), ("seg", Num(0.0))],
        points: true,
        make: |a| {
            let mut p = a.pairs()?;
            if p.len() < 2 {
                return Err("lathe needs at least two points: radius,height".into());
            }
            if a.on("smooth") {
                let raw: Vec<[f32; 2]> = p.iter().map(|p| [p.0, p.1]).collect();
                p = spline(&raw, 12).into_iter().map(|[r, y]| (r.max(0.0), y)).collect();
            }
            let (first, last) = (p[0], p[p.len() - 1]);
            if a.num("shell") > 0.0 {
                p = shell(&fillet(&p, a.num("round"), false), a.num("shell"));
            } else {
                // Away from the axis at both ends it is the section of a ring.
                if p.len() > 2 && first.0.min(last.0) > 1e-3 && first != last {
                    p.push(first);
                }
                p = fillet(&p, a.num("round"), false);
            }
            let r = p.iter().fold(0.0f32, |m, q| m.max(q.0));
            Ok(shapes::lathe(&p, a.segments(r)?))
        },
    },
    Prim {
        name: "extrude",
        params: &[("height", Req), ("round", Num(0.0)), ("smooth", Off), ("corner", Num(0.0)), ("hole", Holes)],
        points: true,
        make: |a| {
            let mut p = a.pairs()?;
            if p.len() > 1 && (p[0].0 - p[p.len() - 1].0).hypot(p[0].1 - p[p.len() - 1].1) < 1e-4 {
                p.pop();
            }
            if p.len() < 3 {
                return Err("extrude needs at least three x,z points".into());
            }
            if a.on("smooth") {
                let n = p.len();
                let raw: Vec<[f32; 2]> = (0..n + 5).map(|i| p[(i + n - 2) % n]).map(|q| [q.0, q.1]).collect();
                let s = spline(&raw, 10);
                p = s[20..20 + n * 10].iter().map(|q| (q[0], q[1])).collect();
            }
            a.prism(&fillet(&p, a.num("corner"), true), a.num("height"), a.num("round"))
        },
    },
    Prim {
        // Its course is drawn in x,y and its width lies along z: folded cloth,
        // turning pages, straps, coils.
        name: "band",
        params: &[("width", Req), ("thick", Num(0.1)), ("smooth", Off)],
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
            Ok(shapes::band(&p, a.num("width"), a.num("thick")))
        },
    },
    Prim {
        name: "tube",
        params: &[("radius", Num(1.0)), ("flat", Num(1.0)), ("straight", Off), ("seg", Num(0.0))],
        points: true,
        make: |a| {
            let p = a.path(a.num("radius"))?;
            if p.len() < 2 {
                return Err("tube needs at least two x,y,z points".into());
            }
            let p = if a.on("straight") || a.traced || p.len() == 2 { p } else { spline3(&p, 12) };
            let r = p.iter().fold(0.0f32, |m, q| m.max(q.1));
            let seg = if a.num("seg") > 0.0 { a.num("seg") as usize } else { (12.0 + 14.0 * r.sqrt()).min(64.0) as usize };
            Ok(shapes::tube(&p, a.num("flat").max(0.01), seg))
        },
    },
    Prim {
        name: "height",
        params: &[("size", Size), ("field", Field), ("res", Num(0.0))],
        points: false,
        make: |a| {
            let s = a.size("size");
            let f = a.fields.get("field").ok_or("height needs an expression over p, like fbm(p*.1)*5")?;
            let n = if a.num("res") > 0.0 { (s.x / a.num("res")) as usize } else { 512 }.clamp(2, 4096);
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
        params: &[("size", Size), ("field", Fields), ("cut", Fields), ("inner", Mat), ("res", Num(0.0))],
        points: false,
        make: |a| {
            let s = a.size("size");
            let body = a.fields.get("field").ok_or("solid needs an expression over p that is negative inside")?;
            let cut = a.fields.get("cut");
            let all = body.outputs() + cut.map_or(0, |c| c.outputs());
            if all >= nets::PARTS {
                return Err(format!("solid takes {} expressions, not {all}: max(a,b) is where both are, min(a,b) where one of them is", nets::PARTS - 1));
            }
            let res = if a.num("res") > 0.0 { a.num("res") } else { s.x.max(s.y).max(s.z) / 140.0 };
            let half = v3(s.x * 0.5, 0.0, s.z * 0.5);
            let b = Aabb::new(-half, half + v3(0.0, s.y, 0.0));
            let mut m = nets::surface(b, res, &|p: &[V3]| {
                let at = |i, k: usize| at_point(i, p[k], 0.0);
                let mut parts = body.eval(p.len(), at);
                parts.extend(cut.map(|c| c.eval(p.len(), at)).unwrap_or_default());
                parts
            });
            if m.tri.is_empty() {
                return Err("solid is empty: the expression is never negative within its size".into());
            }
            m.slot.iter_mut().for_each(|s| *s = (*s as usize >= body.outputs()) as u8);
            Ok(m)
        },
    },
];

/// Every built-in shape.
pub fn all() -> impl Iterator<Item = &'static Prim> {
    PRIMS.iter().chain(PLANTS)
}

pub fn find(name: &str) -> Option<&'static Prim> {
    all().find(|p| p.name == name)
}
