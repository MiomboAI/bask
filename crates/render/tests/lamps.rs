//! The disc of a lamp out of focus is as clean where something cuts it or where it
//! is smeared as anywhere else.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Settings, ShotCache};
use em_scene::*;

const SIDE: usize = 96;

/// Light in the rows of a picture with one small lamp whose disc is 74 pixels wide.
/// During the exposure the camera turns until the lamp is `panned` pixels further
/// left. Some of it is behind a board, if there is one, which has its edge at the
/// first or the last number of cm as the shutter opens or closes.
fn disc(panned: f32, board: Option<[f32; 2]>) -> Vec<f32> {
    let lamp = v3(0.0, 0.0, -100.0);
    let bulb = Item { light: Some(0), xf: [Xf::translate(lamp); 2], ..item(shapes::sphere(0.05, 16), Default::default(), 1) };
    let mut items = vec![bulb];
    if let Some(edges) = board {
        let black = material(&[(Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0), (Slot::Spec, 0.0)], |_| {});
        let xf = edges.map(|x| Xf::translate(v3(x + 10.0, -20.0, -60.0)));
        items.push(Item { xf, ..item(shapes::rounded_box(v3(20.0, 40.0, 0.1), 0.0, 0), black, 2) });
    }
    let mut camera = Camera { focal: 85.0, sensor: 5.0, fstop: 1.4, focus: [400.0; 2], blades: 0, flaws: 0.0, ..Camera::default() };
    let turn = panned * 2.0 / SIDE as f32 * camera.half_width();
    camera.xf = [Xf::ID, Xf::look_at(V3::ZERO, v3(turn, 0.0, -1.0), V3::Y)];
    let scene = Scene { items, lights: vec![Light::new(LightShape::Sphere { c: lamp, r: 0.05 }, V3::splat(1000.0))], camera, ..Scene::default() };
    let set = Settings { w: SIDE, h: SIDE, spp: 1, bounces: 2, ..Settings::default() };
    render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.y).collect()
}

/// How far the rows of the picture `of` differ from each other along a column, at
/// most, and how far each fourth of them does on the whole, next to its light.
fn uneven(rows: std::ops::Range<usize>, of: &dyn Fn(usize, usize) -> f32, columns: std::ops::Range<usize>) -> (f32, f32) {
    let mean = |x: usize, from: usize, step: usize| {
        let all: Vec<f32> = rows.clone().skip(from).step_by(step).map(|y| of(x, y)).collect();
        all.iter().sum::<f32>() / all.len() as f32
    };
    let most = (0..SIDE).map(|x| mean(x, 0, 1)).fold(0.0, f32::max);
    let one = columns.clone().map(|x| rows.clone().map(|y| (of(x, y) - mean(x, 0, 1)).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
    let fourth = columns.map(|x| (0..4).map(|k| (mean(x, k, 4) - mean(x, 0, 1)).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
    (one / most, fourth / most)
}

#[test]
fn what_stands_before_a_lamp_cuts_its_disc_cleanly() {
    let whole = disc(0.0, None);
    // At rest, and moving by 8 pixels of the disc.
    for edges in [[0.1, 0.1], [0.0, 0.26]] {
        let cut = disc(0.0, Some(edges));
        let left = |x: usize, y: usize| cut[y * SIDE + x] / whole[y * SIDE + x];
        let (one, fourth) = uneven(36..60, &left, 24..72);
        assert!(one < 0.07 && fourth < 0.015, "{edges:?}: {one} {fourth}");
        // It lets through all on one side and nothing on the other.
        let (a, b) = (left(26, 48), left(70, 48));
        assert!(a.min(b) < 0.01 && a.max(b) > 0.99, "{edges:?}: {a} {b}");
    }
}

#[test]
fn a_disc_is_smeared_without_a_comb() {
    for far in [3.0, 9.0, 30.0] {
        let smear = disc(far, None);
        // Next to the rim rows differ, as the disc is round.
        let at = |x: usize, y: usize| smear[y * SIDE + x];
        let line = |k: usize| (32..64).filter(|y| y % 4 == k).map(|y| (0..SIDE).map(|x| at(x, y)).sum::<f32>()).sum::<f32>();
        let all = (0..4).map(line).sum::<f32>() / 4.0;
        assert!((0..4).all(|k| (line(k) / all - 1.0).abs() < 0.01), "{far}");
        // Down a column through the middle light changes by little from row to row.
        let x = SIDE / 2 - (far * 0.5) as usize;
        let most = (30..65).map(|y| (at(x, y + 1) - at(x, y)).abs()).fold(0.0, f32::max);
        assert!(most < 0.05 * at(x, 48), "{far}: {most} of {}", at(x, 48));
        // And along the way it comes and goes without steps.
        let bend = (1..SIDE - 1).map(|x| (at(x - 1, 48) + at(x + 1, 48) - 2.0 * at(x, 48)).abs()).fold(0.0, f32::max);
        assert!(far < 9.0 || bend < 0.12 * at(x, 48), "{far}: {bend} of {}", at(x, 48));
    }
}
