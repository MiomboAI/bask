//! A bank of fog in the sun is as bright as light that is followed through all
//! of its scatterings makes it, close to the sun and away from it.

mod common;

use common::{item, material};
use em_base::hash::Rng;
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::media::{Phase, Way};
use em_render::{render, Settings, ShotCache};
use em_scene::*;
use std::f32::consts::{LN_2, TAU};

const EYE: V3 = v3(0.0, 150.0, 0.0);
/// Farther than any light gets.
const FAR: f32 = 1e6;

/// Droplets that take half the light over `half` cm and half as many at `high`.
fn fog(half: f32, high: f32) -> Haze {
    let scatter = V3::splat(LN_2 / half);
    Haze { scatter, absorb: V3::ZERO, g: 0.6, round: 0.5, through: 0.5, base: 0.0, half_height: high, wisps: 0.0, drift: V3::ZERO }
}

/// A direction by its height over the horizon and the angle to the side.
fn towards(up: f32, side: f32) -> V3 {
    let ((s, c), (x, z)) = (up.to_radians().sin_cos(), side.to_radians().sin_cos());
    v3(c * x, s, -c * z)
}

/// How far it is to the black ground.
fn ground(p: V3, d: V3) -> f32 {
    if d.y < 0.0 { p.y / -d.y } else { FAR }
}

/// Light that comes to the eye from direction `look`, for one that falls on
/// what faces the sun above the fog.
fn followed(h: &Haze, sun: V3, look: V3) -> f32 {
    const N: usize = 40_000;
    let mut r = Rng::new(9);
    let phase = Phase::of_haze(h);
    let mut sum = 0.0;
    for _ in 0..N {
        let (mut p, mut d) = (EYE, look);
        loop {
            let way = Way::new(h, p, d, ground(p, d));
            let u = r.f();
            if u >= 1.0 - way.passes().x {
                break;
            }
            let (t, ..) = way.points(em_base::Fx8::splat(u / (1.0 - way.passes().x)));
            p += d * t.lane(0);
            sum += phase.of(d.dot(sun)) * Way::new(h, p, sun, FAR).passes().x;
            d = phase.sample(d, r.f(), r.f());
        }
    }
    sum / N as f32
}

/// The same as the renderer sees it.
fn rendered(h: &Haze, sun: V3, look: V3) -> f32 {
    const ANGLE: f32 = 0.005;
    let black = material(&[(Slot::Spec, 0.0), (Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0)], |_| {});
    let scene = Scene {
        items: vec![item(shapes::plane(FAR, FAR), black, 1)],
        lights: vec![Light::new(LightShape::Sun { dir: sun, angle: ANGLE }, V3::ONE)],
        haze: Some(*h),
        camera: Camera { xf: [Xf::look_at(EYE, EYE + look, V3::Y); 2], focal: 2000.0, fstop: 64.0, focus: [1e4; 2], ..Camera::default() },
        ..Scene::default()
    };
    let set = Settings { w: 32, h: 32, spp: 64, bounces: 1, ..Settings::default() };
    let light = render(&scene, &mut ShotCache::default(), &set).beauty();
    let falls = TAU * 2.0 * (0.5 * ANGLE).sin().powi(2);
    light.iter().map(|c| c.x).sum::<f32>() / light.len() as f32 / falls
}

#[test]
fn a_bank_of_fog_is_as_bright_as_light_followed_all_the_way() {
    // Half the light over this many metres, half as dense at this height, the
    // sun and the eye so many degrees up, how far apart they look, and by which
    // factor it may be off: more where the sun can hardly be seen.
    for (half, high, up, look, side, off) in [
        (60.0, 15.0, 12.0, 9.0, 3.0, 1.2),
        (60.0, 15.0, 12.0, 9.0, 16.0, 1.2),
        (60.0, 15.0, 12.0, 9.0, 40.0, 1.2),
        (200.0, 40.0, 20.0, 5.0, 60.0, 1.2),
        (60.0, 1.6, 7.0, 2.0, 6.0, 1.2),
        (75.0, 37.0, 6.0, 4.0, 3.0, 2.0),
        (75.0, 37.0, 6.0, 4.0, 25.0, 2.0f32),
    ] {
        let h = fog(half * 100.0, high * 100.0);
        let (sun, look) = (towards(up, 0.0), towards(look, side));
        let (is, should) = (rendered(&h, sun, look), followed(&h, sun, look));
        assert!((is / should).ln().abs() < off.ln(), "haze {half}m high {high}m, sun {up} up, {side} to the side: {is}, followed {should}");
    }
}

