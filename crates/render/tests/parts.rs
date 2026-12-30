//! What the body of a thing sends on is told apart from what its gloss does.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Part, Settings, ShotCache};
use em_scene::*;

/// Paint of a strong colour sends back next to nothing of some of the light, and its gloss
/// takes no notice of that. Whoever asks the paint for the colour of the light must not be
/// told of the gloss instead.
#[test]
fn strong_colours_tell_the_colour_of_the_light() {
    const W: usize = 48;
    let set = [(Slot::ColorR, 0.6), (Slot::ColorG, 0.02), (Slot::ColorB, 0.02), (Slot::Spec, 1.0), (Slot::Rough, 0.6)];
    let ball = item(shapes::sphere(8.0, 48), material(&set, |_| {}), 1);
    let camera = Camera { xf: [Xf::look_at(v3(0.0, 0.0, 60.0), V3::ZERO, V3::Y); 2], focus: [60.0; 2], fstop: 64.0, ..Camera::default() };
    let white = v3(80.0, 60.0, 50.0);
    let scene = Scene { items: vec![ball], env: Env::Uniform(white), camera, ..Scene::default() };
    let f = render(&scene, &mut ShotCache::default(), &Settings { w: W, h: W, ..Settings::default() }.with_paths(64.0));
    let on_it = |i: &usize| f.item[*i] == 0;
    let sum = |of: &dyn Fn(usize) -> V3| (0..W * W).filter(on_it).fold(V3::ZERO, |s, i| s + of(i));
    let light = sum(&|i| f.light(Part::Body, i)) / sum(&|i| f.guides.body[i]) / white;
    let gloss = sum(&|i| f.light(Part::Gloss, i)) / white;
    println!("{light:.3?} {gloss:.3?}");
    assert!((light / light.x - V3::ONE).max_comp().abs() < 0.03, "{light:?} of the light");
    assert!((gloss / gloss.x - V3::ONE).max_comp().abs() < 0.03, "{gloss:?} off its gloss");
}
