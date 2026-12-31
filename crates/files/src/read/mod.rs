//! For tests: a small model, and what readers find in the files made of it. The
//! readers are written from the descriptions of the formats and not from what
//! writes them here.

pub mod inflate;
pub mod json;
pub mod place;
pub mod records;
pub mod spline;
pub mod xml;

use crate::model::Model;
use em_base::{v3, Xf, V3};
use em_body::wide::{six_volumes, sub, W3};
use em_field::Graph;
use em_geo::{shapes, Mesh, Shape};
use em_scene::{Item, Material, Medium, Slot, Thing};
use std::collections::HashMap;
use std::sync::Arc;

/// A part of a file: centimetres, y up, and every place once.
#[derive(Debug)]
pub struct Found {
    pub name: String,
    pub p: Vec<W3>,
    pub tri: Vec<[usize; 3]>,
}

impl Found {
    /// With the same corners at one place as one.
    pub fn new(name: &str, p: &[W3], tri: &[[usize; 3]]) -> Found {
        let mut found = Found { name: name.into(), p: vec![], tri: vec![] };
        let mut at = HashMap::new();
        for t in tri {
            let t = t.map(|i| {
                *at.entry(p[i].map(|c| (c + 0.0).to_bits())).or_insert_with(|| {
                    found.p.push(p[i]);
                    found.p.len() - 1
                })
            });
            found.tri.push(t);
        }
        found
    }

    /// With only those of `p` that it has, one by its number.
    pub fn of(name: &str, p: &[W3], tri: &[[usize; 3]]) -> Found {
        let mut found = Found { name: name.into(), p: vec![], tri: vec![] };
        let mut at = HashMap::new();
        for t in tri {
            found.tri.push(t.map(|i| {
                *at.entry(i).or_insert_with(|| {
                    found.p.push(p[i]);
                    found.p.len() - 1
                })
            }));
        }
        found
    }

    pub fn size(&self) -> W3 {
        let reach = |k: usize| self.p.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], p| [a.min(p[k]), b.max(p[k])]);
        std::array::from_fn(|k| reach(k)[1] - reach(k)[0])
    }

    pub fn volume(&self) -> f64 {
        self.tri.iter().map(|t| six_volumes(t.map(|i| sub(self.p[i], self.p[0]))) / 6.0).sum()
    }

    /// Sides of triangles that are not met by exactly one that runs the other way.
    pub fn open(&self) -> usize {
        let mut ways: HashMap<(usize, usize), usize> = HashMap::new();
        self.tri.iter().for_each(|t| (0..3).for_each(|k| *ways.entry((t[k], t[(k + 1) % 3])).or_default() += 1));
        ways.iter().filter(|((a, b), n)| **n != 1 || ways.get(&(*b, *a)) != Some(&1)).count()
    }
}

/// Is every part of `model` in the file, as large as it is, closed if it is, and
/// facing outwards? `said` is how the format has a name.
pub fn check(model: &Model, found: &[Found], said: fn(&str) -> String) {
    let names = |all: Vec<&str>| all.join(", ");
    assert_eq!(names(found.iter().map(|f| f.name.as_str()).collect()), names(model.placed().map(|(p, _)| said(&p.name)).collect::<Vec<_>>().iter().map(String::as_str).collect()));
    for ((part, body), f) in model.placed().zip(found) {
        let size = body.bounds(&part.xf).size().to_array();
        for (a, b) in f.size().iter().zip(size) {
            assert!((a - b as f64).abs() < 1e-4, "{} is {:?} and not {size:?}", f.name, f.size());
        }
        assert_eq!(f.tri.len(), body.tri.len(), "{}", f.name);
        assert_eq!(f.open() == 0, body.is_solid(), "{}: {} sides are open", f.name, f.open());
        if body.is_solid() {
            let volume = body.measure().0 * part.xf.det().abs() as f64;
            assert!((f.volume() / volume - 1.0).abs() < 1e-4, "{} has {} and not {volume}", f.name, f.volume());
        }
    }
}

