//! Lamps in drops that are out of focus are shared out over their discs, and no
//! light is lost by that.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Settings, ShotCache};
use em_scene::*;

const W: usize = 96;
const H: usize = 54;

/// Drops of glass far out of focus before a dull wall, a lamp behind the wall's
/// edge, and a stick that hides some of them from a part of the lens.
fn drops() -> Scene {
    let glass = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| m.interior = Some(Medium::VACUUM));
    let dull = material(&[(Slot::ColorR, 0.3), (Slot::ColorG, 0.3), (Slot::ColorB, 0.3)], |_| {});
    let c = v3(12.0, 30.0, -60.0);
    let mut bulb = shapes::sphere(6.0, 48);
    bulb.transform(&Xf::translate(c));
    let mut items = vec![Item { light: Some(0), ..item(bulb, dull.clone(), 1) }];
    let mut wall = shapes::plane(60.0, 9.0);
    wall.transform(&(Xf::translate(v3(0.0, 0.0, -12.0)) * Xf::rotate(V3::X, 90f32.to_radians())));
    items.push(item(wall, dull.clone(), 2));
    for k in 0..12 {
        let mut ball = shapes::sphere(0.09 + 0.012 * (k % 5) as f32, 48);
        ball.transform(&Xf::translate(v3((k % 4) as f32 * 1.5 - 2.25, (k / 4) as f32 * 1.1 - 1.1, 0.0)));
        items.push(item(ball, glass.clone(), 3 + k));
    }
    let stick = shapes::tube(&[(v3(0.6, -4.0, 8.0), 0.12), (v3(0.9, 4.0, 8.0), 0.12)], 1.0, 24, 0.0);
    items.push(item(stick, dull, 40));
    Scene {
        items,
        lights: vec![Light::new(LightShape::Sphere { c, r: 6.0 }, V3::splat(4000.0))],
        env: Env::Uniform(V3::splat(0.5)),
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, 0.0, 30.0), V3::ZERO, V3::Y); 2],
            focal: 180.0,
            fstop: 4.0,
            focus: [24.0; 2],
            ..Camera::default()
        },
        ..Scene::default()
    }
}

fn picture(scene: &Scene, cache: &mut ShotCache, spp: u32, seed: u32, exact: bool) -> Vec<f32> {
    let set = Settings { w: W, h: H, spp, seed, exact, bounces: 6, ..Settings::default() };
    render(scene, cache, &set).beauty().iter().map(|p| p.luma()).collect()
}

/// Root of the mean square of the difference, as a share of the mean.
fn error(a: &[f32], b: &[f32]) -> f32 {
    let mean = b.iter().sum::<f32>() / b.len() as f32;
    (a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / b.len() as f32).sqrt() / mean
}

/// The mean of many pictures with sparks is the picture that very many paths
/// come to, and each of them has far less noise than its paths alone would.
#[test]
fn discs_are_even_and_as_bright_as_they_should_be() {
    let (scene, mut cache) = (drops(), ShotCache::default());
    const SEEDS: u32 = 16;
    let exact = picture(&scene, &mut ShotCache::exact(None), 4096, 1, true);
    // One path less than it takes for sparks to be shared.
    let plain: Vec<Vec<f32>> = (0..SEEDS).map(|s| picture(&scene, &mut cache, 15, s, false)).collect();
    let shared: Vec<Vec<f32>> = (0..SEEDS).map(|s| picture(&scene, &mut cache, 16, s, false)).collect();
    let mean = |all: &[Vec<f32>]| -> Vec<f32> { (0..W * H).map(|i| all.iter().map(|p| p[i]).sum::<f32>() / all.len() as f32).collect() };
    let sum = |p: &[f32]| p.iter().sum::<f32>();
    let noise = |all: &[Vec<f32>]| all.iter().map(|p| error(p, &mean(all))).sum::<f32>() / all.len() as f32;
    let (plain, shared) = ((sum(&mean(&plain)), noise(&plain), error(&mean(&plain), &exact)), (sum(&mean(&shared)), noise(&shared), error(&mean(&shared), &exact)));
    println!("exact {}, light, noise, error of the mean: plain {plain:?}, shared {shared:?}", sum(&exact));
    assert!((shared.0 / plain.0 - 1.0).abs() < 0.02, "{} after {}", shared.0, plain.0);
    assert!((shared.0 / sum(&exact) - 1.0).abs() < 0.08, "{} for {}", shared.0, sum(&exact));
    assert!(shared.1 < 0.2 * plain.1, "noise {} after {}", shared.1, plain.1);
    assert!(shared.2 < 0.5 * plain.2, "error {} after {}", shared.2, plain.2);
}

/// What a good part of the pupil sees is found by so many paths that they make
/// an even disc by themselves. Sharing would only spoil that.
#[test]
fn what_many_paths_find_is_left_to_them() {
    let mut scene = drops();
    scene.items.truncate(1);
    // Panes that glow far behind the plane of focus, about as wide as a point
    // there gets by the blur.
    let glow = material(&[(Slot::EmitR, 900.0), (Slot::EmitG, 900.0), (Slot::EmitB, 900.0)], |_| {});
    for x in [-4.0, 4.0] {
        let mut pane = shapes::plane(5.0, 5.0);
        pane.transform(&(Xf::translate(v3(x, 0.0, -60.0)) * Xf::rotate(V3::X, 90f32.to_radians())));
        scene.items.push(item(pane, glow.clone(), 3 + x.to_bits() as u64));
    }
    let (plain, shared) = noises(&scene);
    assert!(shared < 1.02 * plain, "{shared} after {plain}");
}

