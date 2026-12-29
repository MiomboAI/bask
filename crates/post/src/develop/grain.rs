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
//! the rest, so those that are full are all alike. It is as fine as pixels are,
//! down to calm dark ground: what looks coarser in photographs of lamps at night is
//! blurred things and the blocks of the file.

use em_base::{hash, par, Fx8, Ix8, V3x8, LANES, V3};
use em_scene::{Camera, Look, Response};

/// Fluctuation in stops that an `amount` of 1 gives a pixel of 1 um, before
/// the blur (Selwyn: it falls with the side of the pixel). An amount of 0.35
/// then matches a 200-speed negative.
const STRENGTH: f32 = 3.1;
/// Blur of the emulsion, um, and of the pixel grid itself, pixels.
const CLUMP: f32 = 6.0;
const SCAN: f32 = 0.42;
/// Share of the noise that the layers of film have in common; the rest is colour, and the
/// blue layer has the coarsest grain.
const SHARED: f32 = 0.8;
const LAYERS: [f32; 3] = [1.0, 1.0, 1.6];
/// What the photosites of a sensor have in common, and each kind by itself. They see one
/// colour each, and there are half as many for red and for blue, so these are noisier.
/// Telling the colours apart (`sensor`) takes out most of what they had in common.
const COMMON: f32 = 0.85;
const PHOTOSITES: [f32; 3] = [2.0, 1.3, 2.1];
/// Photosites get the colours that they do not see from those around, and raw converters
/// smooth the colour of noise more than its brightness: so far, in thousandths of a
/// millimetre. With that alone photographs by lamps have the noise they have: that of
/// brightness as fine as pixels are, colours three times as strong in patches of four pixels
/// and hardly stronger in single ones, red and blue 1.4 times as noisy as green.
const SMOOTHED: f32 = 24.0;
/// Reading a photosite adds as much noise as that of so much light would have.
const READ: f32 = 0.006;
/// What noise would make less than no light is none, and by that alone the dark would become
/// lighter, blue more than the rest. Of the noise that it has, no light at all is lifted by
/// about this share, and what is a little brighter by less.
const LIFTED: f32 = 0.1;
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
    strength: f32,
    /// What all colours have in common and what each has by itself: how much, and the bell
    /// that blurs it.
    common: (f32, Vec<f32>),
    own: ([f32; 3], Vec<f32>),
    /// How far the noise of each colour spreads after that.
    spread: V3,
    fog: f32,
}

impl Grain {
    /// For pictures `w` pixels wide on which a candela per square metre is as
    /// much light as `scale`.
    pub fn new(cam: &Camera, look: &Look, w: usize, frame: u32, scale: f32) -> Grain {
        let pixel = cam.sensor * 1000.0 / w as f32;
        let bell = |clump: f32| bell(SCAN.hypot(clump / pixel));
        let rest = (1.0 - SHARED * SHARED).sqrt();
        let (common, own) = match look.response {
            Response::Film => ((SHARED, bell(CLUMP)), (LAYERS.map(|k| rest * k), bell(CLUMP))),
            Response::Sensor => ((COMMON, bell(0.0)), (PHOTOSITES, bell(SMOOTHED))),
        };
        let faster = (scale / LAMPS).max(1.0).powf(FASTER);
        let strength = look.grain * STRENGTH / pixel * faster;
        // Independent points that a bell blurs, across and down.
        let left = |bell: &[f32]| bell[0] * bell[0] + 2.0 * bell[1..].iter().map(|b| b * b).sum::<f32>();
        let spread = |c: usize| strength * (common.0 * left(&common.1)).hypot(own.0[c] * left(&own.1));
        Grain {
            seed: hash::combine(frame, 0x6772_6169),
            strength,
            spread: V3::new(spread(0), spread(1), spread(2)),
            common,
            own,
            fog: FOG * (faster - 1.0),
        }
    }

