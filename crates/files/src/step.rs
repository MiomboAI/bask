//! STEP [ISO 10303-214] of a model by its true faces, in millimetres with z up.
//! Flat faces are planes and round ones cylinders, cones, balls and rings, and what was
//! swept or bent has smooth ones that poles pull into their shape. Copies of a thing are one
//! there, and everything has its name and colour.

mod brep;
mod records;

use crate::exact::{Exact, Piece, Placed};
use crate::space::PRINTED;
use crate::stuff::{shown, Stuff};
use em_base::Xf;
use em_body::curve::NEAR;
use em_body::wide::wide;
use records::{list, real, text, Records};
use std::collections::HashMap;
use std::fmt::Write;

/// Of a millimetre, for where things are.
const DIGITS: usize = 6;

pub fn step(exact: &Exact) -> Vec<u8> {
    let mut file = File::new(exact.pieces.iter().map(|p| p.solid.near).fold(NEAR, f64::max));
    let looks: Vec<usize> = exact.stuffs.iter().map(|s| file.look(s)).collect();
    let pieces: Vec<Product> = exact.pieces.iter().map(|p| file.piece(p, &looks)).collect();
    // One thing by itself needs nothing to hold it.
    if !matches!(&exact.parts[..], [p] if p.piece.is_some() && p.xf == Xf::ID) {
        file.tree(exact, &pieces);
    }
    let styled = list(file.styled);
    file.records.new(format!("MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',{styled},#{})", file.context));
    let mut out = String::from("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n");
    let _ = writeln!(out, "FILE_NAME({},'',(''),(''),'em {}','','');", text(&exact.name), env!("CARGO_PKG_VERSION"));
    out.push_str("FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));\nENDSEC;\nDATA;\n");
    file.records.write(&mut out);
    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    out.into_bytes()
}

/// What has a name and a shape: numbers of its definition, of its shape, and of the
/// place that this is told from.
struct Product {
    definition: usize,
    shape: usize,
    origin: usize,
}

struct File {
    records: Records,
    /// What products are: parts of machines, and designs of them.
    kind: usize,
    stage: usize,
    /// Millimetres, and how exact all of it is.
    context: usize,
    products: usize,
    styled: Vec<usize>,
}

