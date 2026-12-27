//! Light followed from the lamp agrees with light found from the camera.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::{shapes, Mesh};
use em_render::{render, Settings, ShotCache};
use em_scene::*;
use std::array::from_fn;
use std::sync::Arc;

const SIDE: usize = 96;
const BLOCK: usize = 16;

/// Brightness of `items` in blocks of a picture taken from `eye` cm above the
/// middle, or below it.
fn blocks(mut items: Vec<Item>, (light, body): (&LightShape, &Mesh), eye: f32, caustics: f32, spp: u32) -> Vec<f32> {
    items.push(Item { light: Some(0), ..item(body.clone(), Arc::new(Material::default()), 3) });
    let scene = Scene {
        items,
        lights: vec![Light::new(light.clone(), V3::splat(1000.0))],
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, eye, 0.0), V3::ZERO, V3::Z); 2],
            fstop: 64.0,
            focus: [30.0; 2],
            ..Camera::default()
        },
        ..Scene::default()
    };
    let set = Settings { w: SIDE, h: SIDE, spp, bounces: 8, caustics, exact: caustics == 0.0, ..Settings::default() };
    let px = render(&scene, &mut ShotCache::default(), &set).beauty();
    let n = SIDE / BLOCK;
    let mut out = vec![0.0; n * n];
    for (i, p) in px.iter().enumerate() {
        out[i / SIDE / BLOCK * n + i % SIDE / BLOCK] += p.x / (BLOCK * BLOCK) as f32;
    }
    out
}

fn at(mut m: Mesh, p: V3) -> Mesh {
    m.transform(&Xf::translate(p));
    m
}

fn sum(v: &[f32]) -> f32 {
    v.iter().sum()
}

fn clear() -> Arc<Material> {
    material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
        m.interior = Some(Medium { absorb: V3::splat(0.05), ..Medium::VACUUM });
    })
}

fn slab() -> Mesh {
    at(shapes::rounded_box(v3(9.0, 2.0, 7.0), 0.3, 4), v3(0.0, 2.0, 0.0))
}

fn assert_alike(name: &str, beams: &[f32], chance: &[f32]) {
    let bright = chance.iter().cloned().fold(0.0, f32::max);
    for (i, (b, c)) in beams.iter().zip(chance).enumerate() {
        assert!((b - c).abs() < 0.05 * bright, "{name}, block {i}: {b} by beams, {c} by chance");
    }
}

/// The camera looks at the underside of a thin floor on which the light
/// falls, so nothing is in its way.
#[test]
fn beams_agree_with_chance() {
    let ball = at(shapes::sphere(3.0, 96), v3(0.0, 4.0, 0.0));
    let (high, side) = (v3(3.0, 22.0, 2.0), v3(-4.0, 24.0, 0.0));
    let bulb = (&LightShape::Sphere { c: high, r: 4.0 }, &at(shapes::sphere(4.0, 64), high));
    let panel = LightShape::Rect { c: side, u: v3(5.0, 0.0, 0.0), v: v3(0.0, 0.0, 5.0) };
    let panel = (&panel, &at(shapes::plane(10.0, 10.0), side));
    let black = material(&[(Slot::Spec, 0.0), (Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0)], |_| {});
    let paper = material(&[(Slot::Spec, 0.0), (Slot::Through, 1.0)], |_| {});
    for (name, shape, light) in [("ball", &ball, bulb), ("slab", &slab(), panel)] {
        let floor = |m: &Arc<Material>, caustics: f32, spp: u32| {
            let items = vec![item(shapes::plane(60.0, 60.0), paper.clone(), 1), item(shape.clone(), m.clone(), 2)];
            blocks(items, light, -30.0, caustics, spp)
        };
        let (beams, chance) = (floor(&clear(), 1.0, 4), floor(&clear(), 0.0, 600));
        let past = sum(&floor(&black, 0.0, 32));
        let (sent, found) = (sum(&beams) - past, sum(&chance) - past);
        assert!((sent / found - 1.0).abs() < 0.04, "{name} passes on {sent} by beams, {found} by chance");
        assert_alike(name, &beams, &chance);
    }
}

