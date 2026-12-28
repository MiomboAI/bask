//! What rushes by is taken by itself, and together with the rest it is the
//! picture that it would have been in one piece.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Frame, Settings, ShotCache};
use em_scene::{Camera, Env, Item, Scene, Slot};

const W: usize = 96;
const H: usize = 64;

fn paint(c: V3) -> std::sync::Arc<em_scene::Material> {
    material(&[(Slot::ColorR, c.x), (Slot::ColorG, c.y), (Slot::ColorB, c.z), (Slot::Spec, 0.0)], |_| {})
}

/// A wall, a post before it, and what flies between the two from the left to
/// the right, below a sky of even light.
fn scene(flies: Option<Item>) -> Scene {
    let wall = Item { xf: [Xf::translate(v3(0.0, -20.0, -8.0)); 2], ..item(shapes::rounded_box(v3(60.0, 40.0, 1.0), 0.0, 1), paint(v3(0.1, 0.3, 0.6)), 1) };
    let post = Item { xf: [Xf::translate(v3(2.0, -20.0, 5.0)); 2], ..item(shapes::rounded_box(v3(1.0, 40.0, 1.0), 0.0, 1), paint(v3(0.2, 0.7, 0.2)), 2) };
    let eye = v3(0.0, 0.0, 40.0);
    Scene {
        items: [wall, post].into_iter().chain(flies).collect(),
        env: Env::Uniform(V3::ONE),
        camera: Camera { xf: [Xf::look_at(eye, V3::ZERO, V3::Y); 2], focus: [40.0; 2], ..Camera::default() },
        ..Scene::default()
    }
}

fn ball() -> Item {
    Item { xf: [-5.0, 5.0].map(|x| Xf::translate(v3(x, 1.0, 0.0))), ..item(shapes::sphere(2.5, 32), paint(v3(0.8, 0.6, 0.1)), 3) }
}

fn picture(scene: &Scene, spp: u32, exact: bool) -> Frame {
    render(scene, &mut ShotCache::default(), &Settings { w: W, h: H, spp, exact, ..Settings::default() })
}

/// The mean of several.
fn several(scene: &Scene) -> Vec<V3> {
    const N: u32 = 24;
    let one = |seed| render(scene, &mut ShotCache::default(), &Settings { w: W, h: H, spp: 16, seed, ..Settings::default() }).beauty();
    let add = |a: Vec<V3>, b: Vec<V3>| a.iter().zip(&b).map(|(a, b)| *a + *b).collect();
    (0..N).map(one).reduce(add).unwrap().iter().map(|c| *c * (1.0 / N as f32)).collect()
}

/// Means over squares of eight pixels.
fn coarse(p: &[V3]) -> Vec<V3> {
    let mean = |k: usize| (0..64).map(|i| p[(k / (W / 8) * 8 + i / 8) * W + k % (W / 8) * 8 + i % 8]).fold(V3::ZERO, |a, b| a + b) * (1.0 / 64.0);
    (0..W * H / 64).map(mean).collect()
}

fn farthest(a: &[V3], b: &[V3]) -> f32 {
    coarse(a).iter().zip(coarse(b)).map(|(a, b)| (*a - b).len()).fold(0.0, f32::max)
}

#[test]
fn both_together_are_the_whole_picture() {
    let scene = scene(Some(ball()));
    let whole = picture(&scene, 256, true);
    assert!(whole.rush.is_empty() && !picture(&scene, 1, false).rush.is_empty());
    // What lies behind is darkest while the ball hides it, which two pictures
    // cannot know: that alone makes 0.008.
    let off = farthest(&several(&scene), &whole.beauty());
    assert!(off < 0.012, "a part of the picture is off by {off}");
    let gone = farthest(&picture(&self::scene(None), 64, false).beauty(), &whole.beauty());
    assert!(gone > 0.2, "without the ball it is off by {gone} only");
}

/// Whoever wants a clean picture gets clean streaks, too: how much of a pixel
/// the ball covers is as well known as anything else.
#[test]
fn more_paths_make_streaks_smoother() {
    let scene = scene(Some(ball()));
    let met = |spp: u32| -> Vec<f32> { picture(&scene, spp, false).rush[0].told.iter().map(|t| t.met).collect() };
    let whole = met(4096);
    let [rough, fine] = [1, 256].map(|spp| (met(spp).iter().zip(&whole).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / whole.len() as f32).sqrt());
    assert!(rough < 0.02 && fine < 0.4 * rough, "off by {fine} with many paths, by {rough} with few");
}

/// Something that gets only a few pixels far has an outline as smooth as one
/// that flies across.
#[test]
fn a_short_streak_gets_as_many_looks_as_a_long_one() {
    let most = |by: f32| {
        let flies = Item { xf: [-by, by].map(|x| Xf::translate(v3(x, 1.0, 0.0)) * Xf::scale(V3::splat(0.2))), ..ball() };
        let cut = &picture(&scene(Some(flies)), 1, false).rush[0];
        cut.told.iter().map(|t| t.looks.round()).fold(0.0, f32::max)
    };
    let [short, long] = [1.2, 5.0].map(most);
    assert_eq!(short, long);
}

/// The picture itself shows what lies behind, as if nothing had come by.
#[test]
fn what_lies_behind_is_seen_in_full() {
    let f = picture(&scene(Some(ball())), 4, false);
    let seen: Vec<u32> = (0..W * H).map(|i| f.item[i]).filter(|i| *i != u32::MAX).collect();
    assert!(!seen.contains(&2), "the ball is in the picture");
    let count = |k: u32| seen.iter().filter(|i| **i == k).count();
    assert!(count(0) > W * H / 2 && count(1) > H, "wall {}, post {}", count(0), count(1));
}

/// A leaf is where its picture has a leaf, not where it is cut out.
#[test]
fn where_a_leaf_is_cut_out_there_is_nothing() {
    let glass = material(&[(Slot::Opacity, 0.0)], |_| {});
    let sheet = Item { materials: vec![glass], ..ball() };
    let (with, without) = (picture(&scene(Some(sheet)), 16, false), picture(&scene(None), 16, false));
    assert_eq!(with.rush.len(), 1);
    assert!(with.rush[0].told.iter().all(|t| t.met == 0.0), "it is told of as if it were there");
    let off = farthest(&with.beauty(), &without.beauty());
    assert!(off < 0.02, "the picture is off by {off}");
}
