//! Renderer smoke test: one of everything on a table, no language involved.
//!
//!   cargo run --release -p em-render --example probe -- OUT.png [spp] [width]

use em_base::{color, img, v3, Xf, V3};
use em_field::Graph;
use em_geo::{shapes, Shape};
use em_render::{render, Settings, ShotCache};
use em_scene::*;
use std::sync::Arc;

fn mat(set: &[(Slot, f32)], f: impl FnOnce(&mut Material)) -> Arc<Material> {
    let mut g = Graph::new();
    let outs: Vec<_> = set.iter().map(|&(_, v)| g.k(v)).collect();
    let mut m = Material { program: g.compile(&outs), slots: set.iter().map(|s| s.0).collect(), ..Material::default() };
    f(&mut m);
    Arc::new(m)
}

fn rgb(c: V3) -> [(Slot, f32); 3] {
    [(Slot::ColorR, c.x), (Slot::ColorG, c.y), (Slot::ColorB, c.z)]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("probe.png".into());
    let spp = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(32);
    let w = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(640);

    let ball = Arc::new(Shape::new(shapes::sphere(5.0, 128)));
    let floor = Arc::new(Shape::new(shapes::plane(400.0, 400.0)));
    let cube = Arc::new(Shape::new(shapes::rounded_box(v3(8.0, 8.0, 8.0), 0.4, 4)));
    let with = |c: V3, extra: &[(Slot, f32)]| [&rgb(c)[..], extra].concat();
    let mats = [
        mat(&with(V3::ONE, &[(Slot::Rough, 0.0), (Slot::Clear, 1.0)]), |m| {
            m.interior = Some(Medium::VACUUM);
        }),
        mat(&with(v3(1.0, 0.78, 0.34), &[(Slot::Rough, 0.25), (Slot::Metal, 1.0)]), |_| {}),
        mat(&with(v3(0.7, 0.08, 0.05), &[(Slot::Rough, 0.4), (Slot::Coat, 1.0), (Slot::CoatRough, 0.03)]), |_| {}),
        mat(&with(v3(0.9, 0.75, 0.6), &[(Slot::Rough, 0.4), (Slot::Sss, 1.0)]), |m| m.sss_radius = v3(1.0, 0.4, 0.2)),
    ];
    let mut items: Vec<Item> = mats
        .iter()
        .enumerate()
        .map(|(i, m)| Item {
            shape: if i == 3 { cube.clone() } else { ball.clone() },
            xf: [Xf::translate(v3(i as f32 * 12.0 - 18.0, if i == 3 { 0.0 } else { 5.0 }, 0.0)); 2],
            materials: vec![m.clone()],
            id: i as u64 + 1,
            light: None,
            no_shadow: false,
            off_camera: false,
        })
        .collect();
    items.push(Item {
        shape: floor,
        xf: [Xf::ID; 2],
        materials: vec![mat(&with(V3::splat(0.35), &[(Slot::Rough, 0.6)]), |_| {})],
        id: 99,
        light: None,
        no_shadow: false,
        off_camera: false,
    });
    let eye = v3(10.0, 22.0, 60.0);
    let scene = Scene {
        items,
        env: Env::Sky(Sky { sun: v3(-0.6, 0.35, 0.5).norm(), haze: 1.5, overcast: 0.0, ground: V3::splat(0.2) }),
        camera: Camera {
            xf: [Xf::look_at(eye, v3(0.0, 4.0, 0.0), V3::Y); 2],
            focal: 50.0,
            fstop: 4.0,
            focus: [60.0; 2],
            ..Camera::default()
        },
        ..Scene::default()
    };
    let set = Settings { w, h: w * 9 / 16, spp, ..Settings::default() };
    let t = std::time::Instant::now();
    let f = render(&scene, &mut ShotCache::default(), &set);
    eprintln!("{}x{} {} spp in {:.2?}", set.w, set.h, spp, t.elapsed());
    let px = f.beauty();
    let mean = (px.iter().map(|c| (c.luma() + 1e-3).ln()).sum::<f32>() / px.len() as f32).exp();
    let bytes: Vec<u8> = px
        .iter()
        .flat_map(|c| {
            let c = *c * (0.18 / mean);
            c.map(|v| color::linear_to_srgb(v / (1.0 + v))).to_array().map(|v| (v * 255.0) as u8)
        })
        .collect();
    img::write_png(&mut std::fs::File::create(out).unwrap(), set.w, set.h, &bytes).unwrap();
}
