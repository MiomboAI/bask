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
//! blurred things and the blocks of the file. Nor are photosites alike themselves. That
//! noise grows with the light and not with its root, so that bright things have it and
//! the dark has none.

use em_base::{hash, Fx8, Ix8, V3x8, LANES, V3};
use em_scene::{Camera, Look, Response};
use std::array::from_fn;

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
/// Photosites are not alike: for the same light one gives more than the next, by this share if
/// they are a thousandth of a millimetre wide, and larger ones by less. Those of a good camera
/// differ by less than a hundredth, and in a pixel made of several that comes to this. Discs of lamps
/// are rougher in photographs than the noise of light makes them, but not by that: three and a half
/// times as much gave ours their roughness as one number tells it, and to describers 64 of 100
/// pictures had noise in their discs, of photographs 27. It is rings and what polishing has left.
const UNEQUAL: f32 = 0.2;
/// So it is where there is at least as much of the other noise as in the calmest of them. A look
/// that asks for less has less of this too, down to none.
const CALM: f32 = 0.05;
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

pub struct Grain {
    seed: u32,
    strength: f32,
    /// What all colours have in common and what each has by itself: how much, and the bell
    /// that blurs it.
    common: (f32, Vec<f32>),
    own: ([f32; 3], Vec<f32>),
    /// How far the noise of each colour spreads after that.
    spread: V3,
    /// The square of what a photosite's own noise is times, for its light, where photosites are unequal.
    unequal: f32,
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
            unequal: (UNEQUAL / (STRENGTH * faster * look.grain.max(CALM))).powi(2),
            common,
            own,
            fog: FOG * (faster - 1.0),
        }
    }

    /// Noise for the lines of a picture `w` pixels wide from line `y` on, if there is any. It
    /// depends only on the pixel, not on how the picture is cut.
    pub fn from(&self, y: usize, w: usize) -> Option<Noise<'_>> {
        let groups = w.div_ceil(LANES);
        let layer = |c: usize| Layer::new(hash::combine(self.seed, c as u32), if c == 0 { &self.common.1 } else { &self.own.1 }, y, groups);
        (self.strength > 0.0).then(|| Noise { grain: self, layers: from_fn(layer) })
    }

    /// How much more of it than at mid grey film has at another exposure: near the
    /// toe a few large grains carry the image, and there is the fog.
    #[inline(always)]
    fn more(&self, stops: Fx8) -> Fx8 {
        let large = (stops + 1.5).smoothstep(Fx8::zero(), Fx8::splat(-3.5)) * 0.8 + 1.0;
        if self.fog == 0.0 {
            return large;
        }
        let fog = ((stops + 4.0) * -std::f32::consts::LN_2).min(Fx8::splat(3.0)).exp() * self.fog;
        large + fog.min(Fx8::splat(DROWNED))
    }
}

/// The noise of one line of a picture after the other.
pub struct Noise<'g> {
    grain: &'g Grain,
    /// What all colours have in common, and what each has by itself.
    layers: [Layer<'g>; 4],
}

impl Noise<'_> {
    /// That of the next line, in stops at mid grey: what all colours have in common, and what
    /// each has by itself.
    fn next(&mut self) -> impl Iterator<Item = (Fx8, V3x8)> + '_ {
        let Grain { strength, common: (common, _), own: (own, _), .. } = self.grain;
        let (common, [x, y, z]) = (common * strength, own.map(|much| much * strength));
        let [all, r, g, b] = self.layers.each_mut().map(Layer::next);
        all.iter().zip(r.iter().zip(g).zip(b)).map(move |(all, ((r, g), b))| (*all * common, V3x8 { x: *r * x, y: *g * y, z: *b * z }))
    }

    /// Give the next line, exposures of film in stops, its grain.
    pub fn grow(&mut self, line: &mut [V3x8]) {
        let grain = self.grain;
        for (c, (all, own)) in line.iter_mut().zip(self.next()) {
            let grown = |stops: Fx8, own: Fx8| stops + (all + own) * grain.more(stops);
            *c = V3x8 { x: grown(c.x, own.x), y: grown(c.y, own.y), z: grown(c.z, own.z) };
        }
    }

    /// Let photosites count the light of the next line as it comes, some grains more or less, and
    /// be read. The brighter each kind is made afterwards, the `gain`, the fewer it has had, and
    /// what reading adds is made brighter with them.
    pub fn count(&mut self, line: &mut [V3x8], gain: V3) {
        // As many as there are at mid grey.
        let (few, read) = (gain * (0.18 * std::f32::consts::LN_2.powi(2)), gain * READ);
        let Grain { spread, unequal, .. } = *self.grain;
        for (c, (all, own)) in line.iter_mut().zip(self.next()) {
            let counted = |c: Fx8, own: Fx8, k: usize| {
                let c = c.max(Fx8::zero());
                let light = (c + read[k]) * few[k];
                let (one, each) = (light.sqrt(), (light + c * c * unequal).sqrt());
                (c + all * one + own * each).max(Fx8::zero()) * kept(c / (one * spread[k]))
            };
            *c = V3x8 { x: counted(c.x, own.x, 0), y: counted(c.y, own.y, 1), z: counted(c.z, own.z, 2) };
        }
    }
}

