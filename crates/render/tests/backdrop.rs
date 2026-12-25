//! Scenery reduced to a picture lights a subject like the scenery itself.

use em_base::{v3, Xf, V3};
use em_geo::{shapes, Shape};
use em_render::{render, Settings, ShotCache};
use em_scene::{Backdrop, Camera, Env, Item, Light, LightShape, Material, Scene};
use std::sync::Arc;

fn item(shape: em_geo::Mesh, at: V3) -> Item {
    Item {
        shape: Arc::new(Shape::new(shape)),
        xf: [Xf::translate(at); 2],
        materials: vec![Arc::new(Material::default())],
        id: 1,
        light: None,
        no_shadow: false,
        off_camera: false,
    }
}

/// A room 4 m wide, open to a bright sky through a window on the left.
fn room() -> Scene {
    // Boxes are made standing on y = 0; `at` is the middle of the wall.
    let wall = |x: f32, y: f32, z: f32, at: V3| {
        item(shapes::rounded_box(v3(x, y, z), 0.0, 1), at - V3::Y * (y * 0.5))
    };
    let window = LightShape::Portal { c: v3(-205.0, 20.0, 0.0), u: v3(0.0, 0.0, -60.0), v: v3(0.0, 60.0, 0.0) };
    Scene {
        items: vec![
            wall(420.0, 10.0, 420.0, v3(0.0, -205.0, 0.0)),
            wall(420.0, 10.0, 420.0, v3(0.0, 205.0, 0.0)),
            wall(420.0, 420.0, 10.0, v3(0.0, 0.0, -205.0)),
            wall(420.0, 420.0, 10.0, v3(0.0, 0.0, 205.0)),
            wall(10.0, 420.0, 420.0, v3(205.0, 0.0, 0.0)),
            wall(10.0, 160.0, 420.0, v3(-205.0, -120.0, 0.0)),
            wall(10.0, 120.0, 420.0, v3(-205.0, 140.0, 0.0)),
            wall(10.0, 120.0, 140.0, v3(-205.0, 20.0, -130.0)),
            wall(10.0, 120.0, 140.0, v3(-205.0, 20.0, 130.0)),
        ],
        lights: vec![Light { shape: window, emit: V3::ONE, focus: 0.0 }],
        env: Env::Uniform(v3(800.0, 1000.0, 1300.0)),
        ..Scene::default()
    }
}

/// Mean light on the left and the right half of a ball 25 cm off the centre
/// of the room, and on the wall behind it.
fn measure(mut scene: Scene) -> [f32; 3] {
    let at = v3(15.0, -15.0, 10.0);
    scene.items.push(item(shapes::sphere(10.0, 48), at));
    let eye = at + v3(0.0, 0.0, 80.0);
    scene.camera = Camera { xf: [Xf::look_at(eye, at, V3::Y); 2], focus: [80.0; 2], ..Camera::default() };
    let set = Settings { w: 32, h: 20, spp: 256, ..Settings::default() };
    let f = render(&scene, &mut ShotCache::default(), &set);
    let mut sum = [(0.0, 0.0f32); 3];
    for (i, c) in f.beauty().iter().enumerate() {
        let near = f.guides.depth[i].exp2() < 100.0;
        let k = if !near { 2 } else { (i % f.w >= f.w / 2) as usize };
        sum[k].0 += c.luma();
        sum[k].1 += 1.0;
    }
    sum.map(|(l, n)| l / n.max(1.0))
}

#[test]
fn a_backdrop_lights_the_subject_like_the_room_it_shows() {
    let real = measure(room());
    let backdrop = Backdrop { scene: room(), center: V3::ZERO, width: 256 };
    let baked = measure(Scene { env: Env::Backdrop(Arc::new(backdrop)), ..Scene::default() });
    for (r, b) in real.iter().zip(baked) {
        assert!((b / r - 1.0).abs() < 0.06, "real {real:?}, baked {baked:?}");
    }
    assert!(real[0] > 2.0 * real[1], "the window should light one side: {real:?}");
    assert!(real[2] < real[0], "the room is not closed: {real:?}");
}
