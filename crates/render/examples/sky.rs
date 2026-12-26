//! A sky by itself, for work on clouds: no scene, no paths.
//!
//!   cargo run --release -p em-render --example sky -- OUT.png UP AROUND CUMULUS BROKEN CIRRUS [LENS [TIP [WIDTH]]]
//!
//! The sun stands UP degrees high and AROUND degrees to the right of the view.

use em_base::{img, par, v3, V3};
use em_render::sky::Dome;
use em_scene::Sky;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let num = |i: usize, d: f32| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
    let (up, around) = (num(2, 8.0).to_radians(), num(3, -90.0).to_radians());
    let sun = v3(up.cos() * around.sin(), up.sin(), -up.cos() * around.cos());
    let dome = Dome::new(&Sky { sun, cumulus: num(4, 0.4), broken: num(5, 0.0), cirrus: num(6, 0.35), ..Sky::default() });
    let (tan, tip, w) = (18.0 / num(7, 35.0), num(8, 8.0).to_radians(), num(9, 960.0) as usize);
    let h = w * 9 / 16;
    let rows = par::map(h, |j| {
        let at = |i: usize| {
            let (x, y) = ((i as f32 + 0.5) / w as f32 * 2.0 - 1.0, (h as f32 * 0.5 - j as f32 - 0.5) / w as f32 * 2.0);
            let d = v3(x * tan, y * tan * tip.cos() + tip.sin(), y * tan * tip.sin() - tip.cos()).norm();
            dome.radiance(d, 2.0 * tan / w as f32, V3::ZERO)
        };
        (0..w).map(at).collect::<Vec<V3>>()
    });
    let mut all: Vec<f32> = rows.concat().iter().map(|c| c.luma()).collect();
    all.sort_by(f32::total_cmp);
    let white = all[all.len() * 995 / 1000];
    let shown = |v: f32| ((v / white * 1.05).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
    let rgb: Vec<u8> = rows.concat().iter().flat_map(|c| [shown(c.x), shown(c.y), shown(c.z)]).collect();
    let out = std::fs::File::create(args.get(1).map_or("sky.png", |s| s)).expect("a file to write to");
    img::write_png(&mut std::io::BufWriter::new(out), w, h, &rgb).expect("written");
}
