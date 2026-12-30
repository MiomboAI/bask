//! The faces, edges and corners of a solid as records of STEP [ISO 10303-42].

use super::records::{list, real, truth, Records};
use crate::curve::P2;
use crate::exact::line::Line;
use crate::exact::solid::{Edge, Face, Hull, Solid};
use crate::exact::surface::{about, across, Outline, Surface};
use crate::wide::{cross, dot, sub, unit, W3};
use std::array::from_fn;
use std::f64::consts::{PI, TAU};

/// The numbers of the faces of a solid.
pub fn faces(r: &mut Records, solid: &Solid) -> Vec<usize> {
    let corner = |p: &W3| {
        let p = r.point(*p);
        r.new(format!("VERTEX_POINT('',#{p})"))
    };
    let corners: Vec<usize> = solid.corners.iter().map(corner).collect();
    let edge = |e: &Edge| {
        let line = line(r, e, e.ends.map(|i| solid.corners[i]));
        r.new(format!("EDGE_CURVE('',#{},#{},#{line},.T.)", corners[e.ends[0]], corners[e.ends[1]]))
    };
    let edges: Vec<usize> = solid.edges.iter().map(edge).collect();
    solid.faces.iter().map(|f| face(r, solid, f, &edges)).collect()
}

/// A hull of a solid whose faces have these numbers.
pub fn hull(r: &mut Records, hull: &Hull, faces: &[usize], name: &str) -> usize {
    let own = |all: &[usize]| list(all.iter().map(|f| faces[*f]));
    if !hull.closed {
        let shell = r.new(format!("OPEN_SHELL('',{})", own(&hull.outer)));
        return r.new(format!("SHELL_BASED_SURFACE_MODEL({name},(#{shell}))"));
    }
    let outer = r.new(format!("CLOSED_SHELL('',{})", own(&hull.outer)));
    if hull.hollows.is_empty() {
        return r.new(format!("MANIFOLD_SOLID_BREP({name},#{outer})"));
    }
    let hollow = |h: &Vec<usize>| {
        let shell = r.new(format!("CLOSED_SHELL('',{})", own(h)));
        r.new(format!("ORIENTED_CLOSED_SHELL('',*,#{shell},.T.)"))
    };
    let hollows: Vec<usize> = hull.hollows.iter().map(hollow).collect();
    r.new(format!("BREP_WITH_VOIDS({name},#{outer},{})", list(hollows)))
}

fn line(r: &mut Records, edge: &Edge, [from, to]: [W3; 2]) -> usize {
    match &edge.line {
        Line::Straight => {
            let (at, way) = (r.point(from), r.way(unit(sub(to, from))));
            let way = r.one(format!("VECTOR('',#{way},1.)"));
            r.one(format!("LINE('',#{at},#{way})"))
        }
        Line::Round { middle, axis, radius } => {
            // It is measured from its first end.
            let first = sub(from, *middle);
            let place = r.place(*middle, *axis, unit(from_fn(|k| first[k] - dot(first, *axis) * axis[k])));
            r.one(format!("CIRCLE('',#{place},{})", r.length(*radius)))
        }
        Line::Broken(points) => {
            let all: Vec<usize> = points.iter().map(|p| r.point(*p)).collect();
            r.one(format!("POLYLINE('',{})", list(all)))
        }
        Line::Bent(points) => {
            // Of the four points that make it between two of these the middle ones are
            // on the way out of one and into the other.
            let mut all = vec![points[0].0];
            let mut knots = vec![0.0];
            for ((p, v), (q, w)) in points.iter().zip(&points[1..]) {
                let d = sub(*q, *p);
                let long = dot(d, d).sqrt();
                all.push(from_fn(|k| p[k] + v[k] * long / 3.0));
                all.push(from_fn(|k| q[k] - w[k] * long / 3.0));
                knots.push(knots[knots.len() - 1] + long);
            }
            all.push(points[points.len() - 1].0);
            let all: Vec<usize> = all.into_iter().map(|p| r.point(p)).collect();
            let often: Vec<&str> = (0..knots.len()).map(|k| if k == 0 || k == knots.len() - 1 { "4" } else { "2" }).collect();
            let knots: Vec<String> = knots.into_iter().map(|k| real(k, 9)).collect();
            let closed = truth(edge.ends[0] == edge.ends[1]);
            r.one(format!("B_SPLINE_CURVE_WITH_KNOTS('',3,{},.UNSPECIFIED.,{closed},.F.,({}),({}),.UNSPECIFIED.)", list(all), often.join(","), knots.join(",")))
        }
    }
}

