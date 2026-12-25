//! Light followed from the lamp agrees with light found from the camera.

use em_base::{v3, Xf, V3};
use em_field::Graph;
use em_geo::{shapes, Mesh, Shape};
use em_render::{render, Settings, ShotCache};
use em_scene::*;
use std::sync::Arc;

fn material(set: &[(Slot, f32)], f: impl FnOnce(&mut Material)) -> Arc<Material> {
    let mut g = Graph::new();
    let outs: Vec<_> = set.iter().map(|&(_, v)| g.k(v)).collect();
    let mut m = Material { program: g.compile(&outs), slots: set.iter().map(|s| s.0).collect(), ..Material::default() };
    f(&mut m);
    Arc::new(m)
}

fn item(mesh: Mesh, m: Arc<Material>, id: u64) -> Item {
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

const SIDE: usize = 96;
const BLOCK: usize = 16;

/// Light on a thin floor under a body made of `m`, in blocks of the picture.
/// The camera looks at the floor's underside, so nothing is in its way.
fn floor(shape: &Mesh, m: &Arc<Material>, (light, body): (&LightShape, &Mesh), caustics: f32, spp: u32) -> Vec<f32> {
    let lamp = Item { light: Some(0), no_shadow: true, ..item(body.clone(), Arc::new(Material::default()), 3) };
    let paper = material(&[(Slot::Spec, 0.0), (Slot::Through, 1.0)], |_| {});
    let scene = Scene {
        items: vec![item(shapes::plane(60.0, 60.0), paper, 1), item(shape.clone(), m.clone(), 2), lamp],
        lights: vec![Light { shape: light.clone(), emit: V3::splat(1000.0), focus: 0.0 }],
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, -30.0, 0.0), V3::ZERO, V3::Z); 2],
            fstop: 64.0,
            focus: [30.0; 2],
            ..Camera::default()
        },
        ..Scene::default()
    };
    let set = Settings { w: SIDE, h: SIDE, spp, bounces: 8, caustics, exact: caustics == 0.0, ..Settings::default() };
    let px = render(&scene, &mut ShotCache::default(), &set).beauty();
    let n = SIDE / BLOCK;
    let mut out = vec![0.0; n * n];
    for (i, p) in px.iter().enumerate() {
        out[i / SIDE / BLOCK * n + i % SIDE / BLOCK] += p.x / (BLOCK * BLOCK) as f32;
    }
    out
}

#[test]
fn beams_agree_with_chance() {
    let at = |mut m: Mesh, p: V3| {
        m.transform(&Xf::translate(p));
        m
    };
    let ball = at(shapes::sphere(3.0, 96), v3(0.0, 4.0, 0.0));
    let slab = at(shapes::rounded_box(v3(9.0, 2.0, 7.0), 0.3, 4), v3(0.0, 2.0, 0.0));
    let (high, side) = (v3(3.0, 22.0, 2.0), v3(-4.0, 24.0, 0.0));
    let bulb = (&LightShape::Sphere { c: high, r: 4.0 }, &at(shapes::sphere(4.0, 64), high));
    let panel = LightShape::Rect { c: side, u: v3(5.0, 0.0, 0.0), v: v3(0.0, 0.0, 5.0) };
    let panel = (&panel, &at(shapes::plane(10.0, 10.0), side));
    let clear = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
        m.interior = Some(Medium { absorb: V3::splat(0.05), ..Medium::VACUUM });
    });
    let black = material(&[(Slot::Spec, 0.0), (Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0)], |_| {});
    for (name, shape, light) in [("ball", &ball, bulb), ("slab", &slab, panel)] {
        let (beams, chance) = (floor(shape, &clear, light, 1.0, 4), floor(shape, &clear, light, 0.0, 200));
        let sum = |v: &[f32]| v.iter().sum::<f32>();
        let past = sum(&floor(shape, &black, light, 0.0, 32));
        let (sent, found) = (sum(&beams) - past, sum(&chance) - past);
        assert!((sent / found - 1.0).abs() < 0.04, "{name} passes on {sent} by beams, {found} by chance");
        let bright = chance.iter().cloned().fold(0.0, f32::max);
        for (i, (b, c)) in beams.iter().zip(&chance).enumerate() {
            assert!((b - c).abs() < 0.05 * bright, "{name}, block {i}: {b} by beams, {c} by chance");
        }
    }
}
