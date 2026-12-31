//! What tests of light on its way share: small lamps, plain things, and moments.

use crate::common::{item, material};
use em_base::{Xf, V3};
use em_geo::{shapes, Mesh};
use em_render::late::{first_light, Gate, Kind};
use em_render::{late, Late, Moment, Settings, ShotCache};
use em_scene::*;
use std::sync::Arc;

pub fn at(mut m: Mesh, p: V3) -> Mesh {
    m.transform(&Xf::translate(p));
    m
}

pub fn matte(c: [f32; 3]) -> Arc<Material> {
    material(&[(Slot::ColorR, c[0]), (Slot::ColorG, c[1]), (Slot::ColorB, c[2]), (Slot::Spec, 0.0), (Slot::Rough, 1.0)], |_| {})
}

pub fn clear(ior: f32) -> Arc<Material> {
    material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
        m.ior = ior;
        m.interior = Some(Medium::VACUUM);
    })
}

/// A ball that shines, and the item that shows it: in ordinary pictures nobody sees what
/// it is made of, and so that is black here.
pub fn bulb(c: V3, r: f32) -> (Light, Item) {
    (Light::new(LightShape::Sphere { c, r }, V3::splat(5000.0)), Item { light: Some(0), ..item(at(shapes::sphere(r, 48), c), matte([0.0; 3]), 900) })
}

pub fn camera(from: V3, to: V3, up: V3) -> Camera {
    Camera { xf: [Xf::look_at(from, to, up); 2], fstop: 64.0, focus: [(to - from).len(); 2], ..Camera::default() }
}

/// Everything of a moment, by pixels.
pub fn whole(m: &Moment) -> Vec<V3> {
    let n = m[Kind::Apart as usize].len();
    (0..n).map(|i| m.iter().filter_map(|l| l.get(i)).fold(V3::ZERO, |s, l| s + *l)).collect()
}

pub fn set(w: usize, h: usize, spp: u32) -> Settings {
    Settings { w, h, spp, bounces: 64, seed: 3, exact: true, ..Settings::default() }
}

/// So many moments, one `step` after another, from the first light on.
pub fn gate(scene: &Scene, step: f32, n: usize) -> Gate {
    steps(first_light(scene).expect("there is a lamp"), step, n)
}

/// So many moments, one `step` after another, from `first` on, ns.
pub fn steps(first: f32, step: f32, n: usize) -> Gate {
    let end = |k: usize| first + k as f32 * step;
    Gate { ends: (0..n).map(end).collect(), open: 0.0, until: Some(end(n)) }
}

pub fn shoot(scene: &Scene, set: &Settings, gate: &Gate) -> Late {
    late(scene, &mut ShotCache::default(), set, gate)
}

/// When each pixel has got `share` of all light that it gets, ns, as far as `of` a moment
/// counts.
pub fn when(l: &Late, g: &Gate, share: f32, of: impl Fn(&Moment) -> Vec<V3>) -> Vec<Option<f32>> {
    let mut came = l.begin();
    let all: Vec<f32> = of(&came.standing()).iter().map(|c| c.luma()).collect();
    let mut lit = vec![None; all.len()];
    for k in 0..g.ends.len() {
        l.go_to(k, &mut came);
        for ((lit, c), all) in lit.iter_mut().zip(of(&came.moment(false))).zip(&all) {
            if lit.is_none() && *all > 0.0 && c.luma() > share * all {
                *lit = Some(g.ends[k]);
            }
        }
    }
    lit
}
