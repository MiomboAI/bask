//! Light known by place agrees with light that is followed all the way, stays
//! on its side of a wall, and does not depend on who worked it out.

mod common;

use common::{item, material};
use em_base::{par, v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Prepared, Settings, ShotCache};
use em_scene::*;

const SIDE: usize = 64;
const BLOCK: usize = 16;

/// A block between two corners.
fn board(lo: V3, hi: V3, rgb: V3, id: u64) -> Item {
    glossy(lo, hi, rgb, 0.0, id)
}

/// One with a sheen as of waxed wood where `spec` is 1.
fn glossy(lo: V3, hi: V3, rgb: V3, spec: f32, id: u64) -> Item {
    polished(lo, hi, rgb, spec, 0.4, id)
}

fn polished(lo: V3, hi: V3, rgb: V3, spec: f32, rough: f32, id: u64) -> Item {
    let mut mesh = shapes::rounded_box(hi - lo, 0.0, 0);
    mesh.transform(&Xf::translate(v3((lo.x + hi.x) * 0.5, lo.y, (lo.z + hi.z) * 0.5)));
    let set = [(Slot::ColorR, rgb.x), (Slot::ColorG, rgb.y), (Slot::ColorB, rgb.z), (Slot::Spec, spec), (Slot::Rough, rough)];
    item(mesh, material(&set, |_| {}), id)
}

fn scene(items: Vec<Item>, lights: Vec<Light>, sky: f32, eye: V3, at: V3) -> Scene {
    let camera = Camera { xf: [Xf::look_at(eye, at, V3::Y); 2], fstop: 64.0, focus: [(at - eye).len(); 2], ..Camera::default() };
    Scene { items, lights, env: Env::Uniform(V3::splat(sky)), camera, ..Scene::default() }
}

fn shoot(items: Vec<Item>, lights: Vec<Light>, sky: f32, eye: V3, at: V3, exact: bool, spp: u32) -> Vec<V3> {
    let scene = scene(items, lights, sky, eye, at);
    // What is known by place has bounced twice before the count begins again.
    let bounces = if exact { 10 } else { 8 };
    let set = Settings { w: SIDE, h: SIDE, spp, bounces, exact, ..Settings::default() };
    render(&scene, &mut ShotCache::default(), &set).beauty()
}

/// Means over blocks of the picture.
fn blocks(px: &[V3]) -> Vec<V3> {
    let n = SIDE / BLOCK;
    let mut out = vec![V3::ZERO; n * n];
    for (i, p) in px.iter().enumerate() {
        out[i / SIDE / BLOCK * n + i % SIDE / BLOCK] += *p / (BLOCK * BLOCK) as f32;
    }
    out
}

/// A room 4 m wide with a window on the left, where the sun comes in, and a
/// chest near the far corner. From low angles the dark floor mirrors more
/// light than it scatters.
fn room(eye: V3, at: V3, exact: bool, spp: u32) -> Vec<V3> {
    let (white, red, wood) = (v3(0.8, 0.78, 0.72), v3(0.7, 0.3, 0.2), v3(0.5, 0.33, 0.2));
    let items = vec![
        glossy(v3(-210.0, -10.0, -210.0), v3(210.0, 0.0, 210.0), wood * 0.3, 1.0, 1),
        board(v3(-210.0, 260.0, -210.0), v3(210.0, 270.0, 210.0), white, 2),
        board(v3(-210.0, 0.0, -210.0), v3(210.0, 260.0, -200.0), white, 3),
        board(v3(-210.0, 0.0, 200.0), v3(210.0, 260.0, 210.0), white, 4),
        board(v3(200.0, 0.0, -200.0), v3(210.0, 260.0, 200.0), red, 5),
        board(v3(-210.0, 0.0, -200.0), v3(-200.0, 90.0, 200.0), white, 6),
        board(v3(-210.0, 210.0, -200.0), v3(-200.0, 260.0, 200.0), white, 7),
        board(v3(-210.0, 90.0, -200.0), v3(-200.0, 210.0, -60.0), white, 8),
        board(v3(-210.0, 90.0, 60.0), v3(-200.0, 210.0, 200.0), white, 9),
        board(v3(60.0, 0.0, -150.0), v3(150.0, 60.0, -90.0), wood, 10),
    ];
    let sun = LightShape::Sun { dir: v3(-0.75, 0.6, 0.25).norm(), angle: 0.01 };
    let lights = vec![Light::new(sun, V3::splat(5e4))];
    shoot(items, lights, 3e3, eye, at, exact, spp)
}

