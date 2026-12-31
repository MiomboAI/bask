//! What polishing, wiping and age leave on the glasses of a lens.
//!
//! No glass is even: its surface waves by a few millionths of a millimetre, less the
//! finer the waves are. In focus that takes a trace of contrast. But the disc of a small
//! lamp far out of focus is a picture of the glass, and there it shows as a faint, even
//! grain like that of fine sand.
//!
//! Glass keeps no light back. It bends it, and what waves widely bends it so little that
//! it is still in place when it gets to the film. What waves finely has parted the light
//! into bright and dark by then. So a disc shows hardly more than waves of one length,
//! the one at which that is done just once (`parted`), and finer ones as far as the lamp
//! does not blur them.

use em_base::hash::Rng;
use em_base::Fx8;
use em_scene::Make;
use std::array::from_fn;
use std::f32::consts::PI;
use std::sync::LazyLock;

/// Lengths of waves, each twice the one before it. The shortest is this long, in radii
/// of the pupil at f/2.
const SIZES: usize = 6;
const FINEST: f32 = 0.03;
/// The pattern repeats after this many of those radii, and has so many points on
/// the way.
const SPAN: f32 = 2.56;
const SIDE: usize = 512;
/// How much brighter or darker waves of a length make a disc once they have parted the
/// light, on one glass of an ordinary lens, and by what power of their length it is more
/// for longer ones. In 33 photographs of lamps discs are uneven by .41 codes in waves
/// of less than 4 pixels of 1,024, and by .50, .58 and .63 in those of about 5, 9 and 18. Six scenes
/// with a grain of .2 and less have .41, .40, .46 and .63. With the power .9 there was hardly less in
/// the finest than in the longest, and describers took that for noise.
const DEEP: f32 = 0.046;
const LONG: f32 = 0.12;
const MORE: f32 = 1.3;
/// How far light for the side of the picture passes from that for its middle, on
/// the first and on the last glass of the lens, and where the pattern of each begins
/// in an ordinary one.
const GLASSES: [(f32, f32, f32); 2] = [(0.9, 0.31, 1.27), (-0.75, 1.63, 0.44)];

/// Waves of one length and all directions, on a grid of `side` points that repeats: chance,
/// blurred a little, less the same blurred more. They are so many points long.
const POINTS: f32 = 6.0;
fn waves(side: usize, r: &mut Rng) -> Vec<f32> {
    let chance: Vec<f32> = (0..side * side).map(|_| r.gauss()).collect();
    let blurred = |of: &[f32], wide: f32| -> Vec<f32> {
        let far = (3.0 * wide).ceil() as i32;
        let bell: Vec<(i32, f32)> = (-far..=far).map(|i| (i, (-0.5 * (i as f32 / wide).powi(2)).exp())).collect();
        let whole: f32 = bell.iter().map(|b| b.1).sum();
        let along = |of: &[f32], (dx, dy): (i32, i32)| -> Vec<f32> {
            let on = |v: usize, by: i32| (v as i32 + by).rem_euclid(side as i32) as usize;
            (0..side * side).map(|n| bell.iter().map(|(i, b)| b * of[on(n / side, i * dy) * side + on(n % side, i * dx)]).sum::<f32>() / whole).collect()
        };
        along(&along(of, (1, 0)), (0, 1))
    };
    // Between these two blurs lies the length of 5.7 times the first.
    let (fine, wide) = (blurred(&chance, POINTS / 5.7), blurred(&chance, 1.6 * POINTS / 5.7));
    fine.iter().zip(wide).map(|(a, b)| a - b).collect()
}

/// All lengths at every point, each with a mean of zero and a spread of one.
static PATTERN: LazyLock<Vec<Fx8>> = LazyLock::new(|| {
    let mut r = Rng::new(0x706f_6c69);
    let sizes: [Vec<f32>; SIZES] = from_fn(|k| {
        let (side, step) = (SIDE >> k, 1 << k);
        let grid = waves(side, &mut r);
        let at = |i: usize, j: usize| grid[(j % side) * side + i % side];
        let point = |n: usize| {
            let ((i, s), (j, t)) = (split(n % SIDE, step), split(n / SIDE, step));
            let line = |j: usize| at(i, j) * (1.0 - s) + at(i + 1, j) * s;
            line(j) * (1.0 - t) + line(j + 1) * t
        };
        let mut all: Vec<f32> = (0..SIDE * SIDE).map(point).collect();
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        let spread = (all.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / all.len() as f32).sqrt();
        all.iter_mut().for_each(|v| *v = (*v - mean) / spread);
        all
    });
    (0..SIDE * SIDE).map(|n| Fx8::from_array(from_fn(|k| sizes.get(k).map_or(0.0, |s| s[n])))).collect()
});

