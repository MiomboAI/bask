//! What glows without being a lamp lights a scene as well as a lamp would.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_field::{Graph, Input};
use em_geo::{profile, shapes, Mesh};
use em_render::{render, Settings, ShotCache};
use em_scene::*;
use std::sync::Arc;

const SIDE: usize = 24;
const NITS: f32 = 1000.0;

/// Something bright above a floor.
#[derive(Clone, Copy)]
enum Bright {
    /// A small ball.
    Ball,
    /// A panel that lies flat.
    Panel,
}

impl Bright {
    fn body(self) -> Mesh {
        match self {
            Bright::Ball => shapes::sphere(3.0, 48),
            Bright::Panel => shapes::plane(8.0, 8.0),
        }
    }
    fn light(self, c: V3) -> Light {
        let shape = match self {
            Bright::Ball => LightShape::Sphere { c, r: 3.0 },
            // Shines downwards, where everything is.
            Bright::Panel => LightShape::Rect { c, u: v3(4.0, 0.0, 0.0), v: v3(0.0, 0.0, 4.0) },
        };
        Light::new(shape, V3::splat(NITS))
    }
}

/// A floor with a wall behind it, both made of `m`, in the light of something
/// that is a lamp or just glows. The light of every pixel.
fn lit(bright: Bright, m: &Arc<Material>, haze: Option<Haze>, lamp: bool, exact: bool, spp: u32) -> Vec<f32> {
    let c = v3(0.0, 30.0, 0.0);
    let glow = material(
        &[(Slot::EmitR, NITS), (Slot::EmitG, NITS), (Slot::EmitB, NITS), (Slot::Spec, 0.0), (Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0)],
        |_| {},
    );
    let mut body = bright.body();
    body.transform(&Xf::translate(c));
    let mut wall = shapes::rounded_box(v3(200.0, 29.0, 1.0), 0.0, 0);
    wall.transform(&Xf::translate(v3(0.0, 0.0, -20.0)));
    let shining = Item { light: lamp.then_some(0), off_camera: true, ..item(body, glow, 3) };
    let scene = Scene {
        items: vec![item(shapes::plane(200.0, 200.0), m.clone(), 1), item(wall, m.clone(), 2), shining],
        lights: if lamp { vec![bright.light(c)] } else { vec![] },
        haze,
        camera: Camera { xf: [Xf::look_at(v3(0.0, 70.0, 90.0), v3(0.0, 5.0, -10.0), V3::Y); 2], focal: 50.0, fstop: 64.0, focus: [110.0; 2], ..Camera::default() },
        ..Scene::default()
    };
    let set = Settings { w: SIDE, h: SIDE, spp, bounces: 4, exact, ..Settings::default() };
    render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.x).collect()
}

fn mean(v: &[f32]) -> f32 {
    v.iter().sum::<f32>() / v.len() as f32
}

/// Mean distance of pixels from what they should be, as a share of the mean.
/// Not that of the squares: haze close to what glows gives a rare path so much
/// light that a single one would decide about them.
fn off(v: &[f32], truth: &[f32]) -> f32 {
    v.iter().zip(truth).map(|(a, b)| (a - b).abs()).sum::<f32>() / v.len() as f32 / mean(truth)
}

/// Whoever has a few paths only gets as much light from what glows as from a
/// lamp in its place, and little more noise: nobody waits for paths that happen
/// to come upon it.
#[test]
fn what_glows_shines_like_a_lamp() {
    let grey = [(Slot::ColorR, 0.5), (Slot::ColorG, 0.5), (Slot::ColorB, 0.5)];
    let matte = material(&[&grey[..], &[(Slot::Spec, 0.0), (Slot::Rough, 1.0)]].concat(), |_| {});
    let satin = material(&[&grey[..], &[(Slot::Metal, 1.0), (Slot::Rough, 0.25)]].concat(), |_| {});
    let mist = Haze { scatter: V3::splat(2e-3), absorb: V3::ZERO, g: 0.3, round: 0.0, through: 0.0, base: 0.0, half_height: 2e3, wisps: 0.0, drift: V3::ZERO };
    for (name, bright, m, haze) in [
        ("ball, matte", Bright::Ball, &matte, None),
        ("ball, satin", Bright::Ball, &satin, None),
        ("ball, haze", Bright::Ball, &matte, Some(mist)),
        ("panel, matte", Bright::Panel, &matte, None),
        ("panel, satin", Bright::Panel, &satin, None),
    ] {
        let light = |lamp: bool, exact: bool, spp: u32| lit(bright, m, haze.clone(), lamp, exact, spp);
        let truth = light(true, true, 512);
        for exact in [true, false] {
            let much = mean(&light(false, exact, 256)) / mean(&truth);
            assert!((much - 1.0).abs() < 0.025, "{name}, exact {exact}: {much} of the light");
            let [lamp, glow] = [true, false].map(|lamp| off(&light(lamp, exact, 8), &truth));
            assert!(glow < 1.5 * lamp + 0.1, "{name}, exact {exact}: noise {glow}, that of a lamp {lamp}");
        }
    }
}