/// The same panes behind one with a smear all over it, which scatters some of
/// the light: nothing tells of it where else it would show, but it is no rarity.
#[test]
fn and_so_is_what_they_find_through_a_smear() {
    let mut scene = drops();
    scene.items.truncate(1);
    let glow = material(&[(Slot::EmitR, 900.0), (Slot::EmitG, 900.0), (Slot::EmitB, 900.0)], |_| {});
    for x in [-5.0, 5.0] {
        let mut pane = shapes::plane(6.0, 6.0);
        pane.transform(&(Xf::translate(v3(x, 0.0, -30.0)) * Xf::rotate(V3::X, 90f32.to_radians())));
        scene.items.push(item(pane, glow.clone(), 3 + x.to_bits() as u64));
    }
    let smeared = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0), (Slot::Haze, 0.6)], |m| m.thin = true);
    let mut pane = shapes::plane(40.0, 40.0);
    pane.transform(&Xf::rotate(V3::X, 90f32.to_radians()));
    scene.items.push(item(pane, smeared, 9));
    let (plain, shared) = noises(&scene);
    assert!(shared < plain, "{shared} after {plain}");
}

/// A bright distant light seen through a flat pane behind a narrow slit fails
/// `ALONE` in `sparks::share` and must stay at its pixels instead of smearing
/// via `strays` across the rest of the pane that shares a background normal.
#[test]
fn clipped_specular_spark_does_not_smear_across_facet() {
    let glass = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
        m.ior = 1.5;
        m.interior = Some(Medium::VACUUM);
    });
    let wall = material(&[(Slot::ColorR, 0.05), (Slot::ColorG, 0.05), (Slot::ColorB, 0.05)], |_| {});
    let mut pane = shapes::rounded_box(v3(40.0, 40.0, 0.5), 0.0, 1);
    pane.transform(&Xf::translate(v3(0.0, -20.0, 0.0)));
    // Two diffuse baffles leaving a narrow 0.05 cm slit on the left behind the pane,
    // so every pixel of the pane shares the same item (pane) and guide normal (+Z),
    // while far less than ALONE (2%) of the pupil sees the distant sun-like bulb.
    let mut left = shapes::plane(40.0, 40.0);
    left.transform(&(Xf::translate(v3(-22.025, 0.0, -5.0)) * Xf::rotate(V3::X, 90f32.to_radians())));
    let mut right = shapes::plane(40.0, 40.0);
    right.transform(&(Xf::translate(v3(18.025, 0.0, -5.0)) * Xf::rotate(V3::X, 90f32.to_radians())));
    let c = v3(-8.57, 0.0, -120.0);
    let mut bulb = shapes::sphere(1.0, 24);
    bulb.transform(&Xf::translate(c));
    let scene = Scene {
        items: vec![
            item(pane, glass, 1),
            item(left, wall.clone(), 2),
            item(right, wall.clone(), 3),
            Item { light: Some(0), ..item(bulb, wall, 4) },
        ],
        lights: vec![Light::new(LightShape::Sphere { c, r: 1.0 }, V3::splat(5e7))],
        env: Env::Uniform(V3::splat(0.1)),
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, 0.0, 30.0), V3::ZERO, V3::Y); 2],
            focal: 95.0,
            fstop: 2.8,
            focus: [26.0; 2],
            ..Camera::default()
        },
        ..Scene::default()
    };
    let pic = picture(&scene, &mut ShotCache::default(), 16, 1, false);
    let (mut left_max, mut right_max) = (0.0f32, 0.0f32);
    for y in 0..H {
        for x in 0..W {
            let v = pic[y * W + x];
            if x >= W * 2 / 3 {
                right_max = right_max.max(v);
            } else {
                left_max = left_max.max(v);
            }
        }
    }
    println!("clipped spark: left_max={left_max} right_max={right_max}");
    assert!(left_max > 50.0, "slit was not seen on the left: {left_max}");
    assert!(right_max < 1.0, "clipped spark smeared onto dark right side: {right_max}");
}

/// Mean noise of pictures of 15 paths, for which nothing is shared, and of 16.
fn noises(scene: &Scene) -> (f32, f32) {
    let mut cache = ShotCache::default();
    let mut noise = |spp: u32| {
        let all: Vec<Vec<f32>> = (0..12).map(|s| picture(scene, &mut cache, spp, s, false)).collect();
        let mean: Vec<f32> = (0..W * H).map(|i| all.iter().map(|p| p[i]).sum::<f32>() / all.len() as f32).collect();
        all.iter().map(|p| error(p, &mean)).sum::<f32>() / all.len() as f32
    };
    let (plain, shared) = (noise(15), noise(16));
    println!("noise {plain} without, {shared} with sharing");
    (plain, shared)
}