/// The cell of a grid with so many points to a `step` that point `n` lies in, and how far on.
fn split(n: usize, step: usize) -> (usize, f32) {
    (n / step, (n % step) as f32 / step as f32)
}

/// All sizes at a place of the pattern.
#[inline]
fn pattern(x: f32, y: f32) -> Fx8 {
    let across = |v: f32| (v / SPAN).rem_euclid(1.0) * SIDE as f32;
    let (x, y) = (across(x), across(y));
    let (i, j) = (x as usize % SIDE, y as usize % SIDE);
    let (s, t) = (x.fract(), y.fract());
    let at = |i: usize, j: usize| PATTERN[(j % SIDE) * SIDE + i % SIDE];
    let line = |j: usize| at(i, j) * (1.0 - s) + at(i + 1, j) * s;
    line(j) * (1.0 - t) + line(j + 1) * t
}

fn length(k: usize) -> f32 {
    FINEST * (1 << k) as f32
}

/// How far waves of this `length` have parted the light into bright and dark, 1 where
/// they do so most, for Fresnel's `number`: by itself that goes up and down again and
/// again with ever finer waves, which is none too clear for all of about one length.
fn parted(length: f32, number: f32) -> f32 {
    let on = PI / (length * length * number);
    on / (1.0 + 2.0 * on * on).sqrt()
}

/// Which part of the pattern a lens has on its glasses, and how strongly.
#[derive(Copy, Clone)]
pub struct Place {
    /// Along both axes of the pattern, by those of the pupil.
    axes: [(f32, f32); 2],
    from: [(f32, f32); 2],
    deep: [f32; SIZES],
}

impl Place {
    pub fn new(make: &Make) -> Place {
        // The glasses of a lens that does not open as far are smaller, and so are waves that are as
        // long beside them: less deep by the same law. Told as deep as those of a fast lens they
        // came out two to five times as strong as in photographs at f/8 to f/16.
        let less = make.slow().max(1.0).powf(MORE);
        let deep = from_fn(|k| DEEP * make.polish * (length(k) / LONG).powf(MORE - make.fine) / less);
        if make.seed == 0 {
            return Place { axes: [(1.0, 0.0), (0.0, 1.0)], from: GLASSES.map(|g| (g.1, g.2)), deep };
        }
        let mut r = Rng::new(em_base::hash::combine(0x706f_6c69, make.seed));
        let (sin, cos) = (std::f32::consts::PI * r.f()).sin_cos();
        Place { axes: [(cos, sin), (-sin, cos)], from: from_fn(|_| (SPAN * r.f(), SPAN * r.f())), deep }
    }

    #[inline(always)]
    fn at(&self, glass: usize, x: f32, y: f32) -> Fx8 {
        let ([a, b], from) = (self.axes, self.from[glass]);
        pattern(x * a.0 + y * a.1 + from.0, x * b.0 + y * b.1 + from.1)
    }
}

/// What one disc shows of that: how much of each size, if there is any.
pub struct Polish(Option<(Place, Fx8)>);

impl Polish {
    /// `number` is Fresnel's for the disc at f/2 (`rings`), and `soft` the radius of the
    /// image of the lamp, which leaves nothing of what is finer.
    pub fn new(place: &Place, number: f32, soft: f32) -> Polish {
        let left = |k: usize| parted(length(k), number) * (-0.5 * (PI * soft / length(k)).powi(2)).exp();
        let deep: [f32; 8] = from_fn(|k| place.deep.get(k).map_or(0.0, |own| own * left(k)));
        Polish(deep.iter().any(|d| *d >= 3e-4).then(|| (*place, Fx8::from_array(deep))))
    }

