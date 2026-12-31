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

/// Sunlit, partially shaded mist with droplets and wisps: with 1,024 paths and
/// two independent seeds, the fast air integrator (`Shafts` and `Airlight`)
/// keeps the same expected light as exact tracing.
#[test]
fn expected_sunlit_haze_matches_exact_at_1024_paths() {
    let bark = material(&[(Slot::Spec, 0.0), (Slot::ColorR, 0.12), (Slot::ColorG, 0.10), (Slot::ColorB, 0.08)], |_| {});
    let mut items = Vec::new();
    let mut id = 1u64;
    // Matte ground plus three vertical pillars and a partial canopy slab casting shafts.
    let mut ground = shapes::plane(2e4, 2e4);
    ground.transform(&Xf::translate(v3(0.0, 0.0, -2000.0)));
    items.push(item(ground, bark.clone(), id));
    id += 1;
    for &(x, z, w, h) in &[(-140.0, -650.0, 55.0, 600.0), (90.0, -900.0, 70.0, 650.0), (-20.0, -1400.0, 90.0, 700.0)] {
        let mut trunk = shapes::rounded_box(v3(w, h, w), 0.0, 0);
        trunk.transform(&Xf::translate(v3(x, 0.0, z)));
        items.push(item(trunk, bark.clone(), id));
        id += 1;
    }
    let mut canopy = shapes::rounded_box(v3(420.0, 20.0, 500.0), 0.0, 0);
    canopy.transform(&Xf::translate(v3(-160.0, 380.0, -800.0)));
    items.push(item(canopy, bark, id));
    let sun = v3(0.15, 0.42, -0.895).norm();
    let sky = Sky {
        sun,
        moon: false,
        haze: 1.5,
        overcast: 0.0,
        cumulus: 0.0,
        broken: 0.0,
        torn: 0.0,
        cirrus: 0.0,
        ground: V3::splat(0.15),
        drift: V3::ZERO,
    };
    let scene = Scene {
        items,
        env: Env::Sky(sky),
        haze: Some(Haze {
            scatter: V3::splat(7e-4),
            absorb: V3::ZERO,
            g: 0.65,
            round: 0.35,
            through: 0.35,
            base: 0.0,
            half_height: 800.0,
            wisps: 0.3,
            drift: V3::ZERO,
        }),
        camera: Camera {
            xf: [Xf::look_at(v3(0.0, 140.0, 200.0), v3(0.0, 150.0, -900.0), V3::Y); 2],
            fstop: 64.0,
            focus: [1e3; 2],
            ..Camera::default()
        },
        ..Scene::default()
    };
    let mean_light = |exact: bool, seed: u32| -> [f32; 4] {
        let set = Settings { w: 16, h: 16, spp: 1024, bounces: 3, exact, seed, ..Settings::default() };
        let frame = render(&scene, &mut ShotCache::default(), &set);
        let beauty = frame.beauty();
        let mut quads = [0.0f32; 4];
        for (i, c) in beauty.iter().enumerate() {
            let q = (i / 16 / 8) * 2 + (i % 16 / 8);
            quads[q] += c.luma() / 64.0;
        }
        quads
    };
    let exact0 = mean_light(true, 0);
    let exact1 = mean_light(true, 1);
    let fast0 = mean_light(false, 0);
    let fast1 = mean_light(false, 1);
    for q in 0..4 {
        let truth = 0.5 * (exact0[q] + exact1[q]);
        let exact_spread = (exact0[q] - exact1[q]).abs();
        let fast_spread = (fast0[q] - fast1[q]).abs();
        let fast_mean = 0.5 * (fast0[q] + fast1[q]);
        let rel_err = (fast_mean - truth).abs() / truth.max(1e-6);
        assert!(
            rel_err < 0.03,
            "quad {q}: fast {fast_mean:.2} (seeds {:.2}, {:.2}) vs exact {truth:.2} (seeds {:.2}, {:.2}), rel_err {:.4}",
            fast0[q], fast1[q], exact0[q], exact1[q], rel_err
        );
        assert!(
            fast_spread < 0.03 * truth + 2.0 * exact_spread,
            "quad {q}: fast seed spread {fast_spread:.2} vs exact {exact_spread:.2} (truth {truth:.2})"
        );
    }
}

