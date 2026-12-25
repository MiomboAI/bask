//! Built-in shapes. Like every object they stand on y = 0, centred in x, z.

use crate::plants::PLANTS;
use crate::value::Val;
use em_base::{v3, Aabb, Xf, V3};
use em_field::{at_point, Program};
use em_geo::profile::{fillet, shell, spline, spline3, P2};
use em_geo::{nets, shapes, Mesh};
use std::collections::HashMap;

/// Default of a parameter.
#[derive(Copy, Clone)]
pub enum D {
    /// Must be given.
    Req,
    Num(f32),
    /// A switch, off unless named.
    Off,
    /// An expression over `p`, compiled rather than evaluated.
    Field,
    /// A second material, for mesh slot 1.
    Mat,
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
    /// The points lie close together and need no smoothing.
    pub traced: bool,
    pub fields: HashMap<String, Program>,
}

impl Args {
    pub(crate) fn num(&self, n: &str) -> f32 {
        self.vals.get(n).and_then(|v| v.num()).unwrap_or(0.0)
    }
    fn on(&self, n: &str) -> bool {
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
    fn path(&self, radius: f32) -> Result<Vec<(V3, f32)>, String> {
        self.points
            .iter()
            .map(|p| match p[..] {
                [x, y, z] => Ok((v3(x, y, z), radius)),
                [x, y, z, r] => Ok((v3(x, y, z), r)),
                _ => Err("path points are x,y,z or x,y,z,radius".to_string()),
            })
            .collect()
    }
    /// Segments for a round thing of radius `r`: fine enough for close-ups.
    fn segments(&self, r: f32) -> usize {
        match self.num("seg") as usize {
            0 => (64.0 + 24.0 * r.max(0.0).sqrt()).min(256.0) as usize,
            n => n.clamp(3, 1024),
        }
    }
}

fn lift(mut m: Mesh, y: f32) -> Mesh {
    m.transform(&Xf::translate(v3(0.0, y, 0.0)));
    m
}

/// Solid letters with capitals of the given height: upright, or lying on
/// their backs.
fn lettering(line: &em_type::Line, height: f32, depth: f32, round: f32, lying: bool) -> Mesh {
    let k = height / em_type::CAPS as f32;
    let mut all = Mesh::default();
    for glyph in &line.glyphs {
        // Extrusion works on the ground, where the page runs towards the eye.
        let page = |l: &em_type::Loop| -> Vec<P2> { l.iter().map(|p| ((p.0 - 0.5 * line.width) as f32 * k, p.1 as f32 * -k)).collect() };
        let (solids, holes): (Vec<_>, Vec<_>) = glyph.iter().partition(|l| em_type::area(l) > 0.0);
        for s in solids {
            let own: Vec<Vec<P2>> = holes.iter().filter(|h| em_type::contains(s, h[0])).map(|h| page(h)).collect();
            all.append(&shapes::extrude(&page(s), &own, depth, round));
        }
    }
    if !lying {
        all.transform(&Xf::rotate(V3::X, std::f32::consts::FRAC_PI_2));
    }
    let b = all.bounds();
    all.transform(&Xf::translate(v3(0.0, -b.lo.y, -0.5 * (b.lo.z + b.hi.z))));
    all
}

use D::*;

pub const PRIMS: &[Prim] = &[
    Prim {
        name: "box",
        params: &[("size", Req), ("round", Num(-1.0))],
        points: false,
        make: |a| {
            let s = a.size("size");
            // Nothing real has a perfectly sharp edge.
            let r = match a.num("round") {
                r if r < 0.0 => (s.x.min(s.y).min(s.z) * 0.04).min(0.3),
                r => r,
            };
            Ok(shapes::rounded_box(s, r, 4))
        },
    },
    Prim {
        name: "ball",
        params: &[("radius", Req), ("seg", Num(0.0))],
        points: false,
        make: |a| {
            let r = a.num("radius");
            Ok(lift(shapes::sphere(r, a.segments(r)), r))
        },
    },
    Prim {
        name: "cyl",
        params: &[("radius", Req), ("height", Req), ("top", Num(-1.0)), ("round", Num(-1.0)), ("hole", Num(0.0)), ("seg", Num(0.0))],
        points: false,
        make: |a| {
            let (r, h) = (a.num("radius"), a.num("height"));
            let top = if a.num("top") < 0.0 { r } else { a.num("top") };
            let edge = if a.num("round") < 0.0 { (r.min(h) * 0.04).min(0.2) } else { a.num("round") };
            // With a hole the outline starts and ends halfway up its wall.
            let i = a.num("hole").min(r.min(top) * 0.99);
            let p = match i > 0.0 {
                true => vec![(i, h * 0.5), (i, 0.0), (r, 0.0), (top, h), (i, h), (i, h * 0.5)],
                false => vec![(0.0, 0.0), (r, 0.0), (top, h), (0.0, h)],
            };
            Ok(shapes::lathe(&fillet(&p, edge, false), a.segments(r)))
        },
    },
    Prim {
        // Letters standing on their line, facing the front. Thin ones laid
        // on a surface look printed, thicker ones cut out.
        name: "text",
        params: &[
            ("line", Req),
            ("height", Req),
            ("depth", Num(-1.0)),
            ("round", Num(-1.0)),
            ("track", Num(0.02)),
            ("serif", Off),
            ("bold", Off),
            ("light", Off),
            ("flat", Off),
        ],
        points: false,
        make: |a| {
            let Some(Val::Word(line)) = a.vals.get("line") else { return Err("text needs its letters in quotes: text \"OPEN\" 12".into()) };
            let weight = if a.on("bold") { 1.6 } else if a.on("light") { 0.68 } else { 1.0 };
            let face = if a.on("serif") { em_type::Face::serif(weight) } else { em_type::Face::sans(weight) };
            let height = a.num("height");
            let depth = if a.num("depth") < 0.0 { 0.15 * height } else { a.num("depth") };
            let round = if a.num("round") < 0.0 { (0.012 * height).min(0.2 * depth) } else { a.num("round") };
            Ok(lettering(&em_type::set(line, &face, a.num("track") as f64 * em_type::CAPS), height, depth, round, a.on("flat")))
        },
    },
    Prim {
        name: "disc",
        params: &[("radius", Req), ("hole", Num(0.0)), ("seg", Num(0.0))],
        points: false,
        make: |a| Ok(shapes::lathe(&[(a.num("radius"), 0.0), (a.num("hole"), 0.0)], a.segments(a.num("radius")))),
    },
    Prim {
        name: "sheet",
        params: &[("size", Req)],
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
            Ok(shapes::lathe(&p, a.segments(r)))
        },
    },
    Prim {
        name: "extrude",
        params: &[("height", Req), ("round", Num(0.0)), ("smooth", Off), ("corner", Num(0.0)), ("hole", Num(0.0))],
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
            let p = fillet(&p, a.num("corner"), true);
            let r = a.num("hole");
            let turn = std::f32::consts::TAU / a.segments(r) as f32;
            let round = (0..a.segments(r)).map(|i| turn * i as f32).map(|a| (r * a.sin(), r * a.cos()));
            let hole = (r > 0.0).then(|| round.collect());
            Ok(shapes::extrude(&p, hole.as_slice(), a.num("height"), a.num("round")))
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
        params: &[("size", Req), ("field", Field), ("res", Num(0.0))],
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
        params: &[("size", Req), ("field", Field), ("cut", Field), ("inner", Mat), ("res", Num(0.0))],
        points: false,
        make: |a| {
            let s = a.size("size");
            let body = a.fields.get("field").ok_or("solid needs an expression over p that is negative inside")?;
            let cut = a.fields.get("cut");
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
