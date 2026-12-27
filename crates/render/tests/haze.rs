//! Haze whose light is known by place looks like haze that is lit anew on
//! every way through it, in the open and behind walls.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Settings, ShotCache};
use em_scene::*;

const SIDE: usize = 64;
const BLOCK: usize = 16;

/// Under an even sky, on the left open land and on the right a tunnel, all
/// black: what is bright is the haze, which hangs in wisps. Means over blocks
/// of the picture.
fn tunnel(exact: bool, spp: u32) -> Vec<f32> {
    let black = material(&[(Slot::Spec, 0.0), (Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0)], |_| {});
    let boards = [
        (v3(-3e3, -10.0, -3e3), v3(3e3, 0.0, 900.0)),
        (v3(-10.0, 0.0, -2e3), v3(0.0, 300.0, 0.0)),
        (v3(400.0, 0.0, -2e3), v3(410.0, 300.0, 0.0)),
        (v3(-10.0, 300.0, -2e3), v3(410.0, 310.0, 0.0)),
        (v3(-10.0, 0.0, -2010.0), v3(410.0, 310.0, -2e3)),
    ];
    let board = |(k, (lo, hi)): (usize, &(V3, V3))| {
        let mut mesh = shapes::rounded_box(*hi - *lo, 0.0, 0);
        mesh.transform(&Xf::translate(v3((lo.x + hi.x) * 0.5, lo.y, (lo.z + hi.z) * 0.5)));
        item(mesh, black.clone(), k as u64 + 1)
    };
    let (eye, at) = (v3(-5.0, 150.0, 500.0), v3(-5.0, 160.0, -500.0));
    let scene = Scene {
        items: boards.iter().enumerate().map(board).collect(),
        env: Env::Uniform(V3::splat(1e3)),
        haze: Some(Haze { scatter: V3::splat(6e-4), absorb: V3::ZERO, g: 0.6, round: 0.0, through: 0.0, base: 0.0, half_height: 2e3, wisps: 0.5, drift: V3::ZERO }),
        camera: Camera { xf: [Xf::look_at(eye, at, V3::Y); 2], fstop: 64.0, focus: [1e3; 2], ..Camera::default() },
        ..Scene::default()
    };
    let set = Settings { w: SIDE, h: SIDE, spp, bounces: 4, exact, ..Settings::default() };
    let n = SIDE / BLOCK;
    let mut out = vec![0.0; n * n];
    for (i, p) in render(&scene, &mut ShotCache::default(), &set).beauty().iter().enumerate() {
        out[i / SIDE / BLOCK * n + i % SIDE / BLOCK] += p.luma() / (BLOCK * BLOCK) as f32;
    }
    out
}

#[test]
fn what_places_know_is_what_looks_find() {
    let (known, found) = (tunnel(false, 64), tunnel(true, 512));
    let bright = found.iter().copied().fold(0.0, f32::max);
    let dim = found.iter().copied().fold(f32::MAX, f32::min);
    assert!(dim < 0.5 * bright, "from {dim} to {bright}");
    for (i, (k, f)) in known.iter().zip(&found).enumerate() {
        assert!((k - f).abs() < 0.05 * f + 0.004 * bright, "block {i}: {k} known, {f} found");
    }
}
