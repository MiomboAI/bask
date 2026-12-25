//! Light that lit places send on agrees with light that paths meet by
//! accident.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::{shapes, Mesh};
use em_render::{render, Settings, ShotCache};
use em_scene::*;

const SIDE: usize = 64;
const BLOCK: usize = 16;

/// A corner with a bulb close to the wall, above a board that keeps its light
/// from the floor, in blocks of the picture.
fn corner(exact: bool, spp: u32) -> Vec<f32> {
    let gray = |v: f32| material(&[(Slot::ColorR, v), (Slot::ColorG, v), (Slot::ColorB, v), (Slot::Rough, 0.5)], |_| {});
    let (c, r) = (v3(0.0, 24.0, -26.0), 1.0);
    let at = |mut m: Mesh, xf: Xf| {
        m.transform(&xf);
        m
    };
    let wall = at(shapes::plane(60.0, 60.0), Xf::translate(v3(0.0, 30.0, -30.0)) * Xf::rotate(V3::X, std::f32::consts::FRAC_PI_2));
    let board = at(shapes::rounded_box(v3(20.0, 1.0, 12.0), 0.0, 0), Xf::translate(v3(0.0, 20.0, -24.0)));
    let bulb = Item { light: Some(0), ..item(at(shapes::sphere(r, 32), Xf::translate(c)), gray(0.0), 4) };
    let scene = Scene {
        items: vec![item(shapes::plane(60.0, 60.0), gray(0.6), 1), item(wall, gray(0.8), 2), item(board, gray(0.5), 3), bulb],
        lights: vec![Light::new(LightShape::Sphere { c, r }, V3::splat(1e4))],
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, 60.0, 40.0), v3(0.0, 0.0, 0.0), V3::Y); 2],
            fstop: 64.0,
            focus: [70.0; 2],
            ..Camera::default()
        },
        ..Scene::default()
    };
    let set = Settings { w: SIDE, h: SIDE, spp, bounces: 3, exact, ..Settings::default() };
    let px = render(&scene, &mut ShotCache::default(), &set).beauty();
    let n = SIDE / BLOCK;
    let mut out = vec![0.0; n * n];
    for (i, p) in px.iter().enumerate() {
        out[i / SIDE / BLOCK * n + i % SIDE / BLOCK] += p.x / (BLOCK * BLOCK) as f32;
    }
    out
}

#[test]
fn spots_agree_with_chance() {
    let (spots, chance) = (corner(false, 128), corner(true, 512));
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    let (s, c) = (mean(&spots), mean(&chance));
    // If the bulb did not hide the wall behind it, there would be more.
    assert!((s / c - 1.0).abs() < 0.02, "{s} with spots, {c} by chance");
    for (i, (s, c)) in spots.iter().zip(&chance).enumerate() {
        assert!((s - c).abs() < 0.08 * (c + mean(&chance)), "block {i}: {s} with spots, {c} by chance");
    }
}