/// Unit noise that a `bell` blurs, line by line.
struct Layer<'g> {
    key: u32,
    bell: &'g [f32],
    /// The line of points that comes next.
    y: usize,
    /// One of them, with room beside it.
    raw: Vec<f32>,
    /// As many lines of them as the whole bell is high, blurred across, each at its number in turns.
    wide: Vec<Vec<Fx8>>,
    line: Vec<Fx8>,
}

impl Layer<'_> {
    fn new(key: u32, bell: &[f32], y: usize, groups: usize) -> Layer<'_> {
        let line = vec![Fx8::zero(); groups];
        let mut layer = Layer { key, bell, y, raw: vec![0.0; (groups + 2) * LANES], wide: vec![line.clone(); 2 * bell.len() - 1], line };
        // All lines of points that the first one is made of, but for the last.
        (1..layer.wide.len()).for_each(|_| layer.points());
        layer
    }

    /// The next line of points.
    fn points(&mut self) {
        let key = Ix8::splat(hash::combine(self.key, self.y as u32) as i32);
        let steps = Ix8::from_array(from_fn(|l| l as i32));
        for (g, out) in self.raw.chunks_exact_mut(LANES).enumerate() {
            let x = steps + Ix8::splat((g * LANES) as i32);
            let h = hash::mix8((x * Ix8::splat(0x9e37_79b9u32 as i32)) ^ key);
            // Two 16-bit uniforms make a triangle; the blur does the rest.
            let sum = (h.shr::<16>() + (h & Ix8::splat(0xffff))).to_float();
            ((sum * (1.0 / 65_535.0) - 1.0) * 6f32.sqrt()).store(out);
        }
        let turn = self.y % self.wide.len();
        let raw = &self.raw;
        blur(self.bell, &mut self.wide[turn], |d| raw[LANES.wrapping_add_signed(d)..].chunks_exact(LANES).map(Fx8::load));
        self.y += 1;
    }

    fn next(&mut self) -> &[Fx8] {
        self.points();
        // Of the lines that are there the last is the one that came last.
        let middle = self.y + self.wide.len() - self.bell.len();
        let wide = &self.wide;
        blur(self.bell, &mut self.line, |d| wide[middle.wrapping_add_signed(d) % wide.len()].iter().copied());
        &self.line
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

/// A line as a bell blurs it, given those that lie so far to either side.
#[inline(always)]
fn blur<I: Iterator<Item = Fx8>>(bell: &[f32], out: &mut [Fx8], at: impl Fn(isize) -> I) {
    out.iter_mut().zip(at(0)).for_each(|(s, v)| *s = v * bell[0]);
    for (d, high) in (1..).zip(&bell[1..]) {
        out.iter_mut().zip(at(d).zip(at(-d))).for_each(|(s, (a, b))| *s += (a + b) * *high);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::develop::lines;

    fn grain(w: usize) -> Grain {
        Grain::new(&Camera::default(), &Look { grain: 1.0, ..Look::default() }, w, 7, 1e-4)
    }

    fn block(g: &Grain, y: usize, rows: usize, groups: usize) -> Vec<V3x8> {
        let mut noise = g.from(y, groups * LANES).unwrap();
        (0..rows).flat_map(|_| noise.next().map(|(all, own)| own + V3x8::gray(all)).collect::<Vec<_>>()).collect()
    }

    /// The photosites of a sensor under a whole picture.
    fn count(grain: &Grain, px: &mut [V3], w: usize, gain: V3) {
        lines::eights(px, w, |y| grain.from(y, w).unwrap(), |noise, _, line| noise.count(line, gain));
    }

    #[test]
    fn blocks_join_seamlessly() {
        let g = grain(1920);
        let (a, b) = (block(&g, 10, 6, 3), block(&g, 13, 3, 3));
        for i in 0..9 {
            assert_eq!(a[9 + i].y.to_array(), b[i].y.to_array());
        }
    }

    /// Finer sampling shows more grain, by less than Selwyn's law because
    /// single clumps begin to be resolved.
    #[test]
    fn strength_follows_the_format() {
        let rms = |w: usize| {
            let v = block(&grain(w), 0, 64, 64);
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
        let v = block(&grain(1920), 0, 64, 64);
        let sum = |f: &dyn Fn(&V3x8) -> Fx8| v.iter().map(|n| f(n).sum()).sum::<f32>();
        let alike = sum(&|n| n.x * n.y) / (sum(&|n| n.x * n.x) * sum(&|n| n.y * n.y)).sqrt();
        assert!((0.55..0.72).contains(&alike), "{alike}");
    }

    /// How far a sensor's readings of even light are from it. Photosites are as unequal as they
    /// are, or all alike.
    fn wrong(amount: f32, light: f32, alike: bool) -> f32 {
        let (w, h) = (1920, 64);
        let grain = Grain::new(&Camera::default(), &Look { grain: amount, response: Response::Sensor, ..Look::default() }, w, 3, 1e-4);
        let grain = if alike { Grain { unequal: 0.0, ..grain } } else { grain };
        let mut px = vec![V3::splat(light); w * h];
        count(&grain, &mut px, w, V3::ONE);
        (px.iter().map(|p| (p.y - light).powi(2)).sum::<f32>() / px.len() as f32).sqrt()
    }

    /// Four times the light has twice the noise. Where none is there is still some of reading.
    #[test]
    fn a_sensors_noise_grows_with_the_root_of_the_light() {
        let [none, dark, grey, bright] = [0.0, 0.045, 0.18, 0.72].map(|light| wrong(0.1, light, true));
        assert!((1.95..2.02).contains(&(bright / grey)) && (1.85..2.0).contains(&(grey / dark)), "{dark} {grey} {bright}");
        assert!((0.02..0.05).contains(&(none / grey)), "{none} {grey}");
    }

    /// And there is some that grows with the light itself: bright discs are rough with it,
    /// the dark is as it was, and it is the same share of the light however much there is of
    /// the other.
    #[test]
    fn bright_things_have_noise_that_the_dark_has_not() {
        let more = |amount: f32, light: f32| wrong(amount, light, false) / wrong(amount, light, true);
        assert!((1.01..1.1).contains(&more(0.15, 0.7)) && more(0.15, 0.004) < 1.005, "{} {}", more(0.15, 0.7), more(0.15, 0.004));
        let own = |amount: f32, light: f32| (wrong(amount, light, false).powi(2) - wrong(amount, light, true).powi(2)).sqrt() / light;
        let all = [(0.1, 0.35), (0.1, 1.2), (0.3, 1.2)].map(|(amount, light)| own(amount, light));
        assert!(all.iter().all(|share| (share / all[0] - 1.0).abs() < 0.12), "{all:?}");
        assert!(own(0.02, 1.0) < 0.5 * all[0], "{}", own(0.02, 1.0));
    }

    /// Noise makes the dark no lighter and no bluer, although nothing can be less than no light.
    #[test]
    fn noise_leaves_the_dark_as_dark_as_it_was() {
        let (w, h) = (1920, 128);
        let look = Look { grain: 0.35, response: Response::Sensor, ..Look::default() };
        for light in [0.0, 0.0005, 0.002, 0.01] {
            let mut px = vec![V3::splat(light); w * h];
            let grain = Grain::new(&Camera::default(), &look, w, 3, 1e-4);
            count(&grain, &mut px, w, V3::new(1.6, 1.0, 1.9));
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
            count(&Grain::new(&Camera::default(), &look, w, 3, 1e-4), &mut px, w, V3::ONE);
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
            g.strength * g.more(Fx8::splat(stops)).lane(0)
        };
        let more = [0.0f32, -3.0, -5.0].map(|s| grain(1.5, s) / grain(1e-4, s));
        assert_eq!(grain(1e-4, -5.0), grain(0.25, -5.0));
        assert!((2.0..3.5).contains(&more[0]) && more[1] > 1.2 * more[0] && more[2] > 1.5 * more[1], "{more:?} times the grain");
    }
}
