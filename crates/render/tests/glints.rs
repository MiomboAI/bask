//! Lamps seen by way of balls, drops and rims, and the sun in what is smooth
//! but no mirror.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_field::{Graph, Input, Un, N};
use em_geo::{shapes, Mesh};
use em_render::{render, Settings, ShotCache};
use em_scene::*;
use std::sync::Arc;

/// All the light in each of `n` pictures of `shape`, 30 cm away, that nothing
/// but a lamp at `c` shines on. With `chance` paths have to find it.
fn light(shape: &Mesh, m: &Arc<Material>, c: V3, focus: f32, chance: bool, spp: u32, n: u32) -> Vec<f32> {
    let mut bulb = shapes::sphere(5.0, 48);
    bulb.transform(&Xf::translate(c));
    let scene = Scene {
        items: vec![
            item(shape.clone(), m.clone(), 1),
            Item { light: Some(0), ..item(bulb, Arc::new(Material::default()), 2) },
        ],
        lights: vec![Light::new(LightShape::Sphere { c, r: 5.0 }, V3::splat(1000.0))],
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, 0.0, 30.0), V3::ZERO, V3::Y); 2],
            focal: 400.0,
            fstop: 16.0,
            focus: [focus; 2],
            ..Camera::default()
        },
        ..Scene::default()
    };
    let caustics = if chance { 0.0 } else { 1.0 };
    let mut cache = ShotCache::default();
    let sum = |seed: u32| {
        let set = Settings { w: 16, h: 16, spp, seed, bounces: 8, exact: chance, caustics, ..Settings::default() };
        render(&scene, &mut cache, &set).beauty().iter().map(|p| p.x).sum()
    };
    (0..n).map(sum).collect()
}

/// Asking for a lamp in place of the neighbours of a path finds as much light
/// as following very many paths, and does so with a handful of them: in balls
/// that are wide in the picture, sharp and out of focus, and in wires, which
/// are as thin as a pixel and send its paths all around.
#[test]
fn lamps_in_balls_and_wires_are_as_bright_as_they_should_be() {
    let glass = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| m.interior = Some(Medium::VACUUM));
    let metal = material(&[(Slot::Rough, 0.0), (Slot::Metal, 1.0)], |_| {});
    let ball = shapes::sphere(1.0, 96);
    let wire = shapes::tube(&[(v3(-0.2, -4.0, 0.0), 0.1), (V3::ZERO, 0.1), (v3(0.2, 4.0, 0.0), 0.1)], 1.0, 48, 0.0);
    let (side, back) = (v3(-30.0, 25.0, 30.0), v3(12.0, 5.0, -40.0));
    const SEEDS: u32 = 32;
    // The sharp picture is the measure for the blurred one too: a lens spreads
    // light, but takes none away.
    let (sharp, blurred) = (29.0, 26.0);
    for (name, shape, m, c, focuses, most) in [
        ("metal", &ball, &metal, side, vec![sharp, blurred], 0.2),
        ("glass", &ball, &glass, back, vec![sharp, blurred], 0.2),
        ("metal wire", &wire, &metal, v3(-30.0, 0.0, 30.0), vec![30.0], 0.2),
        ("glass wire", &wire, &glass, v3(45.0, 0.0, -40.0), vec![30.0], 0.2),
    ] {
        let chance = light(shape, m, c, focuses[0], true, 16384, 1)[0];
        for focus in focuses {
            let asked = light(shape, m, c, focus, false, 16, SEEDS);
            let mean = asked.iter().sum::<f32>() / SEEDS as f32;
            let noise = (asked.iter().map(|a| (a / mean - 1.0).powi(2)).sum::<f32>() / SEEDS as f32).sqrt();
            println!("{name}, focus at {focus}: {mean} by asking, {chance} by chance, noise {noise}");
            assert!((mean / chance - 1.0).abs() < 0.1, "{name}, focus at {focus}: {mean} by asking, {chance} by chance");
            assert!(noise < most, "{name}, focus at {focus}: {noise}");
        }
    }
}

