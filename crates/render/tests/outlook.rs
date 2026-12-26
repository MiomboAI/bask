//! Paths ask for the lights that they can see.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::frame::Part;
use em_render::{render, Settings, ShotCache};
use em_scene::*;

const SIDE: usize = 48;

/// Mean light on a floor and the noise of a path there, as a share of it. A
/// wall divides the floor: on the side in the picture a lamp stands, on the
/// other side one that is a hundred times stronger. Leaves float above the
/// floor if light goes `through` it.
fn floor(exact: bool, through: bool) -> (f32, f32) {
    let gray = [(Slot::ColorR, 0.5), (Slot::ColorG, 0.5), (Slot::ColorB, 0.5), (Slot::Spec, 0.0)];
    let plain = material(&gray, |_| {});
    let leaf = material(&[&gray[..], &[(Slot::Through, 0.5)]].concat(), |m| m.thin = true);
    let mut wall = shapes::rounded_box(v3(1.0, 200.0, 400.0), 0.0, 0);
    wall.transform(&Xf::translate(v3(40.0, 0.0, 0.0)));
    let mut sheet = shapes::plane(400.0, 400.0);
    sheet.transform(&Xf::translate(v3(-160.0, 20.0, 0.0)));
    let mut items = vec![item(shapes::plane(800.0, 800.0), plain.clone(), 1), item(wall, plain, 2)];
    if through {
        items.push(item(sheet, leaf, 3));
    }
    let lamp = |x: f32, nits: f32| Light::new(LightShape::Sphere { c: v3(x, 60.0, 0.0), r: 2.0 }, V3::splat(nits));
    let scene = Scene {
        items,
        lights: vec![lamp(-60.0, 1e4), lamp(100.0, 1e6)],
        camera: Camera { xf: [Xf::look_at(v3(-40.0, 150.0, 1.0), v3(-40.0, 0.0, 0.0), V3::Y); 2], focal: 50.0, fstop: 64.0, focus: [150.0; 2], ..Camera::default() },
        ..Scene::default()
    };
    // Light that comes from the lamps on the first way.
    let set = Settings { w: SIDE, h: SIDE, spp: 16, bounces: 1, exact, ..Settings::default() };
    let f = render(&scene, &mut ShotCache::default(), &set);
    let body = &f.light[Part::Body as usize];
    let n = (SIDE * SIDE) as f32;
    let mean = body.mean.iter().map(|l| l.x).sum::<f32>() / n;
    // The floor is lit evenly, so what neighbours differ by is chance.
    let chance = |i: usize| (body.mean[i].x - body.mean[i + 1].x).powi(2) / (1.0 / body.count[i] as f32 + 1.0 / body.count[i + 1] as f32);
    let var = (0..SIDE * SIDE).filter(|i| i % SIDE + 1 < SIDE).map(chance).sum::<f32>() / n;
    (mean, var.sqrt() / mean)
}

/// A wall hides the stronger one of two lamps. Whoever does not know that asks
/// for it all the time and finds as much light, but with several times the
/// noise. So too where light may come from both sides of a leaf.
#[test]
fn nobody_asks_for_lamps_behind_a_wall() {
    for through in [false, true] {
        let ((truth, chance), (mean, noise)) = (floor(true, through), floor(false, through));
        assert!((mean / truth - 1.0).abs() < 0.02, "through {through}: {mean} instead of {truth}");
        assert!(noise < 0.4 * chance, "through {through}: noise of {noise}, not much less than {chance}");
    }
}