impl File {
    /// Of a model whose lines are `near` to where they are said to be, cm.
    fn new(near: f64) -> File {
        let mut r = Records::default();
        r.digits = DIGITS;
        let field = r.new("APPLICATION_CONTEXT('core data for automotive mechanical design processes')".into());
        r.new(format!("APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{field})"));
        let kind = r.new(format!("PRODUCT_CONTEXT('',#{field},'mechanical')"));
        let stage = r.new(format!("PRODUCT_DEFINITION_CONTEXT('part definition',#{field},'design')"));
        let length = r.new("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".into());
        let angle = r.new("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))".into());
        let solid = r.new("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())".into());
        let exact = r.new(format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({}),#{length},'distance_accuracy_value','')", r.length(near)));
        let context = r.new(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{exact}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{length},#{angle},#{solid}))REPRESENTATION_CONTEXT('','3D'))"));
        File { records: r, kind, stage, context, products: 0, styled: vec![] }
    }

    /// How a stuff looks.
    fn look(&mut self, stuff: &Stuff) -> usize {
        let r = &mut self.records;
        let [red, green, blue] = shown(stuff.plain()).map(|c| real(c, 4));
        let colour = r.new(format!("COLOUR_RGB({},{red},{green},{blue})", text(&stuff.name)));
        let fill = r.new(format!("FILL_AREA_STYLE_COLOUR('',#{colour})"));
        let fill = r.new(format!("FILL_AREA_STYLE('',(#{fill}))"));
        let mut all = vec![r.new(format!("SURFACE_STYLE_FILL_AREA(#{fill})"))];
        if stuff.alpha() < 1.0 {
            let clear = r.new(format!("SURFACE_STYLE_TRANSPARENT({})", real(1.0 - stuff.alpha() as f64, 4)));
            all.push(r.new(format!("SURFACE_STYLE_RENDERING_WITH_PROPERTIES(.NORMAL_SHADING.,#{colour},(#{clear}))")));
        }
        let side = r.new(format!("SURFACE_SIDE_STYLE('',{})", list(all)));
        let both = r.new(format!("SURFACE_STYLE_USAGE(.BOTH.,#{side})"));
        r.new(format!("PRESENTATION_STYLE_ASSIGNMENT((#{both}))"))
    }

    /// A product, with a shape of this kind that has these things in it.
    fn product(&mut self, name: &str, kind: &str, holds: impl IntoIterator<Item = usize>) -> Product {
        self.products += 1;
        let r = &mut self.records;
        let origin = r.placed([0.0; 3], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]);
        let origin = r.new(origin);
        let shape = r.new(format!("{kind}({},{},#{})", text(name), list([origin].into_iter().chain(holds)), self.context));
        let product = r.new(format!("PRODUCT('{}',{},'',(#{}))", self.products, text(name), self.kind));
        r.new(format!("PRODUCT_RELATED_PRODUCT_CATEGORY('part','',(#{product}))"));
        let version = r.new(format!("PRODUCT_DEFINITION_FORMATION('','',#{product})"));
        let definition = r.new(format!("PRODUCT_DEFINITION('design','',#{version},#{})", self.stage));
        let own = r.new(format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
        r.new(format!("SHAPE_DEFINITION_REPRESENTATION(#{own},#{shape})"));
        Product { definition, shape, origin }
    }

    fn piece(&mut self, piece: &Piece, looks: &[usize]) -> Product {
        let solid = &piece.solid;
        self.records.digits = PRINTED.digits(solid.size);
        let faces = brep::faces(&mut self.records, solid);
        let name = text(&piece.name);
        let hulls: Vec<usize> = solid.hulls.iter().map(|h| brep::hull(&mut self.records, h, &faces, &name)).collect();
        self.records.digits = DIGITS;
        // One stuff goes for all of it, several go for the faces.
        let own: Vec<usize> = piece.stuffs.iter().map(|s| looks[*s]).collect();
        let styled: Vec<(usize, usize)> = match own[..] {
            [one] => hulls.iter().map(|h| (one, *h)).collect(),
            _ => solid.faces.iter().zip(&faces).map(|(f, n)| (own[f.run], *n)).collect(),
        };
        for (look, what) in styled {
            self.styled.push(self.records.new(format!("STYLED_ITEM('',(#{look}),#{what})")));
        }
        let kind = match solid.hulls.iter().filter(|h| h.closed).count() {
            0 => "MANIFOLD_SURFACE_SHAPE_REPRESENTATION",
            n if n == hulls.len() => "ADVANCED_BREP_SHAPE_REPRESENTATION",
            _ => "SHAPE_REPRESENTATION",
        };
        self.product(&piece.name, kind, hulls)
    }

    /// Everything where it is within what it belongs to.
    fn tree(&mut self, exact: &Exact, pieces: &[Product]) {
        let mut within: Vec<Vec<(usize, &Placed)>> = vec![vec![]; exact.parts.len() + 1];
        exact.parts.iter().enumerate().for_each(|(k, p)| within[p.of.map_or(0, |of| of + 1)].push((k + 1, p)));
        // From the last to the first: what one speaks of has to be there.
        let mut groups: HashMap<usize, Product> = HashMap::new();
        for k in (0..within.len()).rev().filter(|&k| k == 0 || exact.parts[k - 1].piece.is_none()) {
            // Two parts at one place have a place each.
            let place = |(_, p): &(usize, &Placed)| {
                let place = self.records.placed(wide(p.xf.o), wide(p.xf.y), wide(p.xf.x));
                self.records.new(place)
            };
            let places: Vec<usize> = within[k].iter().map(place).collect();
            let name = if k == 0 { &exact.name } else { &exact.parts[k - 1].name };
            let group = self.product(name, "SHAPE_REPRESENTATION", places.iter().copied());
            for ((n, p), place) in within[k].iter().zip(places) {
                let part = p.piece.map_or_else(|| &groups[n], |own| &pieces[own]);
                let r = &mut self.records;
                let used = r.new(format!("NEXT_ASSEMBLY_USAGE_OCCURRENCE('{n}',{},'',#{},#{},$)", text(&p.name), group.definition, part.definition));
                let own = r.new(format!("PRODUCT_DEFINITION_SHAPE('','',#{used})"));
                let moved = r.new(format!("ITEM_DEFINED_TRANSFORMATION('','',#{},#{place})", part.origin));
                let tied = r.new(format!("(REPRESENTATION_RELATIONSHIP('','',#{},#{})REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{moved})SHAPE_REPRESENTATION_RELATIONSHIP())", part.shape, group.shape));
                r.new(format!("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{tied},#{own})"));
            }
            groups.insert(k, group);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use crate::read::place::Place;
    use crate::read::records::{Records, Told};
    use crate::read::{item, sample, spline, stuff};
    use em_base::{v3, V3};
    use em_body::wide::{cross, dot, sub, W3};
    use em_geo::{shapes, Mesh};
    use em_scene::{Slot, Thing};
    use std::collections::HashMap;

    /// How far `p` is outside of a surface that looks away from its axis.
    fn off(r: &Records, surface: usize, p: W3) -> f64 {
        if r.kind(surface) == "B_SPLINE_SURFACE_WITH_KNOTS" {
            return spline::off(r, surface, p);
        }
        let Place([_, _, z, at]) = r.place(r.of(surface, 1));
        let q = sub(p, at);
        let along = dot(q, z);
        let out = (dot(q, q) - along * along).max(0.0).sqrt();
        match r.kind(surface) {
            "PLANE" => along,
            "CYLINDRICAL_SURFACE" => out - r.number(surface, 2),
            "CONICAL_SURFACE" => (out - r.number(surface, 2)) * r.number(surface, 3).cos() - along * r.number(surface, 3).sin(),
            "SPHERICAL_SURFACE" => dot(q, q).sqrt() - r.number(surface, 2),
            "TOROIDAL_SURFACE" => (out - r.number(surface, 2)).hypot(along) - r.number(surface, 3),
            other => panic!("{other}"),
        }
    }

    /// Where a corner is.
    fn corner(r: &Records, n: usize) -> W3 {
        assert_eq!(r.kind(n), "VERTEX_POINT");
        r.triple(r.of(n, 1))
    }

    /// Points on an edge: its ends and one half way.
    fn points(r: &Records, edge: usize) -> [W3; 3] {
        let [a, b] = [1, 2].map(|k| corner(r, r.of(edge, k)));
        let line = r.of(edge, 3);
        let half = match r.kind(line) {
            "LINE" => std::array::from_fn(|k| 0.5 * (a[k] + b[k])),
            "CIRCLE" => {
                let m = r.place(r.of(line, 1));
                let Place([x, y, _, at]) = m;
                let turn = |p: W3| dot(sub(p, at), y).atan2(dot(sub(p, at), x));
                let far = (turn(b) - turn(a)).rem_euclid(std::f64::consts::TAU);
                let half = turn(a) + 0.5 * if r.of(edge, 1) == r.of(edge, 2) { std::f64::consts::TAU } else { far };
                m.at([r.number(line, 2) * half.cos(), r.number(line, 2) * half.sin(), 0.0])
            }
            "B_SPLINE_CURVE_WITH_KNOTS" => {
                let [from, half, to] = spline::points(r, line);
                assert!([sub(from, a), sub(to, b)].iter().all(|d| dot(*d, *d) < 1e-6));
                half
            }
            other => panic!("{other}"),
        };
        [a, half, b]
    }

    /// The numbers of the faces of a solid or of an open sheet. Each edge of it has a
    /// face on both sides, but for the rim of a sheet, and is on both.
    fn faces(r: &Records, solid: usize) -> Vec<usize> {
        let (shells, closed) = match r.kind(solid) {
            "MANIFOLD_SOLID_BREP" => (vec![r.of(solid, 1)], true),
            "BREP_WITH_VOIDS" => ([r.of(solid, 1)].into_iter().chain(r.many(solid, 2).into_iter().map(|v| r.of(v, 2))).collect(), true),
            "SHELL_BASED_SURFACE_MODEL" => (r.many(solid, 1), false),
            other => panic!("{other}"),
        };
        let mut uses: HashMap<usize, [usize; 2]> = HashMap::new();
        let mut all = vec![];
        for face in shells.into_iter().flat_map(|s| r.many(s, 1)) {
            assert_eq!(r.kind(face), "ADVANCED_FACE");
            // One bound at most goes around the others.
            assert!(r.many(face, 1).into_iter().filter(|b| r.kind(*b) == "FACE_OUTER_BOUND").count() <= 1);
            let surface = r.of(face, 2);
            for l in r.many(face, 1).into_iter().map(|b| r.of(b, 1)) {
                if r.kind(l) == "VERTEX_LOOP" {
                    assert!(off(r, surface, corner(r, r.of(l, 1))).abs() < 1e-3);
                    continue;
                }
                for e in r.many(l, 1) {
                    let (edge, ahead) = (r.of(e, 3), r.is(e, 4));
                    uses.entry(edge).or_default()[ahead as usize] += 1;
                    assert!(points(r, edge).iter().all(|p| off(r, surface, *p).abs() < 1e-3));
                }
            }
            all.push(face);
        }
        assert!(uses.values().all(|u| u[0] <= 1 && u[1] <= 1 && (!closed || *u == [1, 1])));
        all
    }

    /// The file of one thing by itself.
    fn alone(mesh: Mesh) -> Records {
        let stuffs = [stuff("steel", &[(Slot::Metal, 1.0)]), stuff("chalk", &[(Slot::Rough, 1.0)])];
        let own: Vec<_> = stuffs.iter().take(1 + mesh.slot.iter().max().map_or(0, |s| *s as usize)).collect();
        let thing = Thing { name: "it".into(), on: None, origin: V3::ZERO, items: vec![item(mesh, Xf::ID, &own)] };
        let r = Records::parse(&step(&Exact::new(&Model::new("alone", &[thing], 0.0))));
        assert_eq!((r.all("PRODUCT").count(), r.all("NEXT_ASSEMBLY_USAGE_OCCURRENCE").count()), (1, 0));
        r
    }

    /// How many faces have each kind of surface that does, and whether it looks
    /// outwards by itself.
    fn kinds(r: &Records, solid: usize) -> Vec<(String, bool, usize)> {
        let mut all: Vec<(String, bool, usize)> = vec![];
        for f in faces(r, solid) {
            let (kind, same) = (r.kind(r.of(f, 2)), r.is(f, 3));
            match all.iter_mut().find(|a| a.0 == kind && a.1 == same) {
                Some(a) => a.2 += 1,
                None => all.push((kind.into(), same, 1)),
            }
        }
        all.sort();
        all
    }

    #[test]
    fn a_hole_is_a_cylinder_that_looks_to_its_axis() {
        let hole = (0..24).map(|k| (std::f32::consts::TAU * k as f32 / 24.0).sin_cos()).map(|(s, c)| (0.5 + 0.4 * c, 0.4 * s)).collect();
        let r = alone(shapes::extrude(&[(-2.0, -1.0), (2.0, -1.0), (2.0, 1.0), (-2.0, 1.0)], &[hole], 0.5, 0.0));
        let solid = r.all("MANIFOLD_SOLID_BREP").next().unwrap();
        assert_eq!(kinds(&r, solid), [("CYLINDRICAL_SURFACE".into(), false, 1), ("PLANE".into(), true, 6)]);
        // It is 4 mm wide in a file in millimetres, and stands upright.
        let hole = r.all("CYLINDRICAL_SURFACE").next().unwrap();
        let Place([_, _, z, at]) = r.place(r.of(hole, 1));
        assert_eq!((r.number(hole, 2), z, at[0], at[1]), (4.0, [0.0, 0.0, 1.0], 5.0, 0.0));
        assert!(r.all("CIRCLE").all(|c| r.number(c, 2) == 4.0));
        // The outer loop of the foot and that of the top go against the clock, seen
        // from outside.
        for f in faces(&r, solid) {
            let up = r.place(r.of(r.of(f, 2), 1)).0[2];
            for b in r.many(f, 1).into_iter().filter(|b| r.kind(*b) == "FACE_OUTER_BOUND") {
                let ends: Vec<W3> = r.many(r.of(b, 1), 1).into_iter().map(|e| points(&r, r.of(e, 3))[if r.is(e, 4) { 0 } else { 2 }]).collect();
                let area: f64 = ends.windows(2).map(|w| dot(cross(sub(w[0], ends[0]), sub(w[1], ends[0])), up)).sum();
                assert!(area > 0.0);
            }
        }
    }

    #[test]
    fn what_is_turned_has_cones_and_balls_and_an_end_for_its_tip() {
        let r = alone(shapes::lathe(&[(0.0, 0.0), (3.0, 0.0), (0.0, 4.0)], 48));
        assert_eq!(kinds(&r, r.all("MANIFOLD_SOLID_BREP").next().unwrap()), [("CONICAL_SURFACE".into(), true, 1), ("PLANE".into(), true, 1)]);
        let tip = r.all("VERTEX_LOOP").next().map(|l| corner(&r, r.of(l, 1))).unwrap();
        assert!(dot(sub(tip, [0.0, 0.0, 40.0]), sub(tip, [0.0, 0.0, 40.0])) < 1e-6, "{tip:?}");
        // A ball with a hollow in it has two faces and no edges.
        let mut ball = shapes::sphere(2.0, 32);
        let mut within = shapes::sphere(1.0, 32);
        within.tri.iter_mut().for_each(|t| t.swap(1, 2));
        within.n.iter_mut().for_each(|n| *n = -*n);
        ball.append(&within);
        let r = alone(ball);
        assert_eq!(kinds(&r, r.all("BREP_WITH_VOIDS").next().unwrap()), [("SPHERICAL_SURFACE".into(), false, 1), ("SPHERICAL_SURFACE".into(), true, 1)]);
        assert_eq!(r.all("EDGE_CURVE").count(), 0);
    }

    #[test]
    fn a_bent_wire_has_two_smooth_faces_between_the_halves_of_two_balls() {
        let path: Vec<(V3, f32)> = (0..60).map(|k| 0.05 * k as f32).map(|t| (v3(t.cos(), 0.2 * t, t.sin()), 0.12)).collect();
        let r = alone(shapes::tube(&path, 1.0, 12));
        let solid = r.all("MANIFOLD_SOLID_BREP").next().unwrap();
        assert_eq!(kinds(&r, solid), [("B_SPLINE_SURFACE_WITH_KNOTS".into(), true, 2), ("SPHERICAL_SURFACE".into(), true, 2)]);
        // Half a ball has a pole in its middle: one on an edge is nowhere for certain.
        for f in faces(&r, solid).into_iter().filter(|f| r.kind(r.of(*f, 2)) == "SPHERICAL_SURFACE") {
            let Place([_, _, z, at]) = r.place(r.of(r.of(f, 2), 1));
            let edges = r.many(f, 1).into_iter().flat_map(|b| r.many(r.of(b, 1), 1)).map(|e| r.of(e, 3));
            assert!(edges.flat_map(|e| points(&r, e)).all(|p| dot(sub(p, at), z).abs() < 0.1));
        }
    }

    /// A block with waves on top, of so many steps each way.
    fn waves(many: usize) -> Mesh {
        let high = |x: f32, z: f32| 1.5 + 0.2 * (1.3 * x + 0.5).sin() * (0.9 * z + 0.3 * x).cos();
        let place = |i: usize, j: usize| [i, j].map(|i| 0.25 * i as f32);
        let top = |i: usize, j: usize| {
            let [x, z] = place(i, j);
            let slope = |a: f32, b: f32| (a - b) / 2e-2;
            (v3(x, high(x, z), z), v3(-slope(high(x + 1e-2, z), high(x - 1e-2, z)), 1.0, -slope(high(x, z + 1e-2), high(x, z - 1e-2))).norm())
        };
        let foot = |i: usize, j: usize| v3(place(i, j)[0], 0.0, place(i, j)[1]);
        let mut mesh = Mesh::default();
        let mut step = |corners: [(V3, V3); 4]| {
            let first = mesh.p.len() as u32;
            corners.iter().for_each(|(p, n)| (mesh.p.push(*p), mesh.n.push(*n)).0);
            mesh.tri.extend([[first, first + 1, first + 2], [first, first + 2, first + 3]]);
        };
        for (i, j) in (0..many * many).map(|n| (n / many, n % many)) {
            step([top(i, j), top(i, j + 1), top(i + 1, j + 1), top(i + 1, j)]);
            step([foot(i, j), foot(i + 1, j), foot(i + 1, j + 1), foot(i, j + 1)].map(|p| (p, v3(0.0, -1.0, 0.0))));
        }
        for k in 0..many {
            let mut side = |[a, b]: [(usize, usize); 2], up: V3| step([foot(a.0, a.1), foot(b.0, b.1), top(b.0, b.1).0, top(a.0, a.1).0].map(|p| (p, up)));
            side([(k + 1, 0), (k, 0)], v3(0.0, 0.0, -1.0));
            side([(k, many), (k + 1, many)], v3(0.0, 0.0, 1.0));
            side([(0, k), (0, k + 1)], v3(-1.0, 0.0, 0.0));
            side([(many, k + 1), (many, k)], v3(1.0, 0.0, 0.0));
        }
        mesh
    }

    #[test]
    fn what_goes_up_and_down_is_one_smooth_face_and_has_its_edges_with_flat_ones() {
        let r = alone(waves(16));
        let solid = r.all("MANIFOLD_SOLID_BREP").next().unwrap();
        assert_eq!(kinds(&r, solid), [("B_SPLINE_SURFACE_WITH_KNOTS".into(), true, 1), ("PLANE".into(), true, 5)]);
        assert_eq!((r.all("B_SPLINE_CURVE_WITH_KNOTS").count(), r.all("LINE").count()), (4, 8));
    }

    #[test]
    fn the_wall_of_a_leaf_is_two_faces_with_an_edge_at_its_tip() {
        let leaf = (0..40).map(|k| (std::f32::consts::PI * k as f32 / 40.0).sin_cos()).map(|(s, c)| (2.0 * s / (1.0 + c * c), -2.0 * s * c / (1.0 + c * c))).collect::<Vec<_>>();
        let r = alone(shapes::extrude(&leaf, &[], 0.5, 0.0));
        assert_eq!(kinds(&r, r.all("MANIFOLD_SOLID_BREP").next().unwrap()), [("B_SPLINE_SURFACE_WITH_KNOTS".into(), true, 2), ("PLANE".into(), true, 2)]);
        assert_eq!((r.all("EDGE_CURVE").count(), r.all("LINE").count()), (6, 2));
    }

    #[test]
    fn where_one_stuff_ends_on_a_cylinder_and_another_begins_is_a_smooth_line() {
        let ring = |high: fn(f32) -> f32| (0..=24).map(|k| std::f32::consts::TAU * (k % 24) as f32 / 24.0).map(|t| (v3(t.cos(), high(t), -t.sin()), v3(t.cos(), 0.0, -t.sin()))).collect::<Vec<_>>();
        let rings = [ring(|_| 0.0), ring(|t| 1.0 + 0.3 * t.sin()), ring(|_| 2.0)];
        let mut mesh = Mesh::default();
        for k in 0..24 {
            for (slot, two) in rings.windows(2).enumerate() {
                let first = mesh.p.len() as u32;
                [two[0][k], two[0][k + 1], two[1][k + 1], two[1][k]].iter().for_each(|(p, n)| (mesh.p.push(*p), mesh.n.push(*n)).0);
                mesh.tri.extend([[first, first + 1, first + 2], [first, first + 2, first + 3]]);
                mesh.slot.extend([slot as u8; 2]);
            }
        }
        let r = alone(mesh);
        assert_eq!(kinds(&r, r.all("SHELL_BASED_SURFACE_MODEL").next().unwrap()), [("CYLINDRICAL_SURFACE".into(), true, 2)]);
        assert_eq!(["CIRCLE", "B_SPLINE_CURVE_WITH_KNOTS", "POLYLINE"].map(|kind| r.all(kind).count()), [2, 1, 0]);
    }

    #[test]
    fn every_part_stands_where_it_does_with_its_name_and_stuffs() {
        let model = sample();
        let r = Records::parse(&step(&Exact::new(&model)));
        let shape: HashMap<usize, usize> = r.all("SHAPE_DEFINITION_REPRESENTATION").map(|n| (r.of(r.of(n, 0), 2), r.of(n, 1))).collect();
        // Who holds whom, from where to where, and under what name.
        let mut within: HashMap<usize, Vec<(usize, Place, String)>> = HashMap::new();
        for n in r.all("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION") {
            let (tied, used) = (r.of(n, 0), r.of(r.of(n, 1), 2));
            let (whole, part) = (r.of(used, 3), r.of(used, 4));
            let ends: Vec<usize> = r.told_as(tied, "REPRESENTATION_RELATIONSHIP")[2..].iter().map(Told::of).collect();
            assert_eq!(ends, [shape[&part], shape[&whole]]);
            let moved = r.told_as(tied, "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION")[0].of();
            let Place([x, y, z, o]) = r.place(r.of(moved, 2));
            assert_eq!((x, y, z, o), ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]));
            within.entry(whole).or_default().push((part, r.place(r.of(moved, 3)), r.text(used, 1).into()));
        }
        let held: Vec<usize> = within.values().flatten().map(|w| w.0).collect();
        let roots: Vec<usize> = r.all("PRODUCT_DEFINITION").filter(|d| !held.contains(d)).collect();
        assert_eq!(roots.len(), 1);
        // From the top down: names, and the boxes around what has a shape.
        let mut found: Vec<(String, [W3; 2])> = vec![];
        let mut next: Vec<(usize, Place, String)> = vec![(roots[0], Place::HERE, String::new())];
        while let Some((part, place, name)) = next.pop() {
            for (own, at, name) in within.get(&part).into_iter().flatten().rev() {
                next.push((*own, place.with(*at), name.clone()));
            }
            let mut holds = r.many(shape[&part], 1);
            let solids: Vec<usize> = holds.iter().copied().filter(|i| r.kind(*i) != "AXIS2_PLACEMENT_3D").collect();
            holds.sort_unstable();
            assert!(holds.windows(2).all(|w| w[0] != w[1]), "it holds nothing twice");
            if solids.is_empty() {
                continue;
            }
            let mut reach = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
            let edges = solids.iter().flat_map(|s| faces(&r, *s)).flat_map(|f| r.many(f, 1)).flat_map(|b| r.many(r.of(b, 1), 1));
            for e in edges.map(|e| r.of(e, 3)) {
                // A circle reaches farthest across its axis.
                let line = r.of(e, 3);
                let far = if r.kind(line) == "CIRCLE" && r.of(e, 1) == r.of(e, 2) {
                    let Place([_, _, z, at]) = place.with(r.place(r.of(line, 1)));
                    let out: W3 = std::array::from_fn(|k| r.number(line, 2) * (1.0 - z[k] * z[k]).max(0.0).sqrt());
                    vec![std::array::from_fn(|k| at[k] - out[k]), std::array::from_fn(|k| at[k] + out[k])]
                } else {
                    points(&r, e).map(|p| place.at(p)).to_vec()
                };
                far.iter().for_each(|p: &W3| (0..3).for_each(|k| (reach[0][k], reach[1][k]) = (reach[0][k].min(p[k]), reach[1][k].max(p[k]))));
            }
            found.push((name, reach));
        }
        assert_eq!(found.len(), model.placed().count());
        for ((part, body), (name, reach)) in model.placed().zip(&found) {
            assert_eq!(part.name, *name);
            let b = body.bounds(&part.xf);
            let [lo, hi] = [b.lo, b.hi].map(|p| p.to_array().map(|c| 10.0 * c as f64));
            // What was y is z, and what looked to the front looks down the other way.
            let said = [[lo[0], -hi[2], lo[1]], [hi[0], -lo[2], hi[1]]];
            for (a, b) in reach.iter().flatten().zip(said.iter().flatten()) {
                // Rounds are a little larger than the mesh was.
                assert!((a - b).abs() < 0.4, "{name} reaches from {reach:?} and not {said:?}");
            }
        }
        // One of two stuffs has them on its faces, the others as a whole.
        let styled: Vec<&str> = r.all("STYLED_ITEM").map(|n| r.kind(r.of(n, 2))).collect();
        assert_eq!(styled.iter().filter(|k| **k == "ADVANCED_FACE").count(), Exact::new(&model).pieces[1].solid.faces.len());
        assert_eq!(styled.iter().filter(|k| **k != "ADVANCED_FACE").count(), 5);
        let colours: Vec<&str> = r.all("COLOUR_RGB").map(|n| r.text(n, 0)).collect();
        assert_eq!(colours, ["oak", "steel", "glass", "paper"]);
        assert_eq!(r.all("SURFACE_STYLE_TRANSPARENT").count(), 2);
    }

    #[test]
    fn the_same_model_makes_the_same_bytes() {
        assert_eq!(step(&Exact::new(&sample())), step(&Exact::new(&sample())));
    }
}
