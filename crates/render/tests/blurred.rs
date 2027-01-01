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

/// Out-of-focus and bounced lighting caches under tinted water must keep the
/// water medium for absorption and Fresnel crossings, matching exact tracing
/// in every channel.
#[test]
fn blurred_and_bounced_keep_medium_under_water() {
    let floor = material(&[(Slot::ColorR, 0.8), (Slot::ColorG, 0.8), (Slot::ColorB, 0.8), (Slot::Spec, 0.0)], |_| {});
    let water = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
        m.ior = 1.333;
        m.interior = Some(Medium { absorb: v3(0.03, 0.008, 0.002), ..Medium::VACUUM });
    });
    let mut bottom = shapes::plane(400.0, 400.0);
    bottom.transform(&Xf::translate(v3(0.0, -80.0, 0.0)));
    let surface = shapes::plane(400.0, 400.0);
    let camera = Camera {
        xf: [Xf::look_at(v3(0.0, 140.0, 60.0), v3(0.0, -20.0, 0.0), V3::Y); 2],
        focal: 85.0,
        fstop: 1.4,
        focus: [60.0; 2],
        ..Camera::default()
    };
    let scene = Scene {
        items: vec![item(bottom, floor, 1), item(surface, water, 2)],
        env: Env::Uniform(V3::splat(300.0)),
        camera,
        ..Scene::default()
    };
    let mean = |exact: bool, spp: u32| {
        let set = Settings { w: 64, h: 64, spp, exact, ..Settings::default() };
        let px = render(&scene, &mut ShotCache::default(), &set).beauty();
        px.iter().fold(V3::ZERO, |s, &c| s + c) / px.len() as f32
    };
    let (truth, cached) = (mean(true, 256), mean(false, 16));
    for c in 0..3 {
        let ratio = cached[c] / truth[c];
        assert!((ratio - 1.0).abs() < 0.05, "channel {c}: cached={cached:?} truth={truth:?} ratio={ratio}");
    }
}

/// A sharp pool floor seen through a wavy water mesh whose crests focus rays
/// onto the floor must stay smooth and conserve light, with no per-triangle
/// patches jumping above the surrounding dark cells.
#[test]
fn wavy_water_has_no_triangle_patches_in_dark_cells() {
    let floor = material(&[(Slot::ColorR, 0.6), (Slot::ColorG, 0.8), (Slot::ColorB, 0.86), (Slot::Rough, 0.45)], |_| {});
    let water = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
        m.ior = 1.333;
        m.interior = Some(Medium { absorb: v3(0.0045, 0.001, 0.0002), ..Medium::VACUUM });
    });
    let (nx, nz, w, d) = (60usize, 60usize, 180.0f32, 180.0f32);
    let h: Vec<Vec<f32>> = (0..=nz)
        .map(|j| {
            let z = (j as f32 / nz as f32 - 0.5) * d;
            (0..=nx)
                .map(|i| {
                    let x = (i as f32 / nx as f32 - 0.5) * w;
                    // Smooth wave crests with R ~ 25 cm that focus lens rays onto the floor.
                    1.6 * (x * 0.14).cos() * (z * 0.14).cos() + 0.5 * ((x + z) * 0.11).sin()
                })
                .collect()
        })
        .collect();
    let mut bottom = shapes::plane(400.0, 400.0);
    bottom.transform(&Xf::translate(v3(0.0, -100.0, 0.0)));
    let surface = shapes::height_grid(w, d, nx, nz, &h);
    let sun = Light::new(LightShape::Sun { dir: v3(-0.7, 0.65, 0.3).norm(), angle: 0.005 }, V3::splat(2e5));
    let camera = Camera {
        xf: [Xf::look_at(v3(20.0, 140.0, 90.0), v3(0.0, -30.0, -20.0), V3::Y); 2],
        focal: 50.0,
        fstop: 8.0,
        focus: [220.0; 2],
        ..Camera::default()
    };
    let scene = Scene {
        items: vec![item(bottom, floor, 1), item(surface, water, 2)],
        lights: vec![sun],
        env: Env::Uniform(V3::splat(150.0)),
        camera,
        ..Scene::default()
    };
    let run = |exact: bool, spp: u32| {
        let set = Settings { w: 96, h: 96, spp, exact, ..Settings::default() };
        render(&scene, &mut ShotCache::default(), &set).beauty()
    };
    let (truth, got) = (run(true, 128), run(false, 16));
    let sum = |px: &[V3]| px.iter().map(|c| c.luma()).sum::<f32>();
    let ratio = sum(&got) / sum(&truth);
    assert!((ratio - 1.0).abs() < 0.05, "total light changed: ratio={ratio}");
    // Every 8x8 block in dark cells (below median luma) must stay close to truth.
    let mut lumas: Vec<f32> = truth.iter().map(|c| c.luma()).collect();
    lumas.sort_by(|a, b| a.total_cmp(b));
    let dark = lumas[lumas.len() / 3];
    for by in 0..12 {
        for bx in 0..12 {
            let (mut gt, mut tr) = (V3::ZERO, V3::ZERO);
            for dy in 0..8 {
                for dx in 0..8 {
                    let i = (by * 8 + dy) * 96 + (bx * 8 + dx);
                    gt += got[i];
                    tr += truth[i];
                }
            }
            if tr.luma() / 64.0 < dark {
                for c in 0..3 {
                    let err = (gt[c] / tr[c] - 1.0).abs();
                    assert!(err < 0.08, "dark block ({bx},{by}) ch {c}: got={gt:?} truth={tr:?} err={err}");
                }
            }
        }
    }
}