    /// Noise for `rows` lines from `y0`, in stops at mid grey, eight pixels to
    /// an entry. Depends only on the pixel, not on how the picture is cut.
    pub fn block(&self, y0: usize, rows: usize, groups: usize) -> Vec<V3x8> {
        if self.strength <= 0.0 {
            return vec![V3x8::zero(); rows * groups];
        }
        let common = self.layer(0, &self.common.1, y0, rows, groups);
        let [r, g, b] = std::array::from_fn(|c| self.layer(c as u32 + 1, &self.own.1, y0, rows, groups));
        let mix = |all: Fx8, own: Fx8, c: usize| (all * self.common.0 + own * self.own.0[c]) * self.strength;
        (0..rows * groups).map(|i| V3x8::new(mix(common[i], r[i], 0), mix(common[i], g[i], 1), mix(common[i], b[i], 2))).collect()
    }

    /// Unit noise of one layer, blurred by a `bell`.
    fn layer(&self, c: u32, bell: &[f32], y0: usize, rows: usize, groups: usize) -> Vec<Fx8> {
        let reach = bell.len() - 1;
        let lines = rows + 2 * reach;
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
                *out = blur(bell, at);
            }
        }
        (0..rows * groups)
            .map(|i| blur(bell, |d| wide[(i + reach * groups).wrapping_add_signed(d * groups as isize)]))
            .collect()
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

    /// Let photosites count light as it comes, some grains more or less, and be read. The
    /// brighter each kind is made afterwards, the `gain`, the fewer it has had, and what
    /// reading adds is made brighter with them.
    pub fn count(&self, px: &mut [V3], w: usize, gain: V3) {
        if self.strength <= 0.0 {
            return;
        }
        let groups = w.div_ceil(LANES);
        // As many as there are at mid grey.
        let (few, read) = (V3x8::splat(gain * 0.18), V3x8::splat(gain * READ));
        par::chunks_mut(px, w * ROWS, |part, lines| {
            let noise = self.block(part * ROWS, lines.len() / w, groups);
            for (j, row) in lines.chunks_exact_mut(w).enumerate() {
                for (g, out) in row.chunks_mut(LANES).enumerate() {
                    let c = V3x8::from_lanes(|l| out[l.min(out.len() - 1)]);
                    let counted = |c: Fx8, n: Fx8, few: Fx8, read: Fx8, spread: f32| {
                        let c = c.max(Fx8::zero());
                        let one = ((c + read) * few).sqrt() * std::f32::consts::LN_2;
                        (c + n * one).max(Fx8::zero()) * kept(c / (one * spread))
                    };
                    let n = noise[j * groups + g];
                    let c = V3x8::new(
                        counted(c.x, n.x, few.x, read.x, self.spread.x),
                        counted(c.y, n.y, few.y, read.y, self.spread.y),
                        counted(c.z, n.z, few.z, read.z, self.spread.z),
                    );
                    out.iter_mut().zip(c.to_lanes()).for_each(|(o, c)| *o = c);
                }
            }
        });
    }
}

/// What is left of light that lies so many times the spread of its noise above none, so that
/// on average it is what it was although whatever falls below none is cut off.
#[inline(always)]
fn kept(above: Fx8) -> Fx8 {
    // The mean of a bell that is cut off at zero, as a sum of its middle and what that adds.
    let mean = above + ((above * -0.358 - 1.208) * above).exp() * 0.3989;
    (above + LIFTED) / (mean + LIFTED)
}

/// One half of a bell of that spread in pixels, from its middle to where it is next to
/// nothing, or as far as `layer` has points beside the picture.
fn bell(sigma: f32) -> Vec<f32> {
    let reach = (2.5 * sigma).round().clamp(2.0, LANES as f32) as usize;
    let high: Vec<f32> = (0..=reach).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()).collect();
    let sum = high[0] + 2.0 * high[1..].iter().sum::<f32>();
    high.iter().map(|b| b / sum).collect()
}

