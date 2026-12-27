//! Squares of pixels that share their paths show what a picture shows in which
//! every pixel has its own.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Frame, Settings, ShotCache};
use em_scene::*;

const W: usize = 96;
const H: usize = 64;

/// Blocks on a floor under an even sky, with a lamp among them.
fn blocks(per_pixel: f32) -> Frame {
    let block = |at: V3, size: V3, rgb: V3, id: u64| {
        let mut mesh = shapes::rounded_box(size, 0.0, 0);
        mesh.transform(&Xf::translate(at));
        let set = [(Slot::ColorR, rgb.x), (Slot::ColorG, rgb.y), (Slot::ColorB, rgb.z), (Slot::Spec, 1.0), (Slot::Rough, 0.5)];
        item(mesh, material(&set, |_| {}), id)
    };
    let mut items = vec![block(v3(0.0, -2.0, 0.0), v3(300.0, 2.0, 300.0), v3(0.5, 0.45, 0.4), 1)];
    items.extend((0..5).map(|k| {
        let (k, color) = (k as f32, [v3(0.7, 0.1, 0.1), v3(0.1, 0.5, 0.2)][k % 2]);
        block(v3(k * 9.0 - 18.0, 0.0, -k * 4.0), v3(6.0, 8.0 + 2.0 * k, 6.0), color, 2 + k as u64)
    }));
    let bulb = Light::new(LightShape::Sphere { c: v3(-10.0, 22.0, 14.0), r: 2.0 }, V3::splat(4e3));
    let camera = Camera { xf: [Xf::look_at(v3(0.0, 26.0, 60.0), v3(0.0, 4.0, 0.0), V3::Y); 2], focus: [60.0; 2], fstop: 64.0, ..Camera::default() };
    let scene = Scene { items, lights: vec![bulb], env: Env::Uniform(V3::splat(60.0)), camera, ..Scene::default() };
    render(&scene, &mut ShotCache::default(), &Settings { w: W, h: H, seed: 3, ..Settings::default() }.with_paths(per_pixel))
}

/// Mean brightness of squares of 16 pixels.
fn patches(f: &Frame) -> Vec<f32> {
    let mut sum = vec![0.0; W * H / 256];
    (0..W * H).for_each(|i| sum[i / W / 16 * (W / 16) + i % W / 16] += f.radiance(i).luma() / 256.0);
    sum
}

#[test]
fn shared_paths_show_the_same_picture() {
    let whole = blocks(32.0);
    for (per_pixel, most) in [(0.25, 0.08), (0.5, 0.06), (0.75, 0.05)] {
        let f = blocks(per_pixel);
        assert_eq!((whole.squares.side, f.squares.side), (1, 2));
        // Everything is looked at twice, and every square has a path.
        let [air, body] = [&f.air.light.count, &f.lit[0].light.count];
        assert!(air.iter().all(|n| *n >= 2), "{per_pixel}: some pixels are not looked at twice");
        let mut paths = vec![0; W * H / 4];
        body.iter().enumerate().for_each(|(i, n)| paths[i / W / 2 * (W / 2) + i % W / 2] += n);
        assert!(paths.iter().all(|n| *n > 0), "{per_pixel}: squares without a path");
        let each = paths.iter().sum::<u32>() as f32 / (W * H) as f32;
        assert!((0.7..1.3).contains(&(each / per_pixel)), "{each} paths per pixel instead of {per_pixel}");
        // What a pixel shows does not depend on which of them brought light.
        let same = (0..W * H).filter(|i| f.item[*i] == whole.item[*i]).count();
        assert!(same > W * H * 95 / 100, "{per_pixel}: only {same} pixels show what they should");
        let off = patches(&f).iter().zip(patches(&whole)).map(|(a, b)| (a / b - 1.0).powi(2)).sum::<f32>();
        let off = (off / (W * H / 256) as f32).sqrt();
        assert!(off < most, "{per_pixel}: patches are off by {off}");
    }
}