/// A facing-dependent conical lampshade shell beside a close wall far from the
/// origin sheds the same light when sampled directly as when left to paths
/// alone, to within 0.1 %.
#[test]
fn facing_shade_in_room_matches_paths_alone() {
    let origin = v3(260.0, 120.0, -300.0);
    let wall = material(&[(Slot::ColorR, 0.5), (Slot::ColorG, 0.5), (Slot::ColorB, 0.5), (Slot::Spec, 0.0), (Slot::Rough, 1.0)], |_| {});
    let shade_mat = |paths_alone: bool| {
        let mut g = Graph::new();
        let f = g.input(Input::Facing);
        let f2 = g.mul(f, f);
        let a = g.k(0.35);
        let b = g.k(0.65);
        let bf2 = g.mul(b, f2);
        let s = g.sum(a, bf2);
        let gain = g.k(350.0);
        let mut e = g.mul(gain, s);
        if paths_alone {
            // A zero at exact grazing (`facing == 0`) fails the 5-knot fit so
            // `Luminous` leaves the shade to paths while keeping radiance
            // identical for every ray with `facing > 1e-4` (< 1e-8 of flux).
            let eps = g.k(1e-4);
            let cond = g.sub(f, eps);
            let zero = g.k(0.0);
            e = g.select(cond, e, zero);
        }
        let col = g.k(0.2);
        let rough = g.k(0.9);
        let spec = g.k(0.0);
        Arc::new(Material {
            program: g.compile(&[e, e, e, col, col, col, rough, spec]),
            slots: vec![Slot::EmitR, Slot::EmitG, Slot::EmitB, Slot::ColorR, Slot::ColorG, Slot::ColorB, Slot::Rough, Slot::Spec],
            ..Material::default()
        })
    };
    let placed_box = |size: V3, at: V3| {
        let mut m = shapes::rounded_box(size, 0.0, 0);
        m.transform(&Xf::translate(at));
        m
    };
    let mut shade = shapes::lathe(&profile::shell(&[(21.0, 0.0), (16.0, 25.0)], 0.12), 48);
    shade.transform(&Xf::translate(origin));
    let right_wall = placed_box(v3(2.0, 80.0, 120.0), origin + v3(30.0, -30.0, 0.0));
    let back_wall = placed_box(v3(120.0, 80.0, 2.0), origin + v3(0.0, -30.0, -36.0));
    let floor = placed_box(v3(120.0, 2.0, 120.0), origin + v3(0.0, -31.0, 0.0));
    let build = |paths_alone: bool| Scene {
        items: vec![
            item(right_wall.clone(), wall.clone(), 1),
            item(back_wall.clone(), wall.clone(), 2),
            item(floor.clone(), wall.clone(), 3),
            item(shade.clone(), shade_mat(paths_alone), 4),
        ],
        camera: Camera {
            // Aim squarely at the right wall 8 cm beside the shade and the back
            // corner, where close-range shadow rays graze and face the cone.
            xf: [Xf::look_at(origin + v3(8.0, 12.0, 48.0), origin + v3(29.0, 12.0, -4.0), V3::Y); 2],
            focal: 75.0,
            fstop: 64.0,
            focus: [56.0; 2],
            ..Camera::default()
        },
        ..Scene::default()
    };
    let render_mean = |scene: &Scene| {
        let mut cache = ShotCache::default();
        const SEEDS: u32 = 96;
        let mut vals = Vec::new();
        for seed in 1..=SEEDS {
            let set = Settings { w: 12, h: 12, spp: 64, bounces: 8, seed, exact: true, ..Settings::default() };
            let px = render(scene, &mut cache, &set).beauty();
            vals.push(px.iter().map(|p| p.x as f64).sum::<f64>() / px.len() as f64);
        }
        let m = vals.iter().sum::<f64>() / vals.len() as f64;
        let var = vals.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / (vals.len() * (vals.len() - 1)) as f64;
        (m, var.sqrt())
    };
    let (sampled, se_s) = render_mean(&build(false));
    let (paths, se_p) = render_mean(&build(true));
    let se = se_s.hypot(se_p);
    assert!(
        (sampled / paths - 1.0).abs() < 0.001,
        "sampled={sampled:.5}±{se_s:.5} vs paths={paths:.5}±{se_p:.5} (rel={:+.4}%, z={:+.2})",
        (sampled / paths - 1.0) * 100.0,
        (sampled - paths) / se,
    );
}