/// A lamp behind ripples is glints all over them. Each ripple bends sharply,
/// but only to and fro: a path that took its neighbours to part as far as that
/// bend would have them would look for lamps where none of them sees any, and
/// most of the light would be lost.
#[test]
fn ripples_glint_as_brightly_as_they_should() {
    let metal = material(&[(Slot::Rough, 0.0), (Slot::Metal, 1.0)], |_| {});
    // Eleven waves across the picture, seen from 20 degrees above.
    let (n, size, wave, slope) = (400, 8.0, 0.24, 0.05);
    let turn = std::f32::consts::TAU / wave;
    let at = |i: usize| (i as f32 / n as f32 - 0.5) * size * turn;
    let height = |x: usize, z: usize| slope / turn * (at(x).sin() + 2.0 * (0.3 * at(z)).sin());
    let rows: Vec<Vec<f32>> = (0..=n).map(|z| (0..=n).map(|x| height(x, z)).collect()).collect();
    let mut water = shapes::height_grid(size, size, n, n, &rows);
    water.transform(&Xf::rotate(V3::X, 20f32.to_radians()));
    let lamp = v3(0.0, 96.4, -114.9);
    let chance = light(&water, &metal, lamp, 30.0, true, 4096, 1)[0];
    let asked = light(&water, &metal, lamp, 30.0, false, 4, 64);
    let mean = asked.iter().sum::<f32>() / asked.len() as f32;
    println!("ripples: {mean} by asking, {chance} by chance");
    assert!((mean / chance - 1.0).abs() < 0.08, "{mean} by asking, {chance} by chance");
}

/// Pixels of a picture of a plate made of `m` that mirrors the sun, half of it
/// in the shade.
fn sunlit(m: &Arc<Material>, exact: bool, spp: u32, seed: u32) -> Vec<f32> {
    let dir = v3(0.0, 20.0, -28.0).norm();
    let mut roof = shapes::plane(20.0, 40.0);
    roof.transform(&Xf::translate(dir * 40.0 + V3::X * 10.0));
    let scene = Scene {
        items: vec![item(shapes::plane(40.0, 40.0), m.clone(), 1), item(roof, Arc::new(Material::default()), 2)],
        lights: vec![Light::new(LightShape::Sun { dir, angle: 0.005 }, V3::splat(1000.0))],
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, 20.0, 28.0), V3::ZERO, V3::Y); 2],
            focal: 150.0,
            fstop: 16.0,
            focus: [34.4; 2],
            ..Camera::default()
        },
        ..Scene::default()
    };
    let set = Settings { w: 32, h: 32, spp, seed, exact, ..Settings::default() };
    render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.x).collect()
}

/// Every sample works out how much of the sun a smooth surface sends on. That is
/// as much as paths find that come upon it, in metal, under varnish and on
/// ripples, and not where the sun does not shine. On ripples it is less a matter
/// of luck, as a sample knows how these go on around it.
#[test]
fn the_sun_in_smooth_surfaces_is_as_bright_as_it_should_be() {
    let metal = material(&[(Slot::Rough, 0.4), (Slot::Metal, 1.0)], |_| {});
    let varnish = material(&[(Slot::Rough, 0.7), (Slot::Coat, 1.0), (Slot::CoatRough, 0.3)], |_| {});
    // Waves four pixels long, as steep as those that wind makes on a lake.
    let ripples = {
        let mut g = Graph::new();
        let (x, z) = (g.input(Input::X), g.input(Input::Z));
        let wave = |g: &mut Graph, n: N, steep: f32| {
            let (turn, steep) = (g.k(std::f32::consts::TAU / 1.0), g.k(steep));
            let turned = g.mul(n, turn);
            let cos = g.un(Un::Cos, turned);
            g.mul(cos, steep)
        };
        let outs = [g.k(0.01), g.k(0.01), g.k(0.01), g.k(0.35), wave(&mut g, x, 0.15), wave(&mut g, z, 0.15)];
        let slots = vec![Slot::ColorR, Slot::ColorG, Slot::ColorB, Slot::Rough, Slot::ReliefX, Slot::ReliefZ];
        Arc::new(Material { program: g.compile(&outs), slots, ..Material::default() })
    };
    for (name, m, most) in [("metal", &metal, 1.3), ("varnish", &varnish, 1.3), ("ripples", &ripples, 0.8)] {
        let chance = sunlit(m, true, 4096, 1);
        let told: Vec<Vec<f32>> = (0..16).map(|seed| sunlit(m, false, 4, seed)).collect();
        let sum = |p: &[f32]| p.iter().sum::<f32>();
        let mean = told.iter().map(|p| sum(p)).sum::<f32>() / told.len() as f32;
        let off = |p: &[f32]| (p.iter().zip(&chance).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / p.len() as f32).sqrt() / (sum(&chance) / p.len() as f32);
        let (told, luck) = (off(&told[0]), off(&sunlit(m, true, 4, 1)));
        println!("{name}: {} of the light, a picture is off by {told}, by chance by {luck}", mean / sum(&chance));
        assert!((mean / sum(&chance) - 1.0).abs() < 0.02, "{name}: {mean} for {}", sum(&chance));
        assert!(told < luck * most, "{name}: off by {told}, by chance by {luck}");
    }
}