/// A lit floor seen through a curved glass ball (air -> glass -> air -> floor)
/// must stay smooth in the dark cells and conserve total light.
#[test]
fn curved_glass_keeps_dark_cells_smooth_and_conserves_light() {
    let floor = material(&[(Slot::ColorR, 0.7), (Slot::ColorG, 0.7), (Slot::ColorB, 0.7), (Slot::Rough, 0.5)], |_| {});
    let glass = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
        m.ior = 1.5;
        m.interior = Some(Medium { absorb: v3(0.04, 0.015, 0.005), ..Medium::VACUUM });
    });
    let mut bottom = shapes::plane(200.0, 200.0);
    bottom.transform(&Xf::translate(v3(0.0, -25.0, 0.0)));
    let mut ball = shapes::sphere(14.0, 48);
    ball.transform(&Xf::translate(v3(0.0, -8.0, 0.0)));
    let sun = Light::new(LightShape::Sun { dir: v3(-0.4, 0.85, 0.3).norm(), angle: 0.005 }, V3::splat(2e5));
    let camera = Camera {
        xf: [Xf::look_at(v3(0.0, 35.0, 28.0), v3(0.0, -10.0, 0.0), V3::Y); 2],
        focal: 50.0,
        fstop: 8.0,
        focus: [46.0; 2],
        ..Camera::default()
    };
    let scene = Scene {
        items: vec![item(bottom, floor, 1), item(ball, glass, 2)],
        lights: vec![sun],
        env: Env::Uniform(V3::splat(150.0)),
        camera,
        ..Scene::default()
    };
    let run = |exact: bool, spp: u32| {
        let set = Settings { w: 96, h: 96, spp, exact, ..Settings::default() };
        render(&scene, &mut ShotCache::default(), &set).beauty()
    };
    let (truth, got) = (run(true, 128), run(false, 16));
    let sum = |px: &[V3]| px.iter().map(|c| c.luma()).sum::<f32>();
    let ratio = sum(&got) / sum(&truth);
    assert!((ratio - 1.0).abs() < 0.05, "glass total light changed: ratio={ratio}");
    let mut lumas: Vec<f32> = truth.iter().map(|c| c.luma()).collect();
    lumas.sort_by(|a, b| a.total_cmp(b));
    let dark = lumas[lumas.len() / 3];
    for by in 0..12 {
        for bx in 0..12 {
            let (mut gt, mut tr) = (V3::ZERO, V3::ZERO);
            for dy in 0..8 {
                for dx in 0..8 {
                    let i = (by * 8 + dy) * 96 + (bx * 8 + dx);
                    gt += got[i];
                    tr += truth[i];
                }
            }
            if tr.luma() / 64.0 < dark {
                for c in 0..3 {
                    let err = (gt[c] / tr[c] - 1.0).abs();
                    assert!(err < 0.08, "glass dark block ({bx},{by}) ch {c}: got={gt:?} truth={tr:?} err={err}");
                }
            }
        }
    }
}