fn corner(exact: bool, spp: u32) -> Vec<V3> {
    room(v3(100.0, 140.0, 190.0), v3(20.0, 90.0, -100.0), exact, spp)
}

#[test]
fn known_light_agrees_with_followed_light() {
    let (known, followed) = (blocks(&corner(false, 128)), blocks(&corner(true, 1024)));
    let mean = followed.iter().map(|c| c.luma()).sum::<f32>() / followed.len() as f32;
    for (i, (k, f)) in known.iter().zip(&followed).enumerate() {
        assert!((*k - *f).map(f32::abs).max_comp() < 0.04 * (f.luma() + 0.1 * mean), "block {i}: {k:?} known, {f:?} followed");
    }
}

/// The wall under the window looks at a brown floor. That mirrors the white
/// window, but not back to where the light came from; and it is rough, which
/// sends more than its share back there.
#[test]
fn places_remember_neither_gloss_nor_grain_and_paths_make_up_for_it() {
    let below = |exact: bool, spp: u32| {
        let px = room(v3(-120.0, 40.0, 0.0), v3(-200.0, 40.0, 0.0), exact, spp);
        px.iter().fold(V3::ZERO, |s, p| s + *p) / px.len() as f32
    };
    let (known, followed) = (below(false, 128), below(true, 1024));
    assert!((known / followed - V3::ONE).map(f32::abs).max_comp() < 0.03, "{known:?} known, {followed:?} followed");
}

#[test]
fn walls_keep_light_in() {
    let gray = V3::splat(0.75);
    let items = vec![
        board(v3(-300.0, -2.0, -150.0), v3(300.0, 0.0, 150.0), gray, 1),
        board(v3(-300.0, 260.0, -150.0), v3(300.0, 262.0, 150.0), gray, 2),
        board(v3(-300.0, 0.0, -152.0), v3(300.0, 260.0, -150.0), gray, 3),
        board(v3(-302.0, 0.0, -150.0), v3(-300.0, 260.0, 150.0), gray, 4),
        board(v3(300.0, 0.0, -150.0), v3(302.0, 260.0, 150.0), gray, 5),
        board(v3(-0.5, 0.0, -150.0), v3(0.5, 260.0, 150.0), gray, 6),
    ];
    let bulb = Light::new(LightShape::Sphere { c: v3(-150.0, 190.0, 20.0), r: 4.0 }, V3::splat(1e5));
    let px = shoot(items, vec![bulb], 0.0, v3(0.0, 130.0, 620.0), v3(0.0, 130.0, 0.0), false, 32);
    // The wall itself is two pixels wide.
    let half = |columns: std::ops::Range<usize>| {
        px.iter().enumerate().filter(|(i, _)| columns.contains(&(i % SIDE))).map(|p| p.1.luma()).sum::<f32>()
    };
    let (lit, dark) = (half(0..SIDE / 2 - 2), half(SIDE / 2 + 2..SIDE));
    assert!(dark < 0.006 * lit, "{dark} of {lit} came through a wall");
}

#[test]
fn many_threads_paint_what_one_does() {
    let paint = |threads: usize| {
        par::set_threads(threads);
        let px = corner(false, 8);
        par::set_threads(0);
        px
    };
    let (one, many) = (paint(1), paint(7));
    assert!(one == many, "{} pixels differ", one.iter().zip(&many).filter(|(a, b)| a != b).count());
}

/// A wall that shows in a rough black floor is read by place, in a polished
/// one it is not: every place there would show with what it is off by.
#[test]
fn polished_things_show_no_places() {
    let known = |rough: f32| {
        let floor = polished(v3(-300.0, -10.0, -100.0), v3(300.0, 0.0, 300.0), V3::ZERO, 1.0, rough, 1);
        let wall = board(v3(-300.0, 0.0, -110.0), v3(300.0, 400.0, -100.0), V3::splat(0.8), 2);
        let scene = scene(vec![floor, wall], vec![], 1e3, v3(0.0, 50.0, 100.0), v3(0.0, 0.0, 50.0));
        // Off the floor, off the wall, and no further.
        let set = Settings { w: SIDE, h: SIDE, spp: 16, bounces: 2, ..Settings::default() };
        !Prepared::new(&scene, &mut ShotCache::default(), &set).bounced.is_empty()
    };
    assert!(known(0.8) && !known(0.2));
}