/// Points all along an edge, but not the last of them.
fn along(solid: &Solid, (edge, ahead): (usize, bool)) -> Vec<W3> {
    let edge = &solid.edges[edge];
    let [from, to] = edge.ends.map(|i| solid.corners[i]);
    let mut points = match &edge.line {
        Line::Straight => vec![from, to],
        Line::Broken(points) => points.clone(),
        Line::Bent(points) => points.iter().map(|p| p.0).collect(),
        Line::Round { middle, axis, .. } => {
            let (x, end) = (sub(from, *middle), sub(to, *middle));
            let y = cross(*axis, x);
            let turn = if edge.ends[0] == edge.ends[1] { TAU } else { dot(end, y).atan2(dot(end, x)).rem_euclid(TAU) };
            (0..=8).map(|k| (turn * k as f64 / 8.0).sin_cos()).map(|(s, c)| from_fn(|i| middle[i] + c * x[i] + s * y[i])).collect()
        }
    };
    if !ahead {
        points.reverse();
    }
    points.pop();
    points
}

fn face(r: &mut Records, solid: &Solid, f: &Face, edges: &[usize]) -> usize {
    let mut loops: Vec<(Vec<W3>, usize)> = vec![];
    for l in &f.loops {
        let points = l.iter().flat_map(|e| along(solid, *e)).collect();
        let all: Vec<usize> = l.iter().map(|(e, ahead)| r.new(format!("ORIENTED_EDGE('',*,*,#{},{})", edges[*e], truth(*ahead)))).collect();
        loops.push((points, r.new(format!("EDGE_LOOP('',{})", list(all)))));
    }
    // All of a ball or a ring has a point of it for its edges.
    let alone = if loops.is_empty() { Some(f.surface.some()) } else { tip(&f.surface, loops.iter().map(|l| &l.0[..])) };
    if let Some(p) = alone {
        let p = r.point(p);
        let p = r.new(format!("VERTEX_POINT('',#{p})"));
        loops.push((vec![], r.new(format!("VERTEX_LOOP('',#{p})"))));
    }
    // In a plane one goes around all the others, and that against the clock.
    let area = |l: &(Vec<W3>, usize), up: W3| l.0.windows(2).map(|w| dot(cross(sub(w[0], l.0[0]), sub(w[1], l.0[0])), up)).sum::<f64>();
    let outer = match f.surface {
        Surface::Flat { up, .. } => (0..loops.len()).max_by(|&a, &b| area(&loops[a], up).total_cmp(&area(&loops[b], up))),
        Surface::Round { .. } => None,
    };
    let bounds: Vec<usize> = loops.iter().enumerate().map(|(k, l)| r.new(format!("{}('',#{},.T.)", if outer == Some(k) { "FACE_OUTER_BOUND" } else { "FACE_BOUND" }, l.1))).collect();
    let points: Vec<W3> = loops.into_iter().flat_map(|l| l.0).collect();
    let (surface, outwards) = surface(r, &f.surface, &points);
    r.new(format!("ADVANCED_FACE('',{},#{surface},{})", list(bounds), truth(outwards)))
}

