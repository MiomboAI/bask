//! A ball of fog in the sun is as bright as light that is followed through all
//! of its scatterings makes it.

use em_base::hash::Rng;
use em_base::{v3, Aabb, Xf, V3};
use em_field::Lattice;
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

/// The same as the renderer sees it.
fn rendered(depth: f32, g: f32, sun: V3) -> f32 {
    const SIDE: usize = 48;
    const ANGLE: f32 = 0.005;
    const POINTS: usize = 41;
    let h = 2.0 * RADIUS / (POINTS - 1) as f32;
    let at = |i: usize| i as f32 * h - RADIUS;
    let inside = |i: usize| v3(at(i % POINTS), at(i / POINTS % POINTS), at(i / POINTS / POINTS)).len();
    // The edge falls between the points of the net.
    let fog = (0..POINTS.pow(3)).map(|i| ((RADIUS - inside(i)) / h + 0.5).clamp(0.0, 1.0)).collect();
    let volume = Volume {
        inv: Xf::ID,
        bounds: Aabb { lo: V3::splat(-RADIUS), hi: V3::splat(RADIUS) },
        density: Density::Lattice(Arc::new(Lattice::new(V3::splat(-RADIUS), h, [POINTS; 3], fog))),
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