    /// How much brighter than on the whole it is where light comes by the pupil points
    /// `(x, y)` to `(hx, hy)` on the film.
    pub fn at(&self, (x, y): (Fx8, Fx8), (hx, hy): (Fx8, Fx8)) -> Fx8 {
        let Some((place, deep)) = &self.0 else { return Fx8::one() };
        let ([x, y], [hx, hy]) = ([x, y].map(|v| v.to_array()), [hx, hy].map(|v| v.to_array()));
        Fx8::from_array(from_fn(|l| {
            let [a, b] = from_fn(|k| place.at(k, x[l] + hx[l] * GLASSES[k].0, y[l] + hy[l] * GLASSES[k].0));
            1.0 + ((a + b) * *deep).sum()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The disc of a lamp at `field`: its mean, how far it goes up and down from point to
    /// point, and how far in means over squares two fifths of its radius wide.
    fn disc(field: f32, number: f32, soft: f32) -> [f32; 3] {
        const N: usize = 80;
        let at = |i: usize| (i as f32 + 0.5) / N as f32 * 2.0 - 1.0;
        let polish = Polish::new(&Place::new(&Make::default()), number, soft);
        let of = |x: f32, y: f32| polish.at((Fx8::splat(x), Fx8::splat(y)), (Fx8::splat(field), Fx8::zero())).lane(0);
        let mut squares = [[0.0; 2]; 25];
        let mut all = vec![];
        for (i, j) in (0..N * N).map(|n| (n % N, n / N)).filter(|(i, j)| at(*i).hypot(at(*j)) < 1.0) {
            let v = of(at(i), at(j));
            let [sum, n] = &mut squares[j / 16 * 5 + i / 16];
            (*sum, *n) = (*sum + v, *n + 1.0);
            all.push(v);
        }
        let spread = |of: &[f32]| {
            let mean = of.iter().sum::<f32>() / of.len() as f32;
            (of.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / of.len() as f32).sqrt()
        };
        let wide: Vec<f32> = squares.iter().filter(|s| s[1] > 200.0).map(|s| s[0] / s[1]).collect();
        [all.iter().sum::<f32>() / all.len() as f32, spread(&all), spread(&wide)]
    }

    #[test]
    fn large_discs_are_faintly_mottled_and_as_bright_as_others() {
        for field in [-0.8, -0.3, 0.0, 0.5, 0.9] {
            let [mean, uneven, _] = disc(field, 300.0, 0.03);
            assert!((mean - 1.0).abs() < 0.012 && (0.01..0.045).contains(&uneven), "{field}: {mean} {uneven}");
        }
        // That of a wide lamp shows less.
        let [sharp, wide] = [0.0, 0.5].map(|soft| disc(0.2, 300.0, soft)[1]);
        assert!(wide < 0.7 * sharp, "{wide} of a wide lamp, {sharp} of a small one");
    }

    /// Discs as large as those of lamps in photographs are mottled more than they are grainy: places
    /// an eightieth of the radius apart, half a pixel in most, are not far from alike.
    #[test]
    fn it_is_mottle_and_no_grain() {
        let place = Place::new(&Make::default());
        let polish = Polish::new(&place, 1100.0, 0.01);
        let at = |i: i32, aside: f32| {
            let (y, x) = ((i / 60) as f32 / 30.0 - 1.0, (i % 60) as f32 / 30.0 - 1.0 + aside);
            polish.at((Fx8::splat(x), Fx8::splat(y)), (Fx8::zero(), Fx8::zero())).lane(0) - 1.0
        };
        let mean = |of: &dyn Fn(i32) -> f32| ((0..3600).map(|i| of(i).powi(2)).sum::<f32>() / 3600.0).sqrt();
        let (all, beside) = (mean(&|i| at(i, 0.0)), mean(&|i| at(i, 0.0125) - at(i, 0.0)));
        assert!(beside < 0.84 * all && all > 0.01, "{beside} from one to the next, {all} in all");
    }

    /// The larger a disc, the finer is what it shows: wide waves have hardly begun to
    /// part the light there.
    #[test]
    fn the_grain_of_larger_discs_is_finer() {
        let [small, large] = [100.0, 3000.0].map(|number| disc(0.0, number, 0.0));
        let left = |k: usize| large[k] / small[k];
        assert!(left(1) > 0.1 && left(2) < 0.5 * left(1), "{small:?} {large:?}");
    }
}
