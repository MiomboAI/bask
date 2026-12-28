//! What polishing, wiping and age leave on the glasses of a lens.
//!
//! No glass is even: its surface waves by a few millionths of a millimetre, and a
//! film of vapour and the marks of a cloth lie on it. In focus that takes a trace
//! of contrast. But the disc of a small lamp far out of focus is a picture of the
//! glass, and there it shows as a faint mottling of all sizes, which also breaks
//! the rings of `ridges` here and there. Real discs have about as much of it at
//! every size, from a fiftieth of their radius up to a third.

use em_base::hash::Rng;
use em_base::Fx8;
use em_scene::Make;
use std::array::from_fn;
use std::sync::LazyLock;

/// Sizes of detail, each twice the one before it. The finest is this large, as a
/// radius in radii of the pupil at f/2.
const SIZES: usize = 5;
const FINEST: f32 = 0.02;
/// The pattern repeats after this many of those radii, and has so many points on
/// the way.
const SPAN: f32 = 128.0 * FINEST;
const SIDE: usize = 256;
/// How much brighter or darker detail of one size makes a disc, on one glass of an
/// ordinary lens.
const DEEP: f32 = 0.006;
/// How far it moves the rings, in the same radii: the two sizes that do.
const MOVED: [(usize, f32); 2] = [(2, 0.006), (3, 0.012)];
/// How far light for the side of the picture passes from that for its middle, on
/// the first and on the last glass of the lens, and where the pattern of each begins
/// in an ordinary one.
const GLASSES: [(f32, f32, f32); 2] = [(0.9, 0.31, 1.27), (-0.75, 1.63, 0.44)];

/// All sizes at every point, each with a mean of zero and a spread of one.
static PATTERN: LazyLock<Vec<Fx8>> = LazyLock::new(|| {
    let mut r = Rng::new(0x706f_6c69);
    let sizes: [Vec<f32>; SIZES] = from_fn(|k| {
        // Two points of the grid to a radius of its detail, and smooth between them.
        let cells = 64 >> k;
        let grid: Vec<f32> = (0..cells * cells).map(|_| r.gauss()).collect();
        let step = SIDE / cells;
        let at = |i: usize, j: usize| grid[(j % cells) * cells + i % cells];
        let ease = |i: usize| {
            let t = (i % step) as f32 / step as f32;
            t * t * (3.0 - 2.0 * t)
        };
        let point = |n: usize| {
            let (x, y) = (n % SIDE, n / SIDE);
            let ((i, j), (s, t)) = ((x / step, y / step), (ease(x), ease(y)));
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
        let deep = from_fn(|k| DEEP * make.polish * 2f32.powf(make.fine * ((SIZES / 2) as f32 - k as f32)));
        if make.seed == 0 {
            return Place { axes: [(1.0, 0.0), (0.0, 1.0)], from: GLASSES.map(|g| (g.1, g.2)), deep };
        }
        let mut r = Rng::new(em_base::hash::combine(0x706f_6c69, make.seed));
        let (sin, cos) = (std::f32::consts::PI * r.f()).sin_cos();
        let long = make.brushed.sqrt();
        Place { axes: [(cos / long, sin / long), (-sin * long, cos * long)], from: from_fn(|_| (SPAN * r.f(), SPAN * r.f())), deep }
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
    /// `number` is Fresnel's for the disc at f/2 (`rings`): light is bent around what is
    /// small, which leaves no trace in a small disc. Nor is there any of what is finer
    /// than `soft`, the radius of the image of the lamp.
    pub fn new(place: &Place, number: f32, soft: f32) -> Polish {
        let deep: [f32; 8] = from_fn(|k| {
            let size = FINEST * (1 << k) as f32;
            let left = |own: &f32| own * (3.0 * number * size * size).min(1.0) * (-0.5 * (0.25 * std::f32::consts::PI * soft / size).powi(2)).exp();
            place.deep.get(k).map_or(0.0, left)
        });
        Polish(deep.iter().any(|d| *d >= 0.05 * DEEP).then(|| (*place, Fx8::from_array(deep))))
    }

    /// How much brighter than on the whole it is where light comes by the pupil points
    /// `(x, y)` to `(hx, hy)` on the film, and how far the rings are moved there.
    pub fn at(&self, (x, y): (Fx8, Fx8), (hx, hy): (Fx8, Fx8)) -> (Fx8, Fx8) {
        let Some((place, deep)) = &self.0 else { return (Fx8::one(), Fx8::zero()) };
        let ([x, y], [hx, hy]) = ([x, y].map(|v| v.to_array()), [hx, hy].map(|v| v.to_array()));
        let mut moved = [0.0; 8];
        let bright = from_fn(|l| {
            let [a, b] = from_fn(|k| place.at(k, x[l] + hx[l] * GLASSES[k].0, y[l] + hy[l] * GLASSES[k].0));
            // Rings are where the light is as wide as on the first glass.
            let own = a.to_array();
            moved[l] = MOVED.iter().map(|&(k, far)| far * own[k]).sum();
            1.0 + ((a + b) * *deep).sum()
        });
        (Fx8::from_array(bright), Fx8::from_array(moved))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The disc of a lamp at `field`: its mean, and how far it goes up and down.
    fn disc(field: f32, number: f32, soft: f32) -> (f32, f32) {
        const N: i32 = 80;
        let at = |i: i32| (i as f32 + 0.5) / N as f32 * 2.0 - 1.0;
        let all: Vec<f32> = (0..N * N).map(|i| (at(i % N), at(i / N))).filter(|(x, y)| x * x + y * y < 1.0).map(|(x, y)| {
            let s = Fx8::splat;
            Polish::new(&Place::new(&Make::default()), number, soft).at((s(x), s(y)), (s(field), s(0.0))).0.lane(0)
        }).collect();
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        (mean, (all.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / all.len() as f32).sqrt())
    }

    #[test]
    fn large_discs_are_faintly_mottled_and_as_bright_as_others() {
        for field in [-0.8, -0.3, 0.0, 0.5, 0.9] {
            let (mean, uneven) = disc(field, 300.0, 0.03);
            assert!((mean - 1.0).abs() < 0.012 && (0.006..0.032).contains(&uneven), "{field}: {mean} {uneven}");
        }
        // Neither a small disc nor that of a wide lamp shows much.
        assert!(disc(0.2, 4.0, 0.0).1 < 0.5 * disc(0.2, 300.0, 0.0).1);
        assert!(disc(0.2, 300.0, 0.5).1 < 0.7 * disc(0.2, 300.0, 0.0).1);
    }
}
