//! What is in sight, for the camera and for light on its way.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Prepared, Settings, ShotCache};
use em_scene::*;
use std::sync::Arc;

/// Equally bright from everywhere.
fn floor() -> Item {
    let matte = [(Slot::Spec, 0.0), (Slot::Rough, 0.0), (Slot::ColorR, 0.5), (Slot::ColorG, 0.5), (Slot::ColorB, 0.5)];
    item(shapes::plane(400.0, 400.0), material(&matte, |_| {}), 1)
}

/// Looks straight down at the floor from `y` cm above it.
fn from_above(y: f32, focal: f32) -> Camera {
    let eye = Xf::look_at(v3(0.0, y, 0.0), V3::ZERO, V3::Z);
    Camera { xf: [eye; 2], focal, fstop: 64.0, focus: [y; 2], ..Camera::default() }
}

/// The sky and a brighter lamp shine past the edges of a lamp close above the
/// floor, but not through it.
#[test]
fn lamps_hide_what_is_behind_them() {
    const HALF: f32 = 12.0;
    let mut scene = Scene { items: vec![floor()], env: Env::Uniform(V3::splat(1000.0)), camera: from_above(60.0, 800.0), ..Scene::default() };
    for (i, (y, nits)) in [(10.0, 100.0), (30.0, 5000.0)].into_iter().enumerate() {
        let shape = LightShape::Rect { c: v3(0.0, y, 0.0), u: v3(HALF, 0.0, 0.0), v: v3(0.0, 0.0, HALF) };
        let mut body = shapes::plane(2.0 * HALF, 2.0 * HALF);
        body.transform(&Xf::translate(v3(0.0, y, 0.0)));
        scene.lights.push(Light::new(shape, V3::splat(nits)));
        scene.items.push(Item { light: Some(i as u32), off_camera: true, ..item(body, Arc::new(Material::default()), 2 + i as u64) });
    }
    // Share of what a point below its middle sees that the lower lamp takes up.
    let k = 1.2f32 / 2.44f32.sqrt();
    let share = 4.0 * k * k.atan() / std::f32::consts::PI;
    let whole = 0.5 * (1000.0 * (1.0 - share) + 100.0 * share);
    for exact in [true, false] {
        let set = Settings { w: 16, h: 16, spp: 256, exact, ..Settings::default() };
        let light = render(&scene, &mut ShotCache::default(), &set).beauty();
        let mean = light.iter().map(|p| p.x).sum::<f32>() / light.len() as f32;
        assert!((mean / whole - 1.0).abs() < 0.02, "{mean} instead of {whole}, exact {exact}");
    }
}

/// Points that stand for the picture lie on what it shows, not on what the
/// camera looks through.
#[test]
fn the_view_goes_on_behind_what_is_off_camera() {
    let mut lid = floor();
    lid.xf = [Xf::translate(v3(0.0, 20.0, 0.0)); 2];
    let scene = Scene { items: vec![floor(), Item { off_camera: true, ..lid }], camera: from_above(60.0, 50.0), ..Scene::default() };
    let set = Settings { w: 32, h: 18, ..Settings::default() };
    let mut cache = ShotCache::default();
    let r = Prepared::new(&scene, &mut cache, &set);
    let points = r.view.surfaces(&r.matter, 100);
    assert!(points.len() == 100 && points.iter().all(|(p, n)| p.y.abs() < 0.1 && n.y > 0.99), "{:?}", points[0]);
}

/// What a pane mirrors is there in every pixel, and as bright as it should be,
/// though it is little beside what goes through.
#[test]
fn glass_shows_what_is_on_both_sides_of_it() {
    let glass = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| m.interior = Some(Medium::VACUUM));
    let black = [(Slot::Spec, 0.0), (Slot::Rough, 1.0), (Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0)];
    let mut pane = item(shapes::rounded_box(v3(60.0, 1.0, 60.0), 0.1, 2), glass, 2);
    pane.xf = [Xf::translate(v3(0.0, 20.0, 0.0)); 2];
    let board = item(shapes::plane(400.0, 400.0), material(&black, |_| {}), 1);
    let scene = Scene { items: vec![board, pane], env: Env::Uniform(V3::splat(1000.0)), camera: from_above(60.0, 400.0), ..Scene::default() };
    let face = (0.5f32 / 2.5).powi(2);
    let whole = 1000.0 * 2.0 * face / (1.0 + face);
    let light = |spp: u32| -> Vec<f32> {
        let set = Settings { w: 32, h: 32, spp, caustics: 0.0, ..Settings::default() };
        render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.x / whole).collect()
    };
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    let all = mean(&light(256));
    assert!((all - 1.0).abs() < 0.02, "{all} of what there should be");
    // By chance alone one sample in thirteen would bring it.
    let noise = mean(&light(4).iter().map(|p| (p - 1.0).powi(2)).collect::<Vec<_>>()).sqrt();
    assert!(noise < 0.7, "noise of {noise}");
}
