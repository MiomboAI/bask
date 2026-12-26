//! Lamps seen by way of balls, drops and rims.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::{shapes, Mesh};
use em_render::{render, Settings, ShotCache};
use em_scene::*;
use std::sync::Arc;

/// All the light in a picture of `shape`, 30 cm away, that nothing but a lamp
/// at `c` shines on. With `chance` paths have to find it.
fn light(shape: &Mesh, m: &Arc<Material>, c: V3, focus: f32, chance: bool, spp: u32, seed: u32) -> f32 {
    let mut bulb = shapes::sphere(5.0, 48);
    bulb.transform(&Xf::translate(c));
    let scene = Scene {
        items: vec![
            item(shape.clone(), m.clone(), 1),
            Item { light: Some(0), ..item(bulb, Arc::new(Material::default()), 2) },
        ],
        lights: vec![Light::new(LightShape::Sphere { c, r: 5.0 }, V3::splat(1000.0))],
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, 0.0, 30.0), V3::ZERO, V3::Y); 2],
            focal: 400.0,
            fstop: 16.0,
            focus: [focus; 2],
            ..Camera::default()
        },
        ..Scene::default()
    };
    let caustics = if chance { 0.0 } else { 1.0 };
    let set = Settings { w: 16, h: 16, spp, seed, bounces: 8, exact: chance, caustics, ..Settings::default() };
    render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.x).sum()
}

/// Asking for a lamp in place of the neighbours of a path finds as much light
/// as following very many paths, and does so with a handful of them: in balls
/// that are wide in the picture and in wires, which are as thin as a pixel and
/// send its paths all around.
#[test]
fn lamps_in_balls_and_wires_are_as_bright_as_they_should_be() {
    let glass = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| m.interior = Some(Medium::VACUUM));
    let metal = material(&[(Slot::Rough, 0.0), (Slot::Metal, 1.0)], |_| {});
    let ball = shapes::sphere(1.0, 96);
    let wire = shapes::tube(&[(v3(-0.2, -4.0, 0.0), 0.1), (V3::ZERO, 0.1), (v3(0.2, 4.0, 0.0), 0.1)], 1.0, 48);
    let (side, back) = (v3(-30.0, 25.0, 30.0), v3(12.0, 5.0, -40.0));
    const SEEDS: u32 = 6;
    for (name, shape, m, c, focus, most) in [
        ("metal", &ball, &metal, side, 29.0, 0.1),
        ("blurred metal", &ball, &metal, side, 26.0, 0.1),
        ("glass", &ball, &glass, back, 29.0, 0.1),
        ("blurred glass", &ball, &glass, back, 26.0, 0.1),
        ("metal wire", &wire, &metal, v3(-30.0, 0.0, 30.0), 30.0, 0.12),
        ("glass wire", &wire, &glass, v3(45.0, 0.0, -40.0), 30.0, 0.12),
    ] {
        let chance = light(shape, m, c, focus, true, 16384, 1);
        let asked: Vec<f32> = (0..SEEDS).map(|seed| light(shape, m, c, focus, false, 16, seed)).collect();
        let mean = asked.iter().sum::<f32>() / SEEDS as f32;
        let noise = (asked.iter().map(|a| (a / mean - 1.0).powi(2)).sum::<f32>() / SEEDS as f32).sqrt();
        println!("{name}: {mean} by asking, {chance} by chance, noise {noise}");
        assert!((mean / chance - 1.0).abs() < most, "{name}: {mean} by asking, {chance} by chance");
        assert!(noise < most, "{name}: {noise}");
    }
}
