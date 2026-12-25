//! Light followed from the lamp agrees with light found from the camera.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::{shapes, Mesh};
use em_render::{render, Settings, ShotCache};
use em_scene::*;
use std::sync::Arc;

const SIDE: usize = 96;
const BLOCK: usize = 16;

/// Brightness of `items` in blocks of a picture taken from `eye` cm above the
/// middle, or below it.
fn blocks(mut items: Vec<Item>, (light, body): (&LightShape, &Mesh), eye: f32, caustics: f32, spp: u32) -> Vec<f32> {
    items.push(Item { light: Some(0), no_shadow: true, ..item(body.clone(), Arc::new(Material::default()), 3) });
    let scene = Scene {
        items,
        lights: vec![Light::new(light.clone(), V3::splat(1000.0))],
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, eye, 0.0), V3::ZERO, V3::Z); 2],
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

fn at(mut m: Mesh, p: V3) -> Mesh {
    m.transform(&Xf::translate(p));
    m
}

fn sum(v: &[f32]) -> f32 {
    v.iter().sum()
}

fn clear() -> Arc<Material> {
    material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
        m.interior = Some(Medium { absorb: V3::splat(0.05), ..Medium::VACUUM });
    })
}

fn slab() -> Mesh {
    at(shapes::rounded_box(v3(9.0, 2.0, 7.0), 0.3, 4), v3(0.0, 2.0, 0.0))
}

fn assert_alike(name: &str, beams: &[f32], chance: &[f32]) {
    let bright = chance.iter().cloned().fold(0.0, f32::max);
    for (i, (b, c)) in beams.iter().zip(chance).enumerate() {
        assert!((b - c).abs() < 0.05 * bright, "{name}, block {i}: {b} by beams, {c} by chance");
    }
}

/// The camera looks at the underside of a thin floor on which the light
/// falls, so nothing is in its way.
#[test]
fn beams_agree_with_chance() {
    let ball = at(shapes::sphere(3.0, 96), v3(0.0, 4.0, 0.0));
    let (high, side) = (v3(3.0, 22.0, 2.0), v3(-4.0, 24.0, 0.0));
    let bulb = (&LightShape::Sphere { c: high, r: 4.0 }, &at(shapes::sphere(4.0, 64), high));
    let panel = LightShape::Rect { c: side, u: v3(5.0, 0.0, 0.0), v: v3(0.0, 0.0, 5.0) };
    let panel = (&panel, &at(shapes::plane(10.0, 10.0), side));
    let black = material(&[(Slot::Spec, 0.0), (Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0)], |_| {});
    let paper = material(&[(Slot::Spec, 0.0), (Slot::Through, 1.0)], |_| {});
    for (name, shape, light) in [("ball", &ball, bulb), ("slab", &slab(), panel)] {
        let floor = |m: &Arc<Material>, caustics: f32, spp: u32| {
            let items = vec![item(shapes::plane(60.0, 60.0), paper.clone(), 1), item(shape.clone(), m.clone(), 2)];
            blocks(items, light, -30.0, caustics, spp)
        };
        let (beams, chance) = (floor(&clear(), 1.0, 4), floor(&clear(), 0.0, 600));
        let past = sum(&floor(&black, 0.0, 32));
        let (sent, found) = (sum(&beams) - past, sum(&chance) - past);
        assert!((sent / found - 1.0).abs() < 0.04, "{name} passes on {sent} by beams, {found} by chance");
        assert_alike(name, &beams, &chance);
    }
}

/// Seen from above through the surface that the light came in by, a floor
/// under water is as bright by beams as by chance.
#[test]
fn a_floor_under_water_is_as_bright_as_it_should_be() {
    let c = v3(14.0, 22.0, 2.0);
    let bulb = (&LightShape::Sphere { c, r: 4.0 }, &at(shapes::sphere(4.0, 64), c));
    let floor = |caustics: f32, spp: u32| {
        // The slab reaches from 2 to 4 cm.
        let ground = at(shapes::plane(60.0, 60.0), v3(0.0, 2.5, 0.0));
        let items = vec![item(ground, material(&[(Slot::Spec, 0.0)], |_| {}), 1), item(slab(), clear(), 2)];
        blocks(items, bulb, 30.0, caustics, spp)
    };
    let (beams, chance) = (floor(1.0, 16), floor(0.0, 600));
    let (by_beams, by_chance) = (sum(&beams), sum(&chance));
    assert!((by_beams / by_chance - 1.0).abs() < 0.03, "{by_beams} by beams, {by_chance} by chance");
    assert_alike("water", &beams, &chance);
}
