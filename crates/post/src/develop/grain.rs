//! Film grain, and the noise of a sensor.
//!
//! Development leaves clumps of dye a few micrometres across, in each layer
//! on its own. Seen at video size that is noise with a correlation of about
//! one pixel. It is a property of the emulsion, so its size follows the film
//! format and not the pixel grid: a small preview shows less of it.
//!
//! It is added to the exposure, in stops, before the print. The print curve
//! then hides it in the whites and in the deepest blacks by itself.
//!
//! A sensor has no clumps. Its noise is that of light itself, which comes in
//! grains too: it grows with the root of the light. Photosites count it with
//! the rest, so those that are full are all alike.

use em_base::{hash, par, Fx8, Ix8, V3x8, LANES, V3};
use em_scene::{Camera, Look, Response};

/// Fluctuation in stops that an `amount` of 1 gives a pixel of 1 um, before
/// the blur (Selwyn: it falls with the side of the pixel). An amount of 0.35
/// then matches a 200-speed negative.
const STRENGTH: f32 = 3.1;
/// Blur of the emulsion, um, and of the pixel grid itself, pixels.
const CLUMP: f32 = 6.0;
const SCAN: f32 = 0.42;
/// Reach of the blur in pixels.
const REACH: usize = 2;
/// Share of the noise common to all layers; the rest is colour. Cameras and raw
/// converters take most of the colour out of a sensor's.
const SHARED: f32 = 0.8;
const SMOOTHED: f32 = 0.95;
/// Scene-linear light that a candela per square metre makes on the film where
/// lamps are the least that lights a scene. Where less has to do, by the moon,
/// a faster film is in the camera, or a sensor's readings are amplified: the
/// grain is stronger by this power of the difference.
const LAMPS: f32 = 0.3;
const FASTER: f32 = 0.6;
/// Such a film is fogged, and the fog has a grain of its own that drowns the
/// darkest parts: this strong four stops below mid grey, and twice as much for
/// every stop less, up to a limit, if the film has twice the grain of others.
const FOG: f32 = 2.4;
const DROWNED: f32 = 6.0;

/// Lines that are made noisy in one go.
const ROWS: usize = 8;

pub struct Grain {
    seed: u32,
    kernel: [f32; REACH + 1],
    strength: f32,
    shared: f32,
    fog: f32,
}

impl Grain {
    /// For pictures `w` pixels wide on which a candela per square metre is as
    /// much light as `scale`.
    pub fn new(cam: &Camera, look: &Look, w: usize, frame: u32, scale: f32) -> Grain {
        let pixel = cam.sensor * 1000.0 / w as f32;
        let (clump, shared) = if look.response == Response::Film { (CLUMP, SHARED) } else { (0.0, SMOOTHED) };
        let sigma = SCAN.hypot(clump / pixel);
        let bell: [f32; REACH + 1] = std::array::from_fn(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp());
        let sum = bell[0] + 2.0 * bell[1..].iter().sum::<f32>();
        let faster = (scale / LAMPS).max(1.0).powf(FASTER);
        Grain {
            seed: hash::combine(frame, 0x6772_6169),
            kernel: bell.map(|b| b / sum),
            strength: look.grain * STRENGTH / pixel * faster,
            shared,
            fog: FOG * (faster - 1.0),
        }
    }

    /// Noise for `rows` lines from `y0`, in stops at mid grey, eight pixels to
    /// an entry. Depends only on the pixel, not on how the picture is cut.
    pub fn block(&self, y0: usize, rows: usize, groups: usize) -> Vec<V3x8> {
        if self.strength <= 0.0 {
            return vec![V3x8::zero(); rows * groups];
        }
        let all: [Vec<Fx8>; 4] = std::array::from_fn(|c| self.layer(c as u32, y0, rows, groups));
        let own = (1.0 - self.shared * self.shared).sqrt();
        (0..rows * groups)
            .map(|i| {
                let mix = |c: usize, k: f32| (all[0][i] * self.shared + all[c][i] * (own * k)) * self.strength;
                // The blue layer has the coarsest grain.
                V3x8::new(mix(1, 1.0), mix(2, 1.0), mix(3, 1.6))
            })
            .collect()
    }

    /// Blurred unit noise of one layer.
    fn layer(&self, c: u32, y0: usize, rows: usize, groups: usize) -> Vec<Fx8> {
        let lines = rows + 2 * REACH;
        let mut wide = vec![Fx8::zero(); lines * groups];
        let mut raw = vec![0.0f32; (groups + 2) * LANES];
        let steps = Ix8::from_array(std::array::from_fn(|l| l as i32));
        for (j, line) in wide.chunks_exact_mut(groups).enumerate() {
            let key = hash::combine(hash::combine(self.seed, c), (y0 + j) as u32) as i32;
            for (g, out) in raw.chunks_exact_mut(LANES).enumerate() {
                let x = steps + Ix8::splat((g * LANES) as i32);
                let h = hash::mix8((x * Ix8::splat(0x9e37_79b9u32 as i32)) ^ Ix8::splat(key));
                // Two 16-bit uniforms make a triangle; the blur does the rest.
                let sum = (h.shr::<16>() + (h & Ix8::splat(0xffff))).to_float();
                ((sum * (1.0 / 65_535.0) - 1.0) * 6f32.sqrt()).store(out);
            }
            for (g, out) in line.iter_mut().enumerate() {
                let at = |d: isize| Fx8::load(&raw[((g + 1) * LANES).wrapping_add_signed(d)..]);
                *out = self.blur(at);
            }
        }
        (0..rows * groups)
            .map(|i| self.blur(|d| wide[(i + REACH * groups).wrapping_add_signed(d * groups as isize)]))
            .collect()
    }

