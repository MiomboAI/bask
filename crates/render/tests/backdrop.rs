//! Scenery reduced to a picture lights a subject like the scenery itself.

use em_base::{v3, Xf, V3};
use em_geo::{shapes, Shape};
use em_render::{render, Settings, ShotCache};
use em_scene::{Backdrop, Camera, Env, Item, Light, LightShape, Material, Scene, Sky};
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

/// A room 4 m wide, open to the outside through a window on the left.
fn room(env: Env) -> Scene {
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
        lights: vec![Light::new(window, V3::ONE)],
        env,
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
    // Few paths reach the patch of sun on the floor: with 256 samples the mean
    // still wanders by a tenth.
    let set = Settings { w: 32, h: 20, spp: 1536, exact: true, ..Settings::default() };
    let f = render(&scene, &mut ShotCache::default(), &set);
    let mut sum = [(0.0, 0.0f32); 3];
    // The ball is a disc 5.6 pixels in radius. Its outline is left out, where
    // a pixel shows some of both.
    for (i, c) in f.beauty().iter().enumerate() {
        let (x, y) = ((i % f.w) as f32 - 15.5, (i / f.w) as f32 - 9.5);
        let k = match x.hypot(y) {
            r if r < 4.5 => (x > 0.0) as usize,
            r if r > 7.0 => 2,
            _ => continue,
        };
        sum[k].0 += c.luma();
        sum[k].1 += 1.0;
    }
    sum.map(|(l, n)| l / n.max(1.0))
}

/// The room itself and the picture of it must light the ball alike.
fn compare(env: Env) -> [f32; 3] {
    let real = measure(room(env.clone()));
    let backdrop = Backdrop { scene: room(env), center: V3::ZERO, width: 256 };
    let baked = measure(Scene { env: Env::Backdrop(Arc::new(backdrop)), ..Scene::default() });
    for (r, b) in real.iter().zip(baked) {
        assert!((b / r - 1.0).abs() < 0.05, "real {real:?}, baked {baked:?}");
    }
    real
}

#[test]
fn a_backdrop_lights_the_subject_like_the_room_it_shows() {
    let sky = v3(800.0, 1000.0, 1300.0);
    let real = compare(Env::Uniform(sky));
    assert!(real[0] > 2.0 * real[1], "the window should light one side: {real:?}");
    assert!(real[2] < 0.1 * sky.luma(), "the room is not closed: {real:?}");
}

/// Sun falls through the window onto the floor and nowhere else.
#[test]
fn sunshine_stays_where_it_falls() {
    let env = Env::Sky(Sky { sun: v3(-0.6, 0.75, 0.28).norm(), ..Sky::default() });
    compare(env.clone());

    // Looking for the sun from the shade shows the wall that is in the way.
    let eye = v3(15.0, -15.0, 10.0);
    let Env::Sky(sky) = &env else { unreachable!() };
    let backdrop = Backdrop { scene: room(env.clone()), center: V3::ZERO, width: 256 };
    let scene = Scene {
        items: vec![item(shapes::sphere(10.0, 48), eye - V3::Y * 30.0)],
        camera: Camera { xf: [Xf::look_at(eye, eye + sky.sun * 100.0, V3::Z); 2], ..Camera::default() },
        env: Env::Backdrop(Arc::new(backdrop)),
        ..Scene::default()
    };
    let f = render(&scene, &mut ShotCache::default(), &Settings { w: 32, h: 20, spp: 64, ..Settings::default() });
    let light: Vec<f32> = f.beauty().iter().map(|c| c.luma()).collect();
    let mean = light.iter().sum::<f32>() / light.len() as f32;
    // The picture has few paths per texel, so some stand out; the sun itself
    // would be a million times brighter.
    assert!(light.iter().all(|&l| l < 50.0 * mean), "the sun shines through the wall: mean {mean}");
}

/// Out of doors the sun stands in the picture as well.
#[test]
fn the_sun_shines_once() {
    let ground = item(shapes::rounded_box(v3(4000.0, 10.0, 4000.0), 0.0, 1), v3(0.0, -160.0, 0.0));
    let env = Env::Sky(Sky { sun: v3(-0.6, 0.63, 0.5).norm(), ..Sky::default() });
    let yard = Scene { items: vec![ground], env, ..Scene::default() };
    let real = measure(yard.clone());
    let backdrop = Backdrop { scene: yard, center: V3::ZERO, width: 256 };
    let baked = measure(Scene { env: Env::Backdrop(Arc::new(backdrop)), ..Scene::default() });
    for (r, b) in real.iter().zip(baked) {
        assert!((b / r - 1.0).abs() < 0.05, "real {real:?}, baked {baked:?}");
    }
}
