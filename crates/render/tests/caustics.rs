//! Light followed from the lamp agrees with light found from the camera.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_field::{Graph, Input, Pattern, Tex, Un};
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
    // Effective indices of water for the three picture channels across the
    // visible spectrum (red ~615 nm, green ~540 nm, blue ~472 nm).
    let [red, _, blue] = [1.3324f32, 1.3348, 1.3378].map(aside);
    for (name, got, want) in [("light", edge(slope, 0.0), red - blue), ("view", edge(0.0, slope), (red - blue) * slope.cos())] {
        let apart = (got[2] - got[0]).abs();
        assert!((apart / want - 1.0).abs() < 0.12, "{name} at a slant: {apart} cm between blue and red instead of {want}: {got:?}");
        assert!((got[1] - got[0]).abs() < 0.55 * apart && (got[1] - got[2]).abs() < apart, "{got:?}");
    }
}

/// Clear water whose bump relief widens roughness at a diffuse bounce's large
/// footprint must not double-count lights that caustics already own.
#[test]
fn bumped_water_does_not_double_count_caustics() {
    let water = {
        let mut g = Graph::new();
        let (x, z, zero) = (g.input(Input::X), g.input(Input::Z), g.k(0.0));
        let (sx, sz) = (g.k(0.15), g.k(0.15));
        let (px, pz) = (g.mul(x, sx), g.mul(z, sz));
        let w = g.tex(Tex::Layers { pattern: Pattern::Waves, octaves: 1, gain: 128 }, [px, zero, pz]);
        let h = g.out(w, 0);
        let amp = g.k(0.15);
        let h = g.mul(h, amp);
        let (rx, ry, rz) = (g.deriv(h, 0), g.deriv(h, 1), g.deriv(h, 2));
        let lost = g.lost_slope(h);
        let root = g.un(Un::Sqrt, lost);
        let rough = g.un(Un::Sqrt, root);
        let outs = [g.k(1.0), g.k(1.0), g.k(1.0), rough, g.k(1.0), rx, ry, rz];
        let slots = vec![Slot::ColorR, Slot::ColorG, Slot::ColorB, Slot::Rough, Slot::Clear, Slot::ReliefX, Slot::ReliefY, Slot::ReliefZ];
        Arc::new(Material { program: g.compile(&outs), slots, ior: 1.333, interior: Some(Medium::VACUUM), ..Material::default() })
    };
    let floor = material(&[(Slot::Spec, 0.0), (Slot::ColorR, 0.5), (Slot::ColorG, 0.5), (Slot::ColorB, 0.5)], |_| {});
    let lamp = v3(20.0, 60.0, 10.0);
    let scene = Scene {
        items: vec![
            item(at(shapes::plane(200.0, 200.0), v3(0.0, -30.0, 0.0)), floor, 1),
            item(shapes::plane(200.0, 200.0), water, 2),
            Item { light: Some(0), ..item(at(shapes::sphere(8.0, 48), lamp), Arc::new(Material::default()), 3) },
        ],
        lights: vec![Light::new(LightShape::Sphere { c: lamp, r: 8.0 }, V3::splat(2e3))],
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, 60.0, 40.0), v3(0.0, -10.0, 0.0), V3::Y); 2],
            focal: 50.0,
            fstop: 16.0,
            focus: [70.0; 2],
            ..Camera::default()
        },
        ..Scene::default()
    };
    let run = |caustics: f32, spp: u32| {
        let set = Settings { w: 48, h: 48, spp, bounces: 6, caustics, exact: caustics == 0.0, ..Settings::default() };
        render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.x).sum::<f32>() / (48.0 * 48.0)
    };
    let (beams, chance) = (run(1.0, 8), run(0.0, 512));
    println!("bumped water: {beams} by beams, {chance} by chance, ratio {}", beams / chance);
    assert!((beams / chance - 1.0).abs() < 0.05, "{beams} by beams, {chance} by chance");
}