/// Rippling clear water (`clear = 1, rough = 0`) reflects the sun cleanly into
/// `Part::Shine` without double-counting against mirror paths.
#[test]
fn clear_ripples_glint_in_the_sun() {
    let mut g = Graph::new();
    let (x, z) = (g.input(Input::X), g.input(Input::Z));
    let wave = |g: &mut Graph, n: N, steep: f32| {
        let (turn, steep) = (g.k(std::f32::consts::TAU / 2.0), g.k(steep));
        let turned = g.mul(n, turn);
        let cos = g.un(Un::Cos, turned);
        g.mul(cos, steep)
    };
    let outs = [g.k(1.0), g.k(1.0), g.k(1.0), g.k(0.0), g.k(1.0), wave(&mut g, x, 0.12), wave(&mut g, z, 0.12)];
    let slots = vec![Slot::ColorR, Slot::ColorG, Slot::ColorB, Slot::Rough, Slot::Clear, Slot::ReliefX, Slot::ReliefZ];
    let water = Arc::new(Material { program: g.compile(&outs), slots, ior: 1.333, interior: Some(Medium::VACUUM), ..Material::default() });
    let dir = v3(0.0, 20.0, -28.0).norm();
    let scene = Scene {
        items: vec![item(shapes::plane(40.0, 40.0), water, 1)],
        env: Env::Sky(Sky { sun: dir, ..Sky::default() }),
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, 20.0, 28.0), V3::ZERO, V3::Y); 2],
            focal: 150.0,
            fstop: 16.0,
            focus: [34.4; 2],
            ..Camera::default()
        },
        ..Scene::default()
    };
    let run = |exact: bool, spp: u32, seed: u32| {
        let set = Settings { w: 32, h: 32, spp, seed, exact, caustics: if exact { 0.0 } else { 1.0 }, ..Settings::default() };
        let f = render(&scene, &mut ShotCache::default(), &set);
        let beauty: Vec<f32> = f.beauty().iter().map(|p| p.x).collect();
        let shine: f32 = f.shine.light.mean.iter().map(|p| p.x).sum();
        (beauty, shine)
    };
    let (chance, _) = run(true, 4096, 1);
    let told: Vec<(Vec<f32>, f32)> = (0..16).map(|seed| run(false, 4, seed)).collect();
    let sum = |p: &[f32]| p.iter().sum::<f32>();
    let mean = told.iter().map(|(p, _)| sum(p)).sum::<f32>() / told.len() as f32;
    let shine_mean = told.iter().map(|(_, s)| *s).sum::<f32>() / told.len() as f32;
    let off = |p: &[f32]| (p.iter().zip(&chance).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / p.len() as f32).sqrt() / (sum(&chance) / p.len() as f32);
    let (err_told, err_luck) = (off(&told[0].0), off(&run(true, 4, 1).0));
    println!("clear water: ratio={}, shine_share={}, err_told={err_told}, err_luck={err_luck}", mean / sum(&chance), shine_mean / mean);
    assert!(shine_mean > 0.1 * mean, "sun glints must land in Part::Shine: {shine_mean} of {mean}");
    assert!((mean / sum(&chance) - 1.0).abs() < 0.08, "ratio {}: {mean} vs {}", mean / sum(&chance), sum(&chance));
    assert!(err_told < err_luck * 0.6, "err_told {err_told} vs err_luck {err_luck}");
}
