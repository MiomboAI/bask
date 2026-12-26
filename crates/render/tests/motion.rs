//! Motion blur does not depend on how a motion is expressed.

use em_base::{v3, Xf, V3};
use em_geo::{shapes, Mesh, Shape};
use em_render::{render, Settings, ShotCache};
use em_scene::{Camera, Env, Item, Material, Scene};
use std::sync::Arc;

fn picture(mesh: Mesh, close: Xf) -> Vec<V3> {
    let item = Item {
        shape: Arc::new(Shape::new(mesh)),
        xf: [Xf::ID, close],
        materials: vec![Arc::new(Material::default())],
        id: 1,
        light: None,
        no_shadow: false,
        off_camera: false,
    };
    let eye = v3(0.0, 0.0, 20.0);
    let scene = Scene {
        items: vec![item],
        env: Env::Uniform(V3::ONE),
        camera: Camera { xf: [Xf::look_at(eye, V3::ZERO, V3::Y); 2], focus: [20.0; 2], ..Camera::default() },
        ..Scene::default()
    };
    // As many paths everywhere: what is more work gets fewer, and other noise.
    let set = Settings { w: 48, h: 32, spp: 16, exact: true, ..Settings::default() };
    render(&scene, &mut ShotCache::default(), &set).beauty()
}

#[test]
fn deforming_by_a_shift_equals_moving_the_object() {
    let ball = shapes::sphere(3.0, 32);
    let shift = v3(4.0, 1.0, 0.0);
    let moved = picture(ball.clone(), Xf::translate(shift));
    let deformed = picture(Mesh { motion: vec![shift; ball.p.len()], ..ball.clone() }, Xf::ID);
    let still = picture(ball, Xf::ID);
    let apart = |a: &[V3], b: &[V3]| a.iter().zip(b).map(|(a, b)| (*a - *b).len()).sum::<f32>() / a.len() as f32;
    assert!(apart(&moved, &deformed) < 0.003, "{}", apart(&moved, &deformed));
    assert!(apart(&moved, &still) > 0.05, "nothing moved");
}
