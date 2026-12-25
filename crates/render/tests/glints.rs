//! Lamps seen by way of balls and drops.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Settings, ShotCache};
use em_scene::*;
use std::sync::Arc;

/// All the light in a picture of a ball of 1 cm, 29 cm away, that nothing but
/// a lamp at `c` shines on. With `chance` paths have to find it.
fn light(m: &Arc<Material>, c: V3, focus: f32, chance: bool, spp: u32, seed: u32) -> f32 {
    let mut bulb = shapes::sphere(5.0, 48);
    bulb.transform(&Xf::translate(c));
    let scene = Scene {
        items: vec![
            item(shapes::sphere(1.0, 96), m.clone(), 1),
            Item { light: Some(0), no_shadow: true, ..item(bulb, Arc::new(Material::default()), 2) },
        ],
        lights: vec![Light::new(LightShape::Sphere { c, r: 5.0 }, V3::splat(1000.0))],
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, 0.0, 30.0), V3::ZERO, V3::Y); 2],
            focal: 200.0,
            fstop: 8.0,
            focus: [focus; 2],
            ..Camera::default()
        },
        ..Scene::default()
    };
    let caustics = if chance { 0.0 } else { 1.0 };
    let set = Settings { w: 32, h: 32, spp, seed, bounces: 8, exact: chance, caustics, ..Settings::default() };
    render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.x).sum()
}

/// Asking for a lamp in place of the neighbours of a path finds as much light
/// as following very many paths, and does so with a handful of them.
#[test]
fn lamps_in_balls_are_as_bright_as_they_should_be() {
    let glass = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| m.interior = Some(Medium::VACUUM));
    let metal = material(&[(Slot::Rough, 0.0), (Slot::Metal, 1.0)], |_| {});
    let (side, back) = (v3(-30.0, 25.0, 30.0), v3(12.0, 5.0, -40.0));
    for (name, m, c, focus) in [
        ("metal", &metal, side, 29.0),
        ("blurred metal", &metal, side, 26.0),
        ("glass", &glass, back, 29.0),
        ("blurred glass", &glass, back, 26.0),
    ] {
        let chance = light(m, c, focus, true, 4096, 1);
        let asked: Vec<f32> = (0..8).map(|seed| light(m, c, focus, false, 16, seed)).collect();
        let mean = asked.iter().sum::<f32>() / 8.0;
        let noise = (asked.iter().map(|a| (a / mean - 1.0).powi(2)).sum::<f32>() / 8.0).sqrt();
        println!("{name}: {mean} by asking, {chance} by chance, noise {noise}");
        assert!((mean / chance - 1.0).abs() < 0.08, "{name}: {mean} by asking, {chance} by chance");
        assert!(noise < 0.06, "{name}: {noise}");
    }
}
