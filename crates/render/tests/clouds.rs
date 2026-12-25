//! A ball of fog in the sun is as bright as light that is followed through all
//! of its scatterings makes it, and a ball of fire is a lamp.

mod common;

use common::{item, material};
use em_base::hash::Rng;
use em_base::{v3, Aabb, Xf, V3};
use em_field::Lattice;
use em_geo::shapes;
use em_render::media::{hg, hg_sample};
use em_render::{render, Settings, ShotCache};
use em_scene::*;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

const RADIUS: f32 = 10.0;
const FAR: f32 = 300.0;

/// Light that the ball sends to an eye far away on the z axis, relative to
/// what falls on it from the sun, by the optical depth of its radius.
fn followed(depth: f32, g: f32, sun: V3) -> f32 {
    const N: usize = 60_000;
    let mut r = Rng::new(5);
    // Way to the edge of a ball of radius one.
    let out = |p: V3, d: V3| (p.dot(d).powi(2) - p.len2() + 1.0).max(0.0).sqrt() - p.dot(d);
    let mut sum = 0.0;
    for _ in 0..N {
        let (turn, x) = (TAU * r.f(), r.f().sqrt());
        let mut p = v3(x * turn.cos(), x * turn.sin(), (1.0 - x * x).sqrt());
        let mut d = -V3::Z;
        loop {
            p += d * (-(1.0 - r.f()).ln() / depth);
            if p.len2() > 1.0 {
                break;
            }
            sum += hg(g, d.dot(sun)) * (-depth * out(p, sun)).exp();
            d = hg_sample(g, d, r.f(), r.f());
        }
    }
    sum / N as f32
}

/// A ball around the origin whose density is 1 up to its edge.
fn ball(radius: f32) -> (Aabb, Density) {
    const POINTS: usize = 41;
    // Its edge falls between the points of the net, which reaches beyond it.
    let r = 1.05 * radius;
    let h = 2.0 * r / (POINTS - 1) as f32;
    let at = |i: usize| i as f32 * h - r;
    let from = |i: usize| v3(at(i % POINTS), at(i / POINTS % POINTS), at(i / POINTS / POINTS)).len();
    let v = (0..POINTS.pow(3)).map(|i| ((radius - from(i)) / h + 0.5).clamp(0.0, 1.0)).collect();
    let net = Lattice::new(V3::splat(-r), h, [POINTS; 3], v);
    (Aabb { lo: V3::splat(-r), hi: V3::splat(r) }, Density::Lattice(Arc::new(net)))
}

/// The same as the renderer sees it.
fn rendered(depth: f32, g: f32, sun: V3) -> f32 {
    const SIDE: usize = 48;
    const ANGLE: f32 = 0.005;
    let (bounds, density) = ball(RADIUS);
    let volume = Volume {
        inv: Xf::ID,
        bounds,
        density,
        scatter: V3::splat(depth / RADIUS),
        absorb: V3::ZERO,
        g,
        emit: V3::ZERO,
    };
    let camera = Camera {
        xf: [Xf::translate(v3(0.0, 0.0, FAR)); 2],
        focal: 300.0,
        fstop: 64.0,
        focus: [FAR; 2],
        ..Camera::default()
    };
    let pixel = 2.0 * camera.half_pixel(SIDE) * FAR;
    let lights = vec![Light::new(LightShape::Sun { dir: sun, angle: ANGLE }, V3::ONE)];
    let scene = Scene { lights, volumes: vec![volume], camera, ..Scene::default() };
    let set = Settings { w: SIDE, h: SIDE, spp: 32, bounces: 1, ..Settings::default() };
    let sum: f32 = render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|c| c.x).sum();
    let falls = TAU * 2.0 * (0.5 * ANGLE).sin().powi(2);
    sum * pixel * pixel / (PI * RADIUS * RADIUS) / falls
}

#[test]
fn fog_is_as_bright_as_light_followed_all_the_way() {
    for (depth, g, degrees) in [(0.25, 0.75, 60.0f32), (0.5, 0.5, 90.0), (1.0, 0.75, 120.0), (2.0, 0.0, 60.0), (4.0, 0.5, 90.0)] {
        // Light goes on by this angle to reach the eye.
        let (s, c) = degrees.to_radians().sin_cos();
        let sun = v3(s, 0.0, -c);
        let (is, should) = (rendered(depth, g, sun), followed(depth, g, sun));
        assert!((is / should - 1.0).abs() < 0.2, "{depth} deep, {g} forward, {degrees} degrees: {is}, followed {should}");
    }
}

/// Mean light on a floor beside a ball of `glow` cd/m^2, either of fire or of
/// frosted glass, and how much a pixel differs from its neighbour.
fn beside(fire: bool, floor: &[(Slot, f32)], exact: bool) -> (f32, f32) {
    const R: f32 = 2.0;
    const DEEP: f32 = 6.0;
    let (c, glow) = (v3(0.0, 25.0, -14.0), V3::splat(500.0));
    let mut scene = Scene { items: vec![item(shapes::plane(300.0, 300.0), material(floor, |_| {}), 1)], ..Scene::default() };
    if fire {
        let (bounds, density) = ball(R);
        let absorb = V3::splat(DEEP);
        scene.volumes.push(Volume { inv: Xf::translate(-c), bounds, density, scatter: V3::ZERO, absorb, g: 0.0, emit: glow * DEEP });
    } else {
        let mut bulb = shapes::sphere(R, 48);
        bulb.transform(&Xf::translate(c));
        scene.items.push(Item { light: Some(0), no_shadow: true, ..item(bulb, Arc::new(Material::default()), 2) });
        scene.lights.push(Light::new(LightShape::Sphere { c, r: R }, glow));
    }
    let eye = Xf::look_at(v3(0.0, 30.0, 40.0), V3::ZERO, V3::Y);
    scene.camera = Camera { xf: [eye; 2], fstop: 64.0, focus: [50.0; 2], ..Camera::default() };
    let set = Settings { w: 32, h: 32, spp: 64, bounces: 3, exact, ..Settings::default() };
    let px: Vec<f32> = render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.x).collect();
    let mean = px.iter().sum::<f32>() / px.len() as f32;
    let rough = px.windows(2).map(|w| (w[0] - w[1]).abs()).sum::<f32>() / px.len() as f32;
    (mean, rough / mean)
}

#[test]
fn fire_lights_a_floor_like_a_lamp() {
    let grey = |v: f32| [(Slot::ColorR, v), (Slot::ColorG, v), (Slot::ColorB, v)];
    let matte = [&grey(0.3)[..], &[(Slot::Spec, 0.0)]].concat();
    let metal = |rough: f32| [&grey(0.8)[..], &[(Slot::Metal, 1.0), (Slot::Rough, rough)]].concat();
    for (name, floor) in [("matte", matte), ("brushed", metal(0.4)), ("polished", metal(0.05))] {
        for exact in [false, true] {
            let ((fire, grain), (lamp, usual)) = (beside(true, &floor, exact), beside(false, &floor, exact));
            assert!((fire / lamp - 1.0).abs() < 0.06, "{name}: {fire} by fire, {lamp} by lamp");
            assert!(grain < 1.3 * usual + 0.02, "{name}: grain {grain}, by lamp {usual}");
        }
    }
}