/// Across 200 distinct moments of a moving wavy pool, dark cells between the
/// caustic lines must stay smooth with no straight mesh-edge jumps in luma or
/// colour ratio.
#[test]
fn wavy_water_has_no_straight_edges_over_200_moments() {
    let floor = material(&[(Slot::ColorR, 0.6), (Slot::ColorG, 0.8), (Slot::ColorB, 0.86), (Slot::Rough, 0.45)], |_| {});
    let water = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
        m.ior = 1.333;
        m.interior = Some(Medium { absorb: v3(0.0045, 0.001, 0.0002), ..Medium::VACUUM });
    });
    let mut bottom = shapes::plane(600.0, 600.0);
    bottom.transform(&Xf::translate(v3(0.0, -100.0, 0.0)));
    let sun = Light::new(LightShape::Sun { dir: v3(-0.7, 0.65, 0.3).norm(), angle: 0.005 }, V3::splat(2e5));
    let camera = Camera {
        xf: [Xf::look_at(v3(20.0, 140.0, 90.0), v3(0.0, -30.0, -20.0), V3::Y); 2],
        focal: 50.0,
        fstop: 8.0,
        focus: [220.0; 2],
        ..Camera::default()
    };
    let (nx, nz, w, d) = (36usize, 36usize, 420.0f32, 420.0f32);
    let side = 24usize;
    let set = Settings { w: side, h: side, spp: 16, ..Settings::default() };
    for m in 0..200 {
        let t = m as f32 * 0.02;
        let h: Vec<Vec<f32>> = (0..=nz)
            .map(|j| {
                let z = (j as f32 / nz as f32 - 0.5) * d;
                (0..=nx)
                    .map(|i| {
                        let x = (i as f32 / nx as f32 - 0.5) * w;
                        1.6 * (x * 0.14 + t * 2.7).cos() * (z * 0.14 - t * 1.9).cos()
                            + 0.5 * ((x + z) * 0.11 + t * 3.1).sin()
                    })
                    .collect()
            })
            .collect();
        let surface = shapes::height_grid(w, d, nx, nz, &h);
        let scene = Scene {
            items: vec![item(bottom.clone(), floor.clone(), 1), item(surface, water.clone(), 2)],
            lights: vec![sun.clone()],
            env: Env::Uniform(V3::splat(150.0)),
            camera: camera.clone(),
            ..Scene::default()
        };
        let px = render(&scene, &mut ShotCache::default(), &set).beauty();
        let mut lumas: Vec<f32> = px.iter().map(|c| c.luma()).collect();
        lumas.sort_by(|a, b| a.total_cmp(b));
        let dark = lumas[lumas.len() / 3];
        let interior_dark = |x: usize, y: usize| {
            (y - 1..=y + 1).all(|yy| (x - 1..=x + 1).all(|xx| px[yy * side + xx].luma() < dark))
        };
        let rb = |c: V3| c.x / c.z.max(1e-6);
        for y in 1..side - 1 {
            for x in 1..side - 1 {
                if !interior_dark(x, y) {
                    continue;
                }
                let here = px[y * side + x];
                for (dx, dy) in [(1isize, 0isize), (0, 1), (1, 1), (1, -1)] {
                    let (nxp, nyp) = ((x as isize + dx) as usize, (y as isize + dy) as usize);
                    if nxp == 0 || nxp + 1 == side || nyp == 0 || nyp + 1 == side || !interior_dark(nxp, nyp) {
                        continue;
                    }
                    let there = px[nyp * side + nxp];
                    let step = (rb(here) - rb(there)).abs();
                    let luma_jump = (here.luma() - there.luma()).abs() / here.luma().min(there.luma()).max(1e-6);
                    assert!(
                        step < 0.08 && luma_jump < 0.25,
                        "moment {m} dark edge ({x},{y})->({nxp},{nyp}): rb_step={step:.4} luma_jump={luma_jump:.3} ({here:?} vs {there:?})"
                    );
                }
            }
        }
    }
}