/// Share of the light that comes to the eye from direction `look` under a sky
/// that is as bright everywhere, over black ground.
fn followed_from_sky(h: &Haze, look: V3) -> f32 {
    const N: usize = 40_000;
    let mut r = Rng::new(5);
    let phase = Phase::of_haze(h);
    let mut sum = 0.0;
    for _ in 0..N {
        let (mut p, mut d) = (EYE, look);
        loop {
            let way = Way::new(h, p, d, ground(p, d));
            let (u, passes) = (r.f(), way.passes().x);
            if u >= 1.0 - passes {
                sum += if d.y > 0.0 { 1.0 } else { 0.0 };
                break;
            }
            let (t, ..) = way.points(em_base::Fx8::splat(u / (1.0 - passes)));
            p += d * t.lane(0);
            d = phase.sample(d, r.f(), r.f());
        }
    }
    sum / N as f32
}

#[test]
fn and_so_it_is_under_an_even_sky() {
    for (half, high, round, look) in [(60.0, 15.0, 0.5, 5.0), (60.0, 15.0, 0.5, 30.0), (200.0, 40.0, 0.5, 5.0), (60.0, 15.0, 0.0, 5.0), (75.0, 37.0, 0.0, 5.0f32)] {
        let h = Haze { round, through: round, ..fog(half * 100.0, high * 100.0) };
        let look = towards(look, 0.0);
        let black = material(&[(Slot::Spec, 0.0), (Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0)], |_| {});
        let scene = Scene {
            items: vec![item(shapes::plane(FAR, FAR), black, 1)],
            env: Env::Uniform(V3::ONE),
            haze: Some(h),
            camera: Camera { xf: [Xf::look_at(EYE, EYE + look, V3::Y); 2], focal: 2000.0, fstop: 64.0, focus: [1e4; 2], ..Camera::default() },
            ..Scene::default()
        };
        let mut both = vec![];
        for exact in [false, true] {
            let set = Settings { w: 32, h: 32, spp: 64, bounces: 1, exact, ..Settings::default() };
            let light = render(&scene, &mut ShotCache::default(), &set).beauty();
            both.push(light.iter().map(|c| c.x).sum::<f32>() / light.len() as f32);
        }
        let should = followed_from_sky(&h, look);
        for is in both {
            assert!((is / should).ln().abs() < 0.2, "haze {half}m high {high}m, {round} round the droplets: {is}, followed {should}");
        }
    }
}

/// Light that comes to the eye from direction `look` in even fog without end, for
/// a lamp at `lamp` that shines one candela to all sides.
fn followed_from_lamp(h: &Haze, lamp: V3, look: V3) -> f32 {
    const N: usize = 40_000;
    let mut r = Rng::new(3);
    let phase = Phase::of_haze(h);
    let takes = h.scatter.x;
    let mut sum = 0.0;
    for _ in 0..N {
        let (mut p, mut d) = (EYE, look);
        for _ in 0..150 {
            // Points on the way are sought where they are close to the lamp.
            let (past, beside) = ((lamp - p).dot(d), ((lamp - p) - d * (lamp - p).dot(d)).len().max(1e-3));
            let (from, to) = ((-past / beside).atan(), 0.25 * TAU);
            let t = past + beside * (from + (to - from) * r.f()).tan();
            let way = lamp - (p + d * t.max(0.0));
            sum += takes * (-takes * (t + way.len())).exp() * phase.of(d.dot(way.norm())) * (to - from) / beside;
            p += d * (-(1.0 - r.f()).ln() / takes);
            d = phase.sample(d, r.f(), r.f());
        }
    }
    sum / N as f32
}

#[test]
fn and_so_it_is_around_a_lamp() {
    for (deep, wet) in [(0.1, 0.5), (1.0, 0.5), (4.0, 0.5), (0.1, 0.0), (1.0, 0.0), (4.0, 0.0)] {
        for side in [2.0, 10.0, 40.0f32] {
            let h = Haze { round: wet, through: wet, ..fog(6000.0, f32::INFINITY) };
            let lamp = EYE + towards(0.0, 0.0) * (deep / h.scatter.x);
            let look = towards(0.0, side);
            const SIZE: f32 = 5.0;
            let scene = Scene {
                lights: vec![Light::new(LightShape::Sphere { c: lamp, r: SIZE }, V3::splat(1.0 / (0.5 * TAU * SIZE * SIZE)))],
                haze: Some(h),
                camera: Camera { xf: [Xf::look_at(EYE, EYE + look, V3::Y); 2], focal: 2000.0, fstop: 64.0, focus: [1e4; 2], ..Camera::default() },
                ..Scene::default()
            };
            let set = Settings { w: 32, h: 32, spp: 64, bounces: 1, ..Settings::default() };
            let light = render(&scene, &mut ShotCache::default(), &set).beauty();
            let (is, should) = (light.iter().map(|c| c.x).sum::<f32>() / light.len() as f32, followed_from_lamp(&h, lamp, look));
            assert!((is / should).ln().abs() < 0.35, "{deep} deep, {wet} drops, {side} to the side: {is:e}, followed {should:e}");
        }
    }
}
