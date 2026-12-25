//! Light followed through a body from the lamp agrees with light found by
//! walks from the camera.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Settings, ShotCache};
use em_scene::*;

/// A body gets as many walks as it has pixels; there must be enough of them
/// for blocks to come out right.
const SIDE: usize = 256;
const BLOCK: usize = 64;

/// A block of wax, turned and scaled, between a lamp and the camera, in blocks
/// of the picture.
fn wax(exact: bool, spp: u32) -> Vec<V3> {
    let set = [(Slot::ColorR, 0.95), (Slot::ColorG, 0.8), (Slot::ColorB, 0.5), (Slot::Spec, 0.0), (Slot::Sss, 1.0)];
    let wax = material(&set, |m| m.sss_radius = v3(1.5, 1.0, 0.6));
    let bulb = LightShape::Sphere { c: v3(4.0, 3.0, -9.0), r: 0.5 };
    let sun = LightShape::Sun { dir: v3(-0.6, 0.5, 0.4).norm(), angle: 0.02 };
    let at = Xf::rotate(V3::Y, 0.7) * Xf::scale(V3::splat(2.0));
    let scene = Scene {
        items: vec![Item { xf: [at; 2], ..item(shapes::rounded_box(v3(2.4, 3.0, 1.6), 0.3, 4), wax, 1) }],
        lights: [(bulb, 5e3), (sun, 6e2)].map(|(shape, e)| Light::new(shape, V3::splat(e))).to_vec(),
        camera: Camera { xf: [Xf::look_at(v3(0.0, 0.0, 30.0), V3::ZERO, V3::Y); 2], fstop: 64.0, focus: [30.0; 2], ..Camera::default() },
        ..Scene::default()
    };
    let set = Settings { w: SIDE, h: SIDE, spp, bounces: 1, exact, ..Settings::default() };
    let px = render(&scene, &mut ShotCache::default(), &set).beauty();
    let n = SIDE / BLOCK;
    let mut out = vec![V3::ZERO; n * n];
    for (i, p) in px.iter().enumerate() {
        out[i / SIDE / BLOCK * n + i % SIDE / BLOCK] += *p / (BLOCK * BLOCK) as f32;
    }
    out
}

#[test]
fn glow_agrees_with_chance() {
    let (glow, chance) = (wax(false, 4), wax(true, 32));
    let bright = chance.iter().fold(V3::ZERO, |m, c| m.max(*c));
    for (i, (g, c)) in glow.iter().zip(&chance).enumerate() {
        let off = ((*g - *c) / bright).map(f32::abs).max_comp();
        assert!(off < 0.05, "block {i}: {g:?} followed, {c:?} by chance, brightest {bright:?}");
    }
}
