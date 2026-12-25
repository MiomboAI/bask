//! Small things to build test scenes from.

use em_base::Xf;
use em_field::Graph;
use em_geo::{Mesh, Shape};
use em_scene::{Item, Material, Slot};
use std::sync::Arc;

/// A material with constant properties.
pub fn material(set: &[(Slot, f32)], f: impl FnOnce(&mut Material)) -> Arc<Material> {
    let mut g = Graph::new();
    let outs: Vec<_> = set.iter().map(|&(_, v)| g.k(v)).collect();
    let mut m = Material { program: g.compile(&outs), slots: set.iter().map(|s| s.0).collect(), ..Material::default() };
    f(&mut m);
    Arc::new(m)
}

pub fn item(mesh: Mesh, m: Arc<Material>, id: u64) -> Item {
    Item {
        shape: Arc::new(Shape::new(mesh)),
        xf: [Xf::ID; 2],
        materials: vec![m],
        id,
        light: None,
        no_shadow: false,
        off_camera: false,
    }
}
