//! Light that lit places send on agrees with light that paths meet by
//! accident.

mod common;

use common::{item, material};
use em_base::hash::Rng;
use em_base::{v3, Fx8, Mx8, V3x8, Xf, LANES, V3};
use em_field::Machine;
use em_geo::{shapes, Mesh};
use em_render::matter::Sight;
use em_render::{render, Prepared, Settings, ShotCache};
use em_scene::*;
use std::array::from_fn;
use std::f32::consts::FRAC_PI_2;

const SIDE: usize = 64;
const BLOCK: usize = 16;

/// A corner with a bulb close to the wall, above a board that keeps its light
/// from the floor. To the right of the bulb there may be `sheets` that throw no
/// shadow, and farther on is another wall. The first is of plaster or of
/// `metal`. All but the walls is dark, so that light which has been around for
/// longer does not matter.
fn corner(sheets: usize, metal: f32) -> Scene {
    let of = |v: f32, metal: f32| {
        let set = [(Slot::ColorR, v), (Slot::ColorG, v), (Slot::ColorB, v), (Slot::Rough, 0.5), (Slot::Metal, metal)];
        material(&set, |_| {})
    };
    let gray = |v: f32| of(v, 0.0);
    let (c, r) = (v3(0.0, 24.0, -26.0), 1.0);
    let at = |mut m: Mesh, xf: Xf| {
        m.transform(&xf);
        m
    };
    let upright = |x: f32| Xf::translate(v3(x, 24.0, -10.0)) * Xf::rotate(V3::Z, FRAC_PI_2);
    let wall = at(shapes::plane(60.0, 60.0), Xf::translate(v3(0.0, 30.0, -30.0)) * Xf::rotate(V3::X, FRAC_PI_2));
    let board = at(shapes::rounded_box(v3(20.0, 1.0, 12.0), 0.0, 0), Xf::translate(v3(0.0, 20.0, -24.0)));
    let bulb = Item { light: Some(0), ..item(at(shapes::sphere(r, 32), Xf::translate(c)), gray(0.0), 4) };
    let far = item(at(shapes::plane(24.0, 20.0), upright(58.0)), gray(0.8), 5);
    let sheet = |k: usize| Item { no_shadow: true, ..item(at(shapes::plane(22.0, 19.0), upright(23.0 + k as f32)), gray(0.8), 6 + k as u64) };
    let mut items = vec![item(shapes::plane(60.0, 60.0), gray(0.05), 1), item(wall, of(0.8, metal), 2), item(board, gray(0.05), 3), bulb, far];
    items.extend((0..sheets).map(sheet));
    Scene {
        items,
        lights: vec![Light::new(LightShape::Sphere { c, r }, V3::splat(1e4))],
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, 60.0, 40.0), v3(0.0, 0.0, 0.0), V3::Y); 2],
            fstop: 64.0,
            focus: [70.0; 2],
            ..Camera::default()
        },
        ..Scene::default()
    }
}

fn settings(exact: bool, spp: u32) -> Settings {
    // What is known by place has bounced once before the count begins again.
    Settings { w: SIDE, h: SIDE, spp, bounces: if exact { 4 } else { 3 }, exact, ..Settings::default() }
}

/// The picture in blocks.
fn blocks(scene: &Scene, exact: bool, spp: u32) -> Vec<f32> {
    let px = render(scene, &mut ShotCache::default(), &settings(exact, spp)).beauty();
    let n = SIDE / BLOCK;
    let mut out = vec![0.0; n * n];
    for (i, p) in px.iter().enumerate() {
        out[i / SIDE / BLOCK * n + i % SIDE / BLOCK] += p.x / (BLOCK * BLOCK) as f32;
    }
    out
}

/// If the bulb did not hide the wall behind it, there would be more light.
#[test]
fn spots_agree_with_chance() {
    for metal in [0.0, 1.0] {
        let scene = corner(0, metal);
        let spots = Prepared::new(&scene, &mut ShotCache::default(), &settings(false, 128)).spots;
        assert!(!spots.is_empty(), "metal {metal}: nobody asks");
        let (spots, chance) = (blocks(&scene, false, 128), blocks(&scene, true, 512));
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        let (s, c) = (mean(&spots), mean(&chance));
        assert!((s / c - 1.0).abs() < 0.02, "metal {metal}: {s} with spots, {c} by chance");
        for (i, (s, c)) in spots.iter().zip(&chance).enumerate() {
            assert!((s - c).abs() < 0.08 * (c + mean(&chance)), "metal {metal}, block {i}: {s} with spots, {c} by chance");
        }
    }
}

/// Light that comes to a place at `p`, which looks to the right, from places
/// lit past so many sheets.
fn asked(sheets: usize, p: V3) -> f32 {
    const ROUNDS: usize = 8192;
    let scene = corner(sheets, 0.0);
    let r = Prepared::new(&scene, &mut ShotCache::default(), &settings(false, 128));
    let mut rng = Rng::new(1);
    let (mut sights, mut lit) = (vec![], vec![]);
    for _ in 0..ROUNDS {
        let mut u = || Fx8::from_array(from_fn(|_| rng.f()));
        let looks = r.spots.ask(V3x8::splat(p), V3x8::splat(V3::X), Mx8::splat(true), Fx8::zero(), (u(), u())).looks;
        for l in (0..LANES).filter(|&l| looks.pdf.lane(l) > 0.0) {
            let d = looks.d.lane(l);
            sights.push(Sight::to_light(p, d, looks.dist.lane(l), looks.goal(l), 0.5, 1));
            lit.push(looks.radiance.lane(l).x * d.x);
        }
    }
    r.dim(&mut Machine::default(), &mut sights.iter_mut().collect::<Vec<_>>());
    sights.iter().zip(&lit).map(|(s, lit)| s.left.x * lit).sum::<f32>() / (ROUNDS * LANES) as f32
}

/// The light of the bulb gets through all of them, but whoever looks for a lit
/// place behind the first sees the first.
#[test]
fn what_throws_no_shadow_hides_lit_places() {
    for (few, x) in [(0, 45.0), (1, 5.0)] {
        let (few, many) = (asked(few, v3(x, 24.0, -10.0)), asked(14, v3(x, 24.0, -10.0)));
        assert!(few > 0.0 && (many / few - 1.0).abs() < 0.05, "at {x}: {few} with few sheets, {many} with many");
    }
}
