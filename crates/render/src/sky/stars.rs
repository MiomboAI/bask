//! The night sky behind everything: stars with the brightness and colour
//! statistics of the real ones, the band of the Milky Way and airglow.

use super::canvas::{Layer, Paint, Tile, SIDE};
use crate::env::dir_to_uv;
use em_base::hash::Rng;
use em_base::{color, v3, Fx8, V3, V3x8};
use em_field::noise;

/// Stars down to magnitude 6.5, as the eye sees them, over the whole sphere.
const COUNT: usize = 9000;
/// Illuminance of a star of magnitude 0, lux.
const MAGNITUDE_0: f32 = 2.54e-6;
/// Luminance of the moonless sky itself, cd/m^2.
const AIRGLOW: V3 = v3(3.6e-4, 3.8e-4, 4.4e-4);
/// Pole of the galactic plane as it stands over the scene.
const POLE: V3 = v3(0.72, 0.35, 0.6);

pub struct Stars {
    /// Position on the dome as map coordinates, and illuminance.
    list: Vec<(f32, f32, V3)>,
}

impl Stars {
    pub fn new() -> Stars {
        let mut r = Rng::new(0x57a2);
        let star = |_| {
            let (y, a) = (r.range(-1.0, 1.0), r.range(0.0, std::f32::consts::TAU));
            let h = (1.0 - y * y).sqrt();
            let magnitude = 6.5 + r.f().max(1e-5).log10() / 0.51;
            let kelvin = 3200.0 + 9000.0 * r.f() * r.f();
            let (u, v) = dir_to_uv(v3(h * a.cos(), y, h * a.sin()));
            let c = color::blackbody(kelvin);
            (u, v, c / c.luma() * (MAGNITUDE_0 * 10f32.powf(-0.4 * magnitude)))
        };
        Stars { list: (0..COUNT).map(star).filter(|s| s.1 < 0.5).collect() }
    }
}

fn glow(d: V3x8, step: f32) -> V3x8 {
    let b = d.dot(V3x8::splat(POLE.norm()));
    let n = noise::fbm::<false>(d * 3.0, Fx8::splat(step * 3.0), 7, 0.6).v;
    let band = (b * b * -28.0).exp() * (n * 0.9 + 0.75).max(Fx8::zero());
    // Dust lanes run along the middle of the band.
    let dust = noise::fbm::<false>(d * 5.0 + 9.0, Fx8::splat(step * 5.0), 6, 0.62).v;
    let dust = (dust * 1.6 + 0.35).saturate() * (b * b * -160.0).exp();
    let band = band * (Fx8::one() - dust * 0.75);
    // Looking low means looking through more of the glowing layer.
    let slant = (d.y.max(Fx8::splat(0.12))).recip().min(Fx8::splat(3.0));
    V3x8::splat(v3(1.05, 1.0, 0.95)) * (band * 1.3e-3) + V3x8::splat(AIRGLOW) * slant
}

impl Paint for Stars {
    fn paint(&self, tile: &Tile) -> Vec<Layer> {
        let dirs = tile.directions();
        let mut out = Vec::with_capacity(dirs.len());
        for c in dirs.chunks(8) {
            let light = glow(V3x8::from_lanes(|i| c[i.min(c.len() - 1)]), tile.step()).to_lanes();
            out.extend((0..c.len()).map(|i| Layer { light: light[i], pass: 1.0 }));
        }
        for &(u, v, lux) in &self.list {
            let x = u * tile.round as f32 - tile.col as f32;
            let y = v * 0.5 * tile.round as f32 - tile.row as f32;
            let last = SIDE as f32 + 1.0;
            if x <= -1.0 || y <= -1.0 || x >= last || y >= last {
                continue;
            }
            // Shared out over the four corners around it.
            for k in 0..4 {
                let (i, j) = (x.floor() + (k % 2) as f32, y.floor() + (k / 2) as f32);
                if i >= 0.0 && j >= 0.0 && i < last && j < last {
                    let at = j as usize * (SIDE + 1) + i as usize;
                    let area = tile.step() * tile.step() * (1.0 - dirs[at].y * dirs[at].y).sqrt().max(1e-3);
                    out[at].light += lux * ((1.0 - (x - i).abs()) * (1.0 - (y - j).abs()) / area);
                }
            }
        }
        out
    }
}
