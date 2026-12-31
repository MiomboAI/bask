//! Things too small for paths to find, which are drawn instead.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Settings, ShotCache};
use em_scene::*;
use std::sync::Arc;

const SIDE: usize = 32;

/// A ball, where it is when the shutter opens and closes, what is around it
/// and where the lamp is.
struct Case {
    of: Arc<Material>,
    at: [V3; 2],
    r: f32,
    around: Vec<Item>,
    lamp: V3,
    /// How the lens bends the picture.
    distortion: f32,
}

impl Case {
    fn still(at: V3, r: f32) -> Case {
        Case { of: grey(0.5), at: [at; 2], r, around: vec![], lamp: v3(150.0, 200.0, 0.0), distortion: 0.0 }
    }

    /// The light in a picture that is sharp 1 m away, the ball in it or not.
    fn picture(&self, ball: Option<Item>, spp: u32) -> f32 {
        let xf = [Xf::translate(self.lamp); 2];
        let bulb = Item { light: Some(0), off_camera: true, xf, ..item(shapes::sphere(10.0, 32), Arc::new(Material::default()), 1) };
        let scene = Scene {
            items: self.around.iter().cloned().chain([bulb]).chain(ball).collect(),
            lights: vec![Light::new(LightShape::Sphere { c: self.lamp, r: 10.0 }, V3::splat(1000.0))],
            camera: Camera { xf: [Xf::ID; 2], focal: 200.0, fstop: 4.0, focus: [100.0; 2], distortion: self.distortion, ..Camera::default() },
            ..Scene::default()
        };
        let set = Settings { w: SIDE, h: SIDE, spp, bounces: 3, exact: true, ..Settings::default() };
        render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.x).sum()
    }

    /// What each of `n` balls adds to it on average. They are drawn if they
    /// throw no shadow; otherwise paths have to find them. The shadow falls
    /// outside the picture.
    fn adds(&self, no_shadow: bool, n: u64, spp: u32) -> f32 {
        let ball = |k| Item { no_shadow, xf: self.at.map(Xf::translate), ..item(shapes::sphere(self.r, 24), self.of.clone(), 2 + k) };
        (0..n).map(|k| self.picture(Some(ball(k)), spp)).sum::<f32>() / n as f32 - self.picture(None, spp)
    }
}

fn grey(v: f32) -> Arc<Material> {
    material(&[(Slot::ColorR, v), (Slot::ColorG, v), (Slot::ColorB, v), (Slot::Spec, 0.0)], |_| {})
}

fn water() -> Arc<Material> {
    material(&[(Slot::Clear, 1.0), (Slot::Rough, 0.0)], |m| (m.ior, m.interior) = (1.33, Some(Medium::VACUUM)))
}

/// A sheet that faces the lens, `z` away from it.
fn sheet(x: [f32; 2], z: f32, v: f32) -> Item {
    let mut s = shapes::plane(x[1] - x[0], 400.0);
    s.transform(&(Xf::translate(v3(0.5 * (x[0] + x[1]), 0.0, -z)) * Xf::rotate(V3::X, std::f32::consts::FRAC_PI_2)));
    item(s, grey(v), 9)
}

/// A mirror behind all else that faces the lens.
fn mirror() -> Item {
    let silver = material(&[(Slot::Metal, 1.0), (Slot::Rough, 0.0), (Slot::ColorR, 1.0), (Slot::ColorG, 1.0), (Slot::ColorB, 1.0)], |_| {});
    Item { materials: [silver].into(), ..sheet([-200.0, 200.0], 230.0, 0.0) }
}

/// A firefly that is seen twice, over a pond say, is as bright both times.
#[test]
fn what_glows_is_seen_in_a_mirror_too() {
    let glow = material(&[(Slot::ColorR, 0.0), (Slot::Spec, 0.0), (Slot::EmitR, 500.0)], |_| {});
    // To the side, or it would hide its own image.
    let alone = Case { of: glow, ..Case::still(v3(5.0, 1.0, -160.0), 0.6) };
    let before = Case { of: alone.of.clone(), around: vec![mirror()], ..Case::still(alone.at[0], 0.6) };
    let (once, drawn, found) = (alone.adds(true, 20, 16), before.adds(true, 20, 256), before.adds(false, 1, 4096));
    assert!((drawn / found - 1.0).abs() < 0.08, "{drawn} drawn, {found} found");
    // The image is 300 away, the firefly itself 160.
    let both = 1.0 + (160.0f32 / 300.0).powi(2);
    assert!((drawn / once / both - 1.0).abs() < 0.08, "{once} once, {drawn} with its image");
}

#[test]
fn specks_are_as_bright_as_paths_find_them() {
    let far = v3(0.0, 0.0, -160.0);
    for (name, within, paths, case) in [
        ("behind the focus", 0.08, 1024, Case::still(far, 0.6)),
        ("before the focus", 0.08, 1024, Case::still(v3(1.0, 1.0, -60.0), 0.35)),
        ("in focus", 0.08, 1024, Case::still(v3(-2.0, 1.0, -100.0), 0.2)),
        ("falling", 0.08, 1024, Case { at: [v3(1.0, 3.0, -160.0), v3(1.5, -3.0, -158.0)], ..Case::still(far, 0.6) }),
        ("half hidden", 0.08, 4096, Case { around: vec![sheet([-9.0, 0.0], 50.0, 0.0)], ..Case::still(far, 0.6) }),
        ("near a corner that a wide lens bends", 0.08, 1024, Case { distortion: -0.12, ..Case::still(v3(8.2, 8.2, -130.0), 0.35) }),
        // It bends the light of a lamp that is not in the picture, which only
        // one path in thirty that meets it can see.
        ("a drop", 0.25, 8192, Case { of: water(), lamp: v3(40.0, 60.0, -300.0), ..Case::still(far, 0.6) }),
        ("before a wall", 0.08, 1024, Case { around: vec![sheet([-200.0, 200.0], 300.0, 0.9)], ..Case::still(far, 0.6) }),
    ] {
        let (drawn, found) = (case.adds(true, 100, 1), case.adds(false, 1, paths));
        println!("{name}: {drawn} drawn, {found} found");
        assert!((drawn / found - 1.0).abs() < within, "{name}: {drawn} drawn, {found} found");
    }
}