/// Small curved beads (such as dew drops on grass blades) in front of an
/// out-of-focus background must keep using `Blurred` so the bokeh stays smooth
/// rather than breaking into fine speckles.
#[test]
fn small_curved_beads_in_out_of_focus_scene_keep_blur_store() {
    let water = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
        m.ior = 1.333;
        m.interior = Some(Medium::VACUUM);
    });
    // Out-of-focus coloured blocks and wall (as in `shelf`) seen behind a
    // screen of small curved water beads. Using f/1.4 at 96 px matches the
    // 15-30 px blur disc of f/5.6 at 960 px.
    let mut items = vec![
        block(v3(0.0, -30.0, -320.0), v3(600.0, 10.0, 220.0), v3(0.35, 0.45, 0.20), 0.5, 1),
        block(v3(0.0, -40.0, -400.0), v3(600.0, 320.0, 10.0), v3(0.45, 0.55, 0.30), 0.6, 2),
    ];
    let colors = [v3(0.7, 0.15, 0.1), v3(0.15, 0.45, 0.15), v3(0.15, 0.25, 0.6), v3(0.8, 0.7, 0.2)];
    for k in 0..8 {
        items.push(block(v3(k as f32 * 14.0 - 50.0, -20.0, -340.0), v3(9.0, 90.0, 20.0), colors[k % 4], 0.5, 10 + k as u64));
    }
    // Dense grid of small out-of-focus water beads spanning the whole view
    // (at z = -55, 110 cm from an 85 mm lens, the view is ~46 cm wide) so most
    // rays refract through curved meshes before hitting the out-of-focus wall.
    let mut id = 100u64;
    for iy in 0..16 {
        for ix in 0..16 {
            let mut bead = shapes::sphere(1.3, 12);
            bead.transform(&Xf::translate(v3(-22.5 + ix as f32 * 3.0, -0.5 + iy as f32 * 3.0, -55.0)));
            items.push(item(bead, water.clone(), id));
            id += 1;
        }
    }
    let bulb = Light::new(LightShape::Sphere { c: v3(70.0, 45.0, -330.0), r: 8.0 }, V3::splat(6e4));
    let camera = Camera {
        xf: [Xf::look_at(v3(0.0, 22.0, 55.0), v3(0.0, 22.0, -340.0), V3::Y); 2],
        focal: 85.0,
        fstop: 1.4,
        focus: [50.0; 2],
        ..Camera::default()
    };
    let scene = Scene { items, lights: vec![bulb], env: Env::Uniform(V3::splat(200.0)), camera, ..Scene::default() };
    let run = |exact: bool, spp: u32| {
        let set = Settings { w: SIDE, h: SIDE, spp, exact, ..Settings::default() };
        render(&scene, &mut ShotCache::default(), &set).beauty()
    };
    let truth = run(true, 256);
    let cached = run(false, 8);
    let uncached = run(true, 8);
    let off = differ(&cached, &truth, 16);
    assert!(off < 0.06, "out-of-focus backdrop behind beads off by {off}");
    let median_diff = |px: &[V3]| -> f32 {
        let mut sum = 0.0f32;
        let mut n = 0usize;
        for y in 1..SIDE - 1 {
            for x in 1..SIDE - 1 {
                let mut nbrs = [0.0f32; 9];
                let mut k = 0;
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        nbrs[k] = px[(y as isize + dy) as usize * SIDE + (x as isize + dx) as usize].luma();
                        k += 1;
                    }
                }
                nbrs.sort_by(|a, b| a.total_cmp(b));
                sum += (px[y * SIDE + x].luma() - nbrs[4]).abs();
                n += 1;
            }
        }
        sum / n as f32
    };
    let (speckle_cached, speckle_uncached) = (median_diff(&cached), median_diff(&uncached));
    assert!(
        speckle_cached < speckle_uncached * 0.65,
        "blur store lost behind curved beads: cached={speckle_cached:.4} uncached={speckle_uncached:.4}"
    );
}