#[inline(always)]
fn blur(bell: &[f32], at: impl Fn(isize) -> Fx8) -> Fx8 {
    let mut s = at(0) * bell[0];
    for (d, high) in (1..).zip(&bell[1..]) {
        s += (at(d) + at(-d)) * *high;
    }
    s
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

    /// The layers of film have more than half of their grain in common.
    #[test]
    fn film_has_some_colour_in_its_grain() {
        let v = grain(1920).block(0, 64, 64);
        let sum = |f: &dyn Fn(&V3x8) -> Fx8| v.iter().map(|n| f(n).sum()).sum::<f32>();
        let alike = sum(&|n| n.x * n.y) / (sum(&|n| n.x * n.x) * sum(&|n| n.y * n.y)).sqrt();
        assert!((0.55..0.72).contains(&alike), "{alike}");
    }

    /// Four times the light has twice the noise. Where none is there is still some of reading.
    #[test]
    fn a_sensors_noise_grows_with_the_root_of_the_light() {
        let (w, h) = (1920, 64);
        let look = Look { grain: 0.1, response: Response::Sensor, ..Look::default() };
        let of = |light: f32| {
            let mut px = vec![V3::splat(light); w * h];
            Grain::new(&Camera::default(), &look, w, 3, 1e-4).count(&mut px, w, V3::ONE);
            (px.iter().map(|p| (p.y - light).powi(2)).sum::<f32>() / px.len() as f32).sqrt()
        };
        let [none, dark, grey, bright] = [0.0, 0.045, 0.18, 0.72].map(of);
        assert!((1.95..2.02).contains(&(bright / grey)) && (1.85..2.0).contains(&(grey / dark)), "{dark} {grey} {bright}");
        assert!((0.02..0.05).contains(&(none / grey)), "{none} {grey}");
    }

    /// Noise makes the dark no lighter and no bluer, although nothing can be less than no light.
    #[test]
    fn noise_leaves_the_dark_as_dark_as_it_was() {
        let (w, h) = (1920, 128);
        let look = Look { grain: 0.35, response: Response::Sensor, ..Look::default() };
        for light in [0.0, 0.0005, 0.002, 0.01] {
            let mut px = vec![V3::splat(light); w * h];
            let grain = Grain::new(&Camera::default(), &look, w, 3, 1e-4);
            grain.count(&mut px, w, V3::new(1.6, 1.0, 1.9));
            let mean = px.iter().fold(V3::ZERO, |a, &p| a + p) / px.len() as f32;
            let read = (READ * 0.18).sqrt() * std::f32::consts::LN_2;
            let spread = V3::new(1.6 * grain.spread.x, grain.spread.y, 1.9 * grain.spread.z) * read;
            for c in 0..3 {
                let lifted = (mean[c] - light) / spread[c];
                assert!((-0.03..0.11).contains(&lifted), "light {light}, colour {c}: lifted by {lifted} of its noise");
            }
        }
    }

    /// The means over squares of the same size in the picture differ as much, however many
    /// pixels it has.
    #[test]
    fn a_larger_picture_has_the_same_noise() {
        let look = Look { grain: 0.1, response: Response::Sensor, ..Look::default() };
        let of = |w: usize, across: usize| {
            let (h, n) = (w / 10, w / across);
            let mut px = vec![V3::splat(0.18); w * h];
            Grain::new(&Camera::default(), &look, w, 3, 1e-4).count(&mut px, w, V3::ONE);
            let mean = |x: usize, y: usize| (0..n * n).map(|i| px[(y * n + i / n) * w + x * n + i % n].y).sum::<f32>() / (n * n) as f32;
            let all: Vec<f32> = (0..h / n).flat_map(|y| (0..across).map(move |x| (x, y))).map(|(x, y)| mean(x, y) - 0.18).collect();
            (all.iter().map(|v| v * v).sum::<f32>() / all.len() as f32).sqrt()
        };
        let (small, large) = (of(1280, 320), of(2560, 320));
        assert!((small / large - 1.0).abs() < 0.08, "{small} {large}");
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