/// On an even floor under moving sunlit water, no patch wider than the waves
/// can make dark may lose its sunlight — whether the camera is 20, 60 or
/// 260 cm above the surface across a 5 s shot.
#[test]
fn moving_water_leaves_no_dark_patch_at_any_camera_height() {
    let floor = material(&[(Slot::Spec, 0.0), (Slot::ColorR, 0.6), (Slot::ColorG, 0.8), (Slot::ColorB, 0.86)], |_| {});
    let water = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
        m.ior = 1.333;
        m.interior = Some(Medium { absorb: v3(0.0045, 0.001, 0.0002), ..Medium::VACUUM });
    });
    let mut bottom = shapes::plane(1360.0, 1010.0);
    bottom.transform(&Xf::translate(v3(0.0, -150.0, 0.0)));
    let sun_dir = v3(-35.0f32.to_radians().cos(), 35.0f32.to_radians().sin(), 0.0);
    let sun = Light::new(LightShape::Sun { dir: sun_dir, angle: 0.005 }, V3::splat(2e5));
    let (w, h) = (96usize, 54usize);
    let set = Settings { w, h, spp: 4, ..Settings::default() };

    // First verify even illumination under flat water at low camera height (20 cm),
    // where Snell refraction puts floor hits far outside the unrefracted frustum.
    let flat_cam = Camera {
        xf: [Xf::look_at(v3(30.0, 20.0, -80.0), v3(0.0, -20.0, -180.0), V3::Y); 2],
        focal: 45.0,
        fstop: 8.0,
        focus: [120.0; 2],
        ..Camera::default()
    };
    let flat = Scene {
        items: vec![item(bottom.clone(), floor.clone(), 1), item(shapes::plane(1300.0, 950.0), water.clone(), 2)],
        lights: vec![sun.clone()],
        camera: flat_cam,
        ..Scene::default()
    };
    let px = render(&flat, &mut ShotCache::default(), &set).beauty();
    let mean = px.iter().map(|c| c.luma()).sum::<f32>() / px.len() as f32;
    assert!(mean > 0.2, "flat floor received almost no sunlight: mean={mean}");
    for by in 0..h / 9 {
        for bx in 0..w / 12 {
            let mut sum = 0.0;
            for dy in 0..9 {
                for dx in 0..12 {
                    sum += px[(by * 9 + dy) * w + (bx * 12 + dx)].luma();
                }
            }
            let block = sum / 108.0;
            assert!(block > mean * 0.45, "flat water 20 cm block ({bx},{by}) dark: {block:.3} vs mean {mean:.3}");
        }
    }

    // Now test moving waves over 5 s at 20, 60 and 260 cm camera heights.
    let (nx, nz, pw, pd) = (48usize, 36usize, 1300.0f32, 950.0f32);
    let heights = [
        (20.0f32, v3(30.0, 20.0, -80.0), v3(0.0, -20.0, -180.0)),
        (60.0, v3(50.0, 60.0, 0.0), v3(0.0, -20.0, -150.0)),
        (260.0, v3(120.0, 260.0, 300.0), v3(0.0, -20.0, -150.0)),
    ];
    for step in 0..=5 {
        let t = step as f32;
        let grid: Vec<Vec<f32>> = (0..=nz)
            .map(|j| {
                let z = (j as f32 / nz as f32 - 0.5) * pd;
                (0..=nx)
                    .map(|i| {
                        let x = (i as f32 / nx as f32 - 0.5) * pw;
                        2.0 * (x * 0.045 + z * 0.015 + t * 2.2).sin()
                            + 1.3 * (x * 0.032 - z * 0.048 - t * 3.1).cos()
                    })
                    .collect()
            })
            .collect();
        let surface = shapes::height_grid(pw, pd, nx, nz, &grid);
        for &(cm, eye, at) in &heights {
            let dist = (at - eye).len();
            let camera = Camera {
                xf: [Xf::look_at(eye, at, V3::Y); 2],
                focal: 45.0,
                fstop: 8.0,
                focus: [dist; 2],
                ..Camera::default()
            };
            let scene = Scene {
                items: vec![item(bottom.clone(), floor.clone(), 1), item(surface.clone(), water.clone(), 2)],
                lights: vec![sun.clone()],
                camera,
                ..Scene::default()
            };
            let px = render(&scene, &mut ShotCache::default(), &set).beauty();
            let mean = px.iter().map(|c| c.luma()).sum::<f32>() / px.len() as f32;
            assert!(mean > 0.2, "height {cm} cm t={t}s received almost no sunlight: mean={mean}");
            // 16x18 pixel patches span more than a wave period on the floor.
            for by in 0..h / 18 {
                for bx in 0..w / 16 {
                    let mut sum = 0.0;
                    for dy in 0..18 {
                        for dx in 0..16 {
                            sum += px[(by * 18 + dy) * w + (bx * 16 + dx)].luma();
                        }
                    }
                    let block = sum / (16.0 * 18.0);
                    assert!(
                        block > mean * 0.22,
                        "height {cm} cm t={t}s patch ({bx},{by}) lost sunlight: {block:.3} vs mean {mean:.3}"
                    );
                }
            }
        }
    }
}
