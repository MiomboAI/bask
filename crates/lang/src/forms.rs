//! Built-in shapes that outlines and points make: an outline carried along a way,
//! one that becomes another, and the hull of whatever there is.

use crate::ast::{Cmd, Span};
use crate::build::{Builder, Names};
use crate::error::{Error, Result};
use crate::group::Group;
use crate::place::Place;
use crate::prims::D::*;
use crate::prims::{open, Args, Prim};
use crate::sizes::told;
use em_base::{hash, v3, V3};
use em_geo::hull::hull;
use em_geo::loft::loft;
use em_geo::profile::{spline, P2};
use em_geo::sweep::{sweep, Fault};

/// Heads points, or a block of things.
pub(crate) const HULL: &str = "hull";

pub const FORMS: &[Prim] = &[
    Prim {
        // Pairs are the corners of the outline, x to the right and y up for one who
        // goes along; points in space are the way, a fourth number how large it is
        // there. A way that ends where it began is a frame.
        name: "sweep",
        params: &[("corner", Much(0.0)), ("smooth", Off), ("hole", Holes), ("seg", Num(0.0))],
        points: true,
        make: |a| {
            let outline: Vec<P2> = a.points.iter().filter(|p| p.len() == 2).map(|p| (p[0], p[1])).collect();
            let way = |p: &Vec<f32>| [p[0], p[1], p[2], p.get(3).copied().unwrap_or(1.0)];
            let mut path: Vec<[f32; 4]> = a.points.iter().filter(|p| p.len() > 2).map(way).collect();
            if open(&outline).len() < 3 || path.iter().all(|p| p[..3] == path[0][..3]) {
                return Err("sweep takes the corners x,y of an outline, three at least, and its way x,y,z: sweep 0,0 2,0 2,1 0,0,0 9,0,0 9,5,0".into());
            }
            if a.on("smooth") {
                path = spline(&path, 12);
            }
            if a.holes.iter().any(|h| h.sunk.is_some()) {
                return Err("what is carried along a way has no top for the head of a screw: sunk goes with box, cyl and extrude".into());
            }
            a.uncrossed(open(&outline), true)?;
            let outline = a.rounded(open(&outline), a.num("corner"), true)?;
            let path: Vec<(V3, f32)> = path.into_iter().map(|[x, y, z, k]| (v3(x, y, z), k.max(0.0))).collect();
            let reach = outline.iter().map(|p| p.0.hypot(p.1)).fold(0.0, f32::max);
            let holes = a.outlines(&outline)?;
            let (outline, path) = (a.outline(outline), a.course(path));
            let (mesh, fault) = sweep(&outline, &holes, &path, a.off(reach, a.segments(reach, 2.0 * reach)?));
            a.sure(fault.is_none())?;
            let wrong = match fault {
                Some(Fault::Hole(0)) => Some("the outline crosses itself".into()),
                Some(Fault::Hole(k)) => a.stray(k),
                Some(Fault::Bend(p)) => {
                    Some(format!("after {},{},{} the way turns more tightly than the outline is wide: a side of it would run back", told(p.x), told(p.y), told(p.z)))
                }
                None => None,
            };
            wrong.filter(|_| a.asked).map_or(Ok(mesh), Err)
        },
    },
    Prim {
        // The corners of an outline all have the same height; the next height
        // begins the next outline. One corner is a tip, two are a ridge.
        name: "loft",
        params: &[("corner", Much(0.0)), ("smooth", Off)],
        points: true,
        make: |a| {
            let mut levels: Vec<(f32, Vec<P2>)> = vec![];
            for p in a.places()? {
                match levels.last_mut().filter(|l| (l.0 - p.y).abs() < 1e-4) {
                    Some(level) => level.1.push((p.x, p.z)),
                    None => levels.push((p.y, vec![(p.x, p.z)])),
                }
            }
            if levels.len() < 2 || levels.iter().all(|l| l.1.len() < 3) {
                return Err("loft goes from outline to outline, or to a tip: x,y,z for each corner, and those of one outline have the same y".into());
            }
            for (y, o) in levels.iter_mut().filter(|l| l.1.len() > 2) {
                a.uncrossed(open(o), true).map_err(|e| format!("at height {}, {e}", told(*y)))?;
                *o = a.rounded(open(o), a.num("corner"), true)?;
            }
            loft(&levels, a.on("smooth")).map_err(|k| format!("the outline at height {} crosses itself", told(levels[k].0)))
        },
    },
    Prim {
        name: HULL,
        params: &[],
        points: true,
        make: |a| tight(&a.places()?),
    },
];

impl Builder<'_> {
    /// The hull of all that stands below its line, and of the points in it. It is
    /// made of what the first of these is made of.
    pub(crate) fn hulled(&mut self, c: &Cmd, at: Span, names: &Names) -> Result<(Group, Place)> {
        let got = self.arguments(HULL, &[], true, &c.args, names)?;
        let all = self.dressed(HULL, &got, |b| Ok(b.block(&c.body, None, &mut Names::new())))?;
        let failed = |msg| Error { span: at, msg };
        let mut points = Args { points: got.points, ..Args::default() }.places().map_err(failed)?;
        points.extend(all.solids().flat_map(|(p, xf)| p.shape.mesh.p.iter().map(move |q| xf.point(*q))));
        let mats = all.pieces.first().map_or(vec![], |p| vec![p.mats[0].clone()]);
        let key = points.iter().flat_map(|p| [p.x, p.y, p.z]).fold(hash::bytes64(HULL.as_bytes()), |k, v| hash::combine64(k, v.to_bits() as u64));
        let shape = self.shape(key, &mats, || Ok((tight(&points)?, false))).map_err(failed)?;
        Ok((self.piece(shape, mats.into()), got.place))
    }
}

impl Args {
    /// Points in space.
    fn places(&self) -> std::result::Result<Vec<V3>, String> {
        let one = |p: &Vec<f32>| match p[..] {
            [x, y, z] => Ok(v3(x, y, z)),
            _ => Err("points here are x,y,z".to_string()),
        };
        self.points.iter().map(one).collect()
    }
}

fn tight(points: &[V3]) -> std::result::Result<em_geo::Mesh, String> {
    hull(points).ok_or_else(|| "hull goes around four points at least that do not all lie in one plane, or around the things below it".into())
}