pub fn stuff(name: &str, given: &[(Slot, f32)]) -> Arc<Material> {
    let mut g = Graph::default();
    let all: Vec<_> = given.iter().map(|(_, v)| g.k(*v)).collect();
    Arc::new(Material { name: name.into(), program: g.compile(&all), slots: given.iter().map(|s| s.0).collect(), ..Material::default() })
}

pub fn item(mesh: Mesh, xf: Xf, materials: &[&Arc<Material>]) -> Item {
    Item { shape: Arc::new(Shape::new(mesh)), xf: [xf; 2], materials: materials.iter().map(|m| (*m).clone()).collect(), id: 0, light: None, no_shadow: false, off_camera: false }
}

/// A table of two pieces with a glass and three nuts on it, one of them the
/// mirror image of the others, and a note beside it, which is a sheet. Of steam
/// there is nothing to be had.
pub fn sample() -> Model {
    let oak = stuff("oak", &[(Slot::ColorR, 0.5), (Slot::ColorG, 0.3), (Slot::ColorB, 0.1), (Slot::Rough, 0.4)]);
    let steel = stuff("_steel", &[(Slot::ColorR, 0.6), (Slot::ColorG, 0.6), (Slot::ColorB, 0.6), (Slot::Metal, 1.0), (Slot::Rough, 0.2), (Slot::Coat, 0.5), (Slot::CoatRough, 0.1)]);
    let clear = stuff("glass", &[(Slot::Clear, 1.0), (Slot::Rough, 0.0)]);
    let clear = Arc::new(Material { interior: Some(Medium { absorb: v3(0.2, 0.1, 0.3), ..Medium::VACUUM }), ..(*clear).clone() });
    let paper = Arc::new(Material { thin: true, ..(*stuff("paper", &[(Slot::ColorR, 0.8), (Slot::ColorG, 0.8), (Slot::ColorB, 0.8), (Slot::Opacity, 0.5), (Slot::EmitR, 20.0), (Slot::EmitG, 10.0)])).clone() });
    let thing = |name: &str, on, origin, items| Thing { name: name.into(), on, origin, items };

    let top = item(shapes::rounded_box(v3(80.0, 4.0, 60.0), 0.5, 2), Xf::translate(v3(0.0, 70.0, 0.0)), &[&oak]);
    // One piece of two materials.
    let mut foot = shapes::rounded_box(v3(8.0, 70.0, 8.0), 0.0, 1);
    foot.slot = (0..foot.tri.len()).map(|t| (t % 2) as u8).collect();
    let foot = item(foot, Xf::ID, &[&steel, &oak]);
    let glass = shapes::lathe(&[(0.0, 0.0), (3.0, 0.0), (3.5, 12.0), (3.2, 12.0), (2.7, 1.0), (0.0, 1.0)], 24);
    let glass = item(glass, Xf { o: v3(-10.0, 74.0, 5.0), ..Xf::rotate(V3::Y, 0.7) }, &[&clear]);
    let nut = item(shapes::extrude(&[(1.0, 0.0), (0.5, 0.9), (-0.7, 0.8), (-1.0, 0.0), (-0.5, -0.9), (0.5, -0.9)], &[vec![(0.4, 0.0), (0.0, 0.4), (-0.4, 0.0), (0.0, -0.4)]], 0.8, 0.0), Xf::ID, &[&steel]);
    let at = |x: f32, turn: Xf| Item { xf: [Xf { o: v3(x, 74.0, -8.0), ..turn }; 2], ..nut.clone() };
    let nuts = vec![at(10.0, Xf::ID), at(14.0, Xf::rotate(V3::Y, 0.4)), at(18.0, Xf::scale(v3(-2.0, 1.0, 1.0)))];
    let note = item(shapes::plane(21.0, 29.7), Xf::translate(v3(60.0, 0.0, 0.0)), &[&paper]);
    let things = [
        thing("table", None, V3::ZERO, vec![top, foot]),
        thing("glass", Some(0), v3(-10.0, 74.0, 5.0), vec![glass]),
        thing("row of nut", Some(0), v3(10.0, 74.0, -8.0), nuts),
        thing("steam", Some(1), V3::ZERO, vec![]),
        thing("note \"A & B\" <1>", None, v3(60.0, 0.0, 0.0), vec![note]),
    ];
    Model::new("a table", &things, 0.0)
}