/// Telephoto shot looking nearly into a low sun behind foreground trunks with
/// dense background branches behind them:
/// 1. Depth-locked pivots keep visibility directly in front of the central
///    trunk occluded instead of letting lens-pivoted 0.53-degree rays bite
///    through its edge.
/// 2. Coarse-to-fine continuous visibility suppresses frozen radial stripes
///    across an off-center foreground trunk while matching exact solar-disc
///    ray tracing.
#[test]
fn telephoto_trunks_have_no_parallax_bite_or_radial_stripes() {
    use em_base::hash::{combine, Rng};
    use em_base::{Fx8, V3x8};
    use em_geo::{Placed, Ray, Shape, World};
    use em_render::env::SUN_ANGLE;
    use em_render::shafts::Shafts;
    use std::f32::consts::TAU;
    use std::sync::Arc;

    let trunk = Arc::new(Shape::new(shapes::rounded_box(v3(32.0, 2_500.0, 32.0), 0.0, 1)));
    let twig = Arc::new(Shape::new(shapes::rounded_box(v3(500.0, 8.0, 8.0), 0.0, 1)));
    let place = |s: &Arc<Shape>, p: V3| Placed::new(s.clone(), Xf::translate(p), Xf::translate(p));
    let mut items = vec![
        place(&trunk, v3(0.0, 0.0, -2_450.0)),
        place(&trunk, v3(140.0, 0.0, -2_600.0)),
    ];
    let mut r = Rng::new(42);
    for _ in 0..90 {
        items.push(place(&twig, v3(r.range(-250.0, 350.0), r.range(700.0, 2_100.0), r.range(-7_000.0, -5_000.0))));
    }
    let world = World::new(items);
    let dir = v3(0.0, 12.0f32.to_radians().sin(), -12.0f32.to_radians().cos()).norm();
    let (a, b) = dir.basis();
    let camera = Camera { xf: [Xf::translate(v3(0.0, 150.0, 0.0)); 2], focal: 105.0, ..Camera::default() };
    let shafts = Shafts::new((dir, V3::ONE), &camera, &world, 0);

    let exact_vis = |p: V3, seed: u32, samples: usize| -> f32 {
        let mut rng = Rng::new(seed);
        let mut open = 0u32;
        for _ in 0..samples {
            let (turn, off) = (rng.f() * TAU, rng.f().sqrt() * SUN_ANGLE.tan());
            let d = (dir + (a * turn.cos() + b * turn.sin()) * off).norm();
            if !world.blocked(Ray { o: p, d, tmin: 1e-2, tmax: f32::INFINITY }, 0.0) {
                open += 1;
            }
        }
        open as f32 / samples as f32
    };

    // 1. Directly in front of the central trunk: must remain occluded, matching exact rays.
    let (mut cen_shafts, mut cen_exact) = (0.0f32, 0.0f32);
    for k in 0..16 {
        let p = v3(0.0, 500.0 + k as f32 * 8.0, -2_380.0);
        let (known, vis) = shafts.lit(&world, V3x8::splat(p), (Fx8::splat(0.37), Fx8::splat(0.61)));
        assert!(known.all());
        cen_shafts += vis.lane(0);
        cen_exact += exact_vis(p, 100 + k, 128);
    }
    cen_shafts /= 16.0;
    cen_exact /= 16.0;
    assert!(
        cen_shafts < 0.05 && (cen_shafts - cen_exact).abs() < 0.05,
        "central trunk bite: shafts={cen_shafts:.3}, exact={cen_exact:.3}"
    );

    // 2. Vertical line down the front of the off-center trunk (16 spp): frozen
    //    stripes do not vanish with spp, whereas penumbra-jittered coarse shafts
    //    converge smoothly to exact solar-disc visibility.
    let n_rays = 36usize;
    let spp = 16usize;
    let (mut prof_shafts, mut prof_exact) = (Vec::with_capacity(n_rays), Vec::with_capacity(n_rays));
    for iy in 0..n_rays {
        let target = v3(140.0, 320.0 + iy as f32 * 10.0, -2_580.0);
        let o = camera.xf[0].o;
        let (mut s_sum, mut e_sum) = (0.0f32, 0.0f32);
        let steps = 24usize;
        let mut rng = Rng::new(combine(iy as u32, 0xbeef));
        for st in 0..steps {
            let p = o + (target - o) * ((st as f32 + 0.5) / steps as f32);
            for _ in 0..spp {
                let (_, vis) = shafts.lit(&world, V3x8::splat(p), (Fx8::splat(rng.f()), Fx8::splat(rng.f())));
                s_sum += vis.lane(0);
            }
            e_sum += exact_vis(p, combine(iy as u32, st as u32 + 900), 64);
        }
        prof_shafts.push(s_sum / (steps * spp) as f32);
        prof_exact.push(e_sum / steps as f32);
    }
    let rms_hp = |v: &[f32]| -> f32 {
        let acc: f32 = (0..v.len())
            .map(|i| {
                let (lo, hi) = (i.saturating_sub(2), (i + 3).min(v.len()));
                let mean = v[lo..hi].iter().sum::<f32>() / (hi - lo) as f32;
                (v[i] - mean).powi(2)
            })
            .sum();
        (acc / v.len() as f32).sqrt()
    };
    let hp_shafts = rms_hp(&prof_shafts);
    let hp_exact = rms_hp(&prof_exact);
    let mae: f32 = prof_shafts.iter().zip(&prof_exact).map(|(a, b)| (a - b).abs()).sum::<f32>() / n_rays as f32;
    assert!(
        hp_shafts < 0.025 && mae < 0.05,
        "radial stripes across off-center trunk: hp_shafts={hp_shafts:.4}, hp_exact={hp_exact:.4}, mae={mae:.4}"
    );
}