/// Seen from above through the surface that the light came in by, a floor
/// under water is as bright by beams as by chance.
#[test]
fn a_floor_under_water_is_as_bright_as_it_should_be() {
    let c = v3(14.0, 22.0, 2.0);
    let bulb = (&LightShape::Sphere { c, r: 4.0 }, &at(shapes::sphere(4.0, 64), c));
    let floor = |caustics: f32, spp: u32| {
        // The slab reaches from 2 to 4 cm.
        let ground = at(shapes::plane(60.0, 60.0), v3(0.0, 2.5, 0.0));
        let items = vec![item(ground, material(&[(Slot::Spec, 0.0)], |_| {}), 1), item(slab(), clear(), 2)];
        blocks(items, bulb, 30.0, caustics, spp)
    };
    let (beams, chance) = (floor(1.0, 16), floor(0.0, 600));
    let (by_beams, by_chance) = (sum(&beams), sum(&chance));
    assert!((by_beams / by_chance - 1.0).abs() < 0.03, "{by_beams} by beams, {by_chance} by chance");
    assert_alike("water", &beams, &chance);
}

/// Water bends blue light more than red. So the edge of a shadow on the floor
/// of a pool has colours, both where the light came in at a slant and where it
/// is looked at from the side: as far apart as Snell's law has them.
#[test]
fn colours_part_under_water() {
    const DEEP: f32 = 20.0;
    const ACROSS: f32 = 3.0;
    let (slope, n) = (1.05f32, 1.333);
    // How far to the side a ray has gone when it meets the floor, for light
    // for which water has the index `n`.
    let aside = |n: f32| DEEP * (slope.sin() / n).asin().tan();
    let way = |angle: f32, side: f32| v3(side * angle.sin(), angle.cos(), 0.0);
    // Where the edge is across the picture, by channel, in cm.
    let edge = |sun: f32, eye: f32| -> [f32; 3] {
        let floor = material(&[(Slot::Spec, 0.0), (Slot::ColorR, 0.2), (Slot::ColorG, 0.2), (Slot::ColorB, 0.2)], |_| {});
        let black = material(&[(Slot::Spec, 0.0), (Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0)], |_| {});
        let water = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
            (m.ior, m.interior) = (n, Some(Medium::VACUUM));
        });
        let items = vec![
            item(at(shapes::plane(90.0, 60.0), v3(0.0, -DEEP, 0.0)), floor, 1),
            item(at(shapes::rounded_box(v3(100.0, DEEP + 1.0, 60.0), 0.01, 1), v3(0.0, -DEEP - 1.0, 0.0)), water, 2),
            item(at(shapes::plane(90.0, 90.0), v3(45.0, 0.01, 0.0)), black, 3),
        ];
        // From where both the light and the view go straight down, or meet the
        // water at a slant.
        let on = v3(-if sun > 0.0 { aside(n) } else { 0.0 } - if eye > 0.0 { aside(n) } else { 0.0 }, 0.0, 0.0);
        let far = 2000.0;
        let scene = Scene {
            items,
            lights: vec![Light::new(LightShape::Sun { dir: way(sun, 1.0), angle: 0.002 }, V3::splat(1e6))],
            camera: Camera {
                xf: [Xf::look_at(on + way(eye, -1.0) * far, on, V3::Z); 2],
                focal: 36.0 * far / ACROSS,
                fstop: 1e6,
                focus: [far; 2],
                ..Camera::default()
            },
            ..Scene::default()
        };
        let set = Settings { w: SIDE, h: SIDE / 4, spp: 16, bounces: 8, ..Settings::default() };
        let px = render(&scene, &mut ShotCache::default(), &set).beauty();
        from_fn(|c| {
            let level: Vec<f32> = (0..SIDE).map(|x| px.iter().skip(x).step_by(SIDE).map(|p| p.to_array()[c]).sum()).collect();
            let half = level.iter().fold(0.0f32, |a, b| a.max(*b)) * 0.5;
            let x = (1..SIDE).find(|&x| (level[x] < half) != (level[x - 1] < half)).expect("an edge");
            (x as f32 - (level[x] - half) / (level[x] - level[x - 1])) * (ACROSS / SIDE as f32)
        })
    };
    // Indices of water for the light of the three channels.
    let [red, _, blue] = [1.3316f32, 1.3344, 1.3400].map(aside);
    for (name, got, want) in [("light", edge(slope, 0.0), red - blue), ("view", edge(0.0, slope), (red - blue) * slope.cos())] {
        let apart = (got[2] - got[0]).abs();
        assert!((apart / want - 1.0).abs() < 0.12, "{name} at a slant: {apart} cm between blue and red instead of {want}: {got:?}");
        assert!((got[1] - got[0]).abs() < 0.45 * apart && (got[1] - got[2]).abs() < apart, "{got:?}");
    }
}