    #[inline(always)]
    fn blur(&self, at: impl Fn(isize) -> Fx8) -> Fx8 {
        let mut s = at(0) * self.kernel[0];
        for d in 1..=REACH as isize {
            s += (at(d) + at(-d)) * self.kernel[d as usize];
        }
        s
    }

    /// What the grain of film at mid grey becomes at another exposure: near the
    /// toe a few large grains carry the image, and there is the fog.
    #[inline(always)]
    pub fn at(&self, stops: V3x8, n: V3x8) -> V3x8 {
        let more = |stops: Fx8| {
            let fog = ((stops + 4.0) * -std::f32::consts::LN_2).min(Fx8::splat(3.0)).exp() * self.fog;
            (stops + 1.5).smoothstep(Fx8::zero(), Fx8::splat(-3.5)) * 0.8 + 1.0 + fog.min(Fx8::splat(DROWNED))
        };
        V3x8::new(n.x * more(stops.x), n.y * more(stops.y), n.z * more(stops.z))
    }

    /// Let photosites count light as it comes, some grains more or less. The
    /// brighter each kind is made afterwards, the `gain`, the fewer it has had.
    pub fn count(&self, px: &mut [V3], w: usize, gain: V3) {
        if self.strength <= 0.0 {
            return;
        }
        let groups = w.div_ceil(LANES);
        // As many as there are at mid grey.
        let few = V3x8::splat(gain * 0.18);
        par::chunks_mut(px, w * ROWS, |part, lines| {
            let noise = self.block(part * ROWS, lines.len() / w, groups);
            for (j, row) in lines.chunks_exact_mut(w).enumerate() {
                for (g, out) in row.chunks_mut(LANES).enumerate() {
                    let c = V3x8::from_lanes(|l| out[l.min(out.len() - 1)]);
                    let spread = |c: Fx8, few: Fx8| (c * few).max(Fx8::zero()).sqrt() * std::f32::consts::LN_2;
                    let n = noise[j * groups + g];
                    let more = V3x8::new(n.x * spread(c.x, few.x), n.y * spread(c.y, few.y), n.z * spread(c.z, few.z));
                    let c = (c + more).to_lanes();
                    out.iter_mut().zip(c).for_each(|(o, c)| *o = c.max(V3::ZERO));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grain(w: usize) -> Grain {
        Grain::new(&Camera::default(), &Look { grain: 1.0, ..Look::default() }, w, 7, 1e-4)
    }

    #[test]
    fn blocks_join_seamlessly() {
        let g = grain(1920);
        let (a, b) = (g.block(10, 6, 3), g.block(13, 3, 3));
        for i in 0..9 {
            assert_eq!(a[9 + i].y.to_array(), b[i].y.to_array());
        }
    }

    /// Finer sampling shows more grain, by less than Selwyn's law because
    /// single clumps begin to be resolved.
    #[test]
    fn strength_follows_the_format() {
        let rms = |w: usize| {
            let v = grain(w).block(0, 64, 64);
            let s: f32 = v.iter().map(|n| (n.y * n.y).sum()).sum();
            (s / (64.0 * 64.0 * 8.0)).sqrt()
        };
        let (small, full, fine) = (rms(960), rms(1920), rms(3840));
        assert!((0.09..0.11).contains(&full), "{full}");
        assert!(full / small > 1.4 && fine / full > 1.1 && fine / full < 1.9, "{small} {full} {fine}");
    }

    /// A sensor's noise is nearly without colour, that of film is not.
    #[test]
    fn sensors_show_little_colour_noise() {
        let alike = |response: Response| {
            let g = Grain::new(&Camera::default(), &Look { grain: 1.0, response, ..Look::default() }, 1920, 7, 1e-4);
            let v = g.block(0, 64, 64);
            let sum = |f: &dyn Fn(&V3x8) -> Fx8| v.iter().map(|n| f(n).sum()).sum::<f32>();
            sum(&|n| n.x * n.y) / (sum(&|n| n.x * n.x) * sum(&|n| n.y * n.y)).sqrt()
        };
        let (film, sensor) = (alike(Response::Film), alike(Response::Sensor));
        assert!((0.55..0.72).contains(&film) && (0.87..0.94).contains(&sensor), "{film} {sensor}");
    }

    /// By moonlight there is a faster film in the camera than by day or lamps,
    /// and its fog has more grain the less light there is.
    #[test]
    fn little_light_takes_a_faster_film() {
        let grain = |scale: f32, stops: f32| {
            let g = Grain::new(&Camera::default(), &Look::default(), 1280, 0, scale);
            g.strength * g.at(V3x8::splat(V3::splat(stops)), V3x8::splat(V3::ONE)).lane(0).x
        };
        let more = [0.0f32, -3.0, -5.0].map(|s| grain(1.5, s) / grain(1e-4, s));
        assert_eq!(grain(1e-4, -5.0), grain(0.25, -5.0));
        assert!((2.0..3.5).contains(&more[0]) && more[1] > 1.2 * more[0] && more[2] > 1.5 * more[1], "{more:?} times the grain");
    }
}
