//! What is out of focus looks as if every path had been followed, but with far
//! less noise.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Settings, ShotCache};
use em_scene::*;

const SIDE: usize = 96;

fn block(at: V3, size: V3, rgb: V3, rough: f32, id: u64) -> Item {
    let mut mesh = shapes::rounded_box(size, 0.0, 0);
    mesh.transform(&Xf::translate(at));
    let set = [(Slot::ColorR, rgb.x), (Slot::ColorG, rgb.y), (Slot::ColorB, rgb.z), (Slot::Spec, 1.0), (Slot::Rough, rough)];
    item(mesh, material(&set, |_| {}), id)
}

/// A shelf with coloured blocks by a wall, far behind what the lens is focused
/// on. A lamp stands on it, the sky lights it from the front, and a polished
/// tray mirrors both.
fn shelf(exact: bool, spp: u32) -> Vec<V3> {
    let mut items = vec![
        block(v3(0.0, -10.0, -330.0), v3(600.0, 10.0, 160.0), v3(0.5, 0.33, 0.2), 0.4, 1),
        block(v3(0.0, 0.0, -400.0), v3(600.0, 300.0, 10.0), v3(0.7, 0.68, 0.6), 0.6, 2),
        block(v3(40.0, 0.0, -300.0), v3(60.0, 2.0, 40.0), V3::splat(0.05), 0.02, 3),
    ];
    let colors = [v3(0.7, 0.1, 0.1), v3(0.1, 0.4, 0.15), v3(0.1, 0.2, 0.6), v3(0.8, 0.7, 0.2)];
    items.extend((0..8).map(|k| block(v3(k as f32 * 9.0 - 90.0, 0.0, -350.0), v3(8.0, 40.0 + (k % 3) as f32 * 6.0, 25.0), colors[k % 4], 0.5, 10 + k as u64)));
    let bulb = Light::new(LightShape::Sphere { c: v3(70.0, 45.0, -340.0), r: 6.0 }, V3::splat(4e4));
    let (eye, at) = (v3(0.0, 40.0, 60.0), v3(0.0, 20.0, -340.0));
    let camera = Camera { xf: [Xf::look_at(eye, at, V3::Y); 2], focal: 85.0, fstop: 1.4, focus: [60.0; 2], ..Camera::default() };
    let scene = Scene { items, lights: vec![bulb], env: Env::Uniform(V3::splat(300.0)), camera, ..Scene::default() };
    let set = Settings { w: SIDE, h: SIDE, spp, exact, ..Settings::default() };
    render(&scene, &mut ShotCache::default(), &set).beauty()
}

/// Root of the mean square of relative differences, block by block.
fn differ(a: &[V3], b: &[V3], block: usize) -> f32 {
    let mean = |px: &[V3], x: usize, y: usize| {
        (0..block * block).fold(0.0, |s, k| s + px[(y * block + k / block) * SIDE + x * block + k % block].luma())
    };
    let (across, all) = (SIDE / block, a.len() / (block * block));
    let sum: f32 = (0..all).map(|i| (mean(a, i % across, i / across) / mean(b, i % across, i / across) - 1.0).powi(2)).sum();
    (sum / all as f32).sqrt()
}

#[test]
fn blurred_things_have_their_light_without_its_noise() {
    let (truth, known) = (shelf(true, 1024), shelf(false, 8));
    let off = differ(&known, &truth, 12);
    assert!(off < 0.03, "blocks are off by {off}");
    // On the wall, where all is of one colour.
    let wall = 0..SIDE * SIDE / 4;
    let noise = |px: &[V3]| differ(&px[wall.clone()], &truth[wall.clone()], 1);
    let (few, noise) = (noise(&shelf(true, 8)), noise(&known));
    assert!(noise < few * 0.45, "pixels are off by {noise}, and by {few} without places");
}
