//! Every pixel knows how far out of focus is what it shows.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::{shapes, Mesh};
use em_render::{render, Settings, ShotCache};
use em_scene::*;

const SIDE: usize = 60;
/// Half the width of the picture at unit distance.
const WIDE: f32 = 0.36;

/// A board at the depth `z` that fills one of five columns of the picture if
/// it is `far` away along the view.
fn board(column: usize, far: f32, z: f32) -> Mesh {
    let half = WIDE * far;
    let mut m = shapes::rounded_box(v3(0.4 * half, 4.0 * half, 0.2), 0.0, 0);
    // It stands on its foot.
    m.transform(&Xf::translate(v3((0.4 * column as f32 - 0.8) * half, -2.0 * half, z)));
    m
}

#[test]
fn blur_discs_are_as_large_as_the_lens_makes_them() {
    let grey = material(&[(Slot::ColorR, 0.5), (Slot::ColorG, 0.5), (Slot::ColorB, 0.5)], |_| {});
    let mirror = material(&[(Slot::ColorR, 0.9), (Slot::ColorG, 0.9), (Slot::ColorB, 0.9), (Slot::Metal, 1.0), (Slot::Rough, 0.0)], |_| {});
    let glow = material(&[(Slot::EmitR, 9.0), (Slot::EmitG, 9.0), (Slot::EmitB, 9.0)], |_| {});
    let lamp = LightShape::Rect { c: v3(0.0, 0.0, -199.8), u: v3(0.2 * WIDE * 200.0, 0.0, 0.0), v: v3(0.0, 2.0 * WIDE * 200.0, 0.0) };
    let camera = Camera { xf: [Xf::ID; 2], focal: 50.0, sensor: 36.0, fstop: 2.8, focus: [100.0; 2], flaws: 0.0, ..Camera::default() };
    let scene = Scene {
        items: vec![
            item(board(0, 100.0, -100.1), grey.clone(), 1),
            item(board(1, 300.0, -300.1), grey.clone(), 2),
            Item { light: Some(0), ..item(board(2, 200.0, -200.1), glow, 3) },
            // It shows a board behind the camera, 150 away by way of it.
            item(board(3, 50.0, -50.1), mirror, 4),
            item(board(3, 150.0, 50.1), grey, 5),
        ],
        lights: vec![Light::new(lamp, V3::splat(9.0))],
        env: Env::Uniform(V3::ONE),
        camera: camera.clone(),
        ..Scene::default()
    };
    let set = Settings { w: SIDE, h: SIDE, spp: 4, ..Settings::default() };
    let f = render(&scene, &mut ShotCache::default(), &set);
    let disc = |far: f32| camera.pupil() * (1.0 / 100.0 - 1.0 / far).abs() / (2.0 * camera.half_pixel(SIDE));
    for (column, far) in [100.0, 300.0, 200.0, 150.0, f32::INFINITY].into_iter().enumerate() {
        let (got, want) = (f.guides.blur[SIDE / 2 * SIDE + 12 * column + 6], disc(far));
        assert!((got - want).abs() < 0.05 * want + 0.03, "column {column}: {got}, not {want}");
    }
}

/// Balls of polished metal, not all of them perfect mirrors, stand far behind what the
/// lens is focused on, and show the sky, a lamp and a board. Nothing in them is
/// sharper than they are themselves.
#[test]
fn what_shows_in_blurred_metal_is_blurred() {
    let metal = |rough: f32| material(&[(Slot::ColorR, 0.9), (Slot::ColorG, 0.9), (Slot::ColorB, 0.9), (Slot::Metal, 1.0), (Slot::Rough, rough)], |_| {});
    let grey = material(&[(Slot::ColorR, 0.5), (Slot::ColorG, 0.5), (Slot::ColorB, 0.5)], |_| {});
    let glow = material(&[(Slot::EmitR, 9.0), (Slot::EmitG, 9.0), (Slot::EmitB, 9.0)], |_| {});
    let moved = |mut m: Mesh, to: V3| {
        m.transform(&Xf::translate(to));
        m
    };
    let ball = |x: f32| moved(shapes::sphere(30.0, 48), v3(x, 0.0, -300.0));
    let camera = Camera { xf: [Xf::ID; 2], focal: 50.0, sensor: 36.0, fstop: 2.8, focus: [100.0; 2], flaws: 0.0, ..Camera::default() };
    let lamp = LightShape::Rect { c: v3(60.0, 80.0, 20.0), u: v3(30.0, 0.0, 0.0), v: v3(0.0, -30.0, 0.0) };
    let board = |x: f32, y: f32| moved(shapes::rounded_box(v3(60.0, 60.0, 0.4), 0.0, 0), v3(x, y, 20.0));
    let scene = Scene {
        items: vec![
            item(ball(-35.0), metal(0.0), 1),
            item(ball(35.0), metal(0.1), 2),
            Item { light: Some(0), ..item(board(60.0, 50.0), glow, 3) },
            item(board(-60.0, 50.0), grey, 4),
        ],
        lights: vec![Light::new(lamp, V3::splat(9.0))],
        env: Env::Uniform(V3::ONE),
        camera: camera.clone(),
        ..Scene::default()
    };
    let set = Settings { w: SIDE, h: SIDE, spp: 16, ..Settings::default() };
    let f = render(&scene, &mut ShotCache::default(), &set);
    let own = camera.pupil() * (1.0f32 / 100.0 - 1.0 / 270.0) / (2.0 * camera.half_pixel(SIDE));
    let sharp = f.guides.blur.iter().filter(|b| **b < 0.95 * own).count();
    assert_eq!(sharp, 0, "pixels seem sharper than the {own} of a ball");
}