/// Where a cone ends, if a face with these loops has that point within.
fn tip<'a>(s: &Surface, loops: impl Iterator<Item = &'a [W3]>) -> Option<W3> {
    let Surface::Round { at, axis, outline: Outline::Line { lean, far }, .. } = *s else { return None };
    let along = Some(far / lean.sin()).filter(|a| a.is_finite())?;
    let mut turns = 0.0;
    for l in loops {
        let ways: Vec<(P2, W3)> = l.iter().map(|p| about(at, axis, *p)).collect();
        for ((a, u), (_, v)) in ways.iter().zip(ways.iter().cycle().skip(1)) {
            // An edge goes through it.
            if a[0] < 1e-6 * far.abs() {
                return None;
            }
            turns += dot(cross(*u, *v), axis).atan2(dot(*u, *v));
        }
    }
    (turns.abs() > PI).then(|| from_fn(|k| at[k] + along * axis[k]))
}

/// A surface and whether it looks outwards by itself, as a cylinder does if it is
/// not that of a hole. `points` are on the edges of the face that lies in it.
fn surface(r: &mut Records, s: &Surface, points: &[W3]) -> (usize, bool) {
    let (at, axis, outline, hollow) = match *s {
        Surface::Flat { at, up } => {
            let place = r.place(points.first().copied().unwrap_or(at), up, across(up)[0]);
            return (r.one(format!("PLANE('',#{place})")), true);
        }
        Surface::Round { at, axis, outline, hollow } => (at, axis, outline, hollow),
    };
    // It is measured around from somewhere: best from behind the face.
    let behind = |at: W3, axis: W3| {
        let sum = points.iter().map(|p| about(at, axis, *p).1).fold([0.0; 3], |s, w| from_fn(|k| s[k] - w[k]));
        if dot(sum, sum) > 1e-2 * (points.len() * points.len()) as f64 { unit(sum) } else { across(axis)[0] }
    };
    let placed = |r: &mut Records, along: f64, axis: W3| {
        let at = from_fn(|k| at[k] + along * axis[k]);
        r.place(at, axis, behind(at, axis))
    };
    let ends = |axis: W3| points.iter().map(|p| about(at, axis, *p).0).collect::<Vec<_>>();
    let foot = |axis: W3| ends(axis).iter().map(|e| e[1]).fold(f64::INFINITY, f64::min);
    let record = match outline {
        Outline::Line { lean, far } if lean == 0.0 => format!("CYLINDRICAL_SURFACE('',#{},{})", placed(r, foot(axis), axis), r.length(far)),
        Outline::Line { lean, .. } => {
            // It is told by how wide it is at a place, and gets wider from there on.
            let axis = if lean > 0.0 { axis.map(|c| -c) } else { axis };
            let [out, along] = ends(axis).into_iter().fold([0.0, 0.0], |a, b| if b[0] > a[0] { b } else { a });
            format!("CONICAL_SURFACE('',#{},{},{})", placed(r, along, axis), r.length(out), real(lean.abs(), 9))
        }
        Outline::Arc { out, along, radius } if out < radius => {
            // A ball stands any way: so that its poles are not on the face.
            let middle: W3 = from_fn(|k| at[k] + along * axis[k]);
            let sum = points.iter().map(|p| sub(*p, middle)).fold([0.0; 3], |s, w| from_fn(|k| s[k] + w[k] / radius));
            let aside = dot(sum, sum) > 0.1 * (points.len() * points.len()).max(1) as f64;
            let place = if aside { r.place(middle, across(unit(sum))[0], unit(sum).map(|c| -c)) } else { r.place(middle, axis, across(axis)[0]) };
            format!("SPHERICAL_SURFACE('',#{place},{})", r.length(radius))
        }
        Outline::Arc { out, along, radius } => format!("TOROIDAL_SURFACE('',#{},{},{})", placed(r, along, axis), r.length(out), r.length(radius)),
    };
    (r.one(record), !hollow)
}
