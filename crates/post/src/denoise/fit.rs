//! First-order regression. On a sparse grid of centres the light of a window
//! is fitted by a linear function of position and guides, every pixel
//! weighted by how much its light looks like the centre's. Each fit then
//! speaks for its whole window and the answers are averaged, so that one fit
//! serves many pixels. Pixels that look like none of the centres get a fit of
//! their own.
//!
//! A plain mean flattens gradients and loses what the guides explain; a
//! linear fit keeps both.

use super::plane::Plane;
use super::signal::Signal;
use em_base::{par, Fx8};
use em_render::Part;
use std::array::from_fn;

/// How many standard deviations of difference still count as equal. What is
/// seen directly has edges that no guide announces.
fn tolerance(part: Part) -> f32 {
    match part {
        Part::Air | Part::Shine => 0.35,
        Part::Body => 0.6,
        Part::Gloss => 0.5,
    }
}
/// Weight of the answers that a pixel needs, one being that of a fit around
/// the pixel itself.
const ENOUGH: f32 = 2.0;
/// Damping of the slopes, for light whose variance equals its square. Clean
/// light may follow a guide closely; in noisy light a slope is mostly noise.
const DAMP: f64 = 0.005;
/// Damping that keeps the equations solvable where guides do not vary.
const FIRM: f64 = 1e-6;
/// How often the picture is halved for the sake of wide blotches.
const DEEPER: usize = 2;
/// How far a smaller picture may correct a larger one, in standard deviations
/// of the noise there. What is off by more is an edge that it does not see,
/// which is less likely where nothing is sharp.
const CHANGE: [f32; 2] = [0.3, 1.8];

/// How far around a pixel counts as near it.
const NEAR: isize = 2;

/// Distance between centres.
const STRIDE: usize = 3;
/// Rows of a window above and below its centre.
const RADIUS: usize = 6;
/// Its columns: whole vectors, so slightly off centre.
const LEFT: usize = 8;
const VECS: usize = 2;
const CELLS: usize = (2 * RADIUS + 1) * VECS;
/// One value for every pixel of a window.
type Cells = [Fx8; CELLS];

/// Centres are handled in tiles, which write a rim outside their own pixels.
const TILE: usize = 48;
const RIM: usize = 8;
const SIDE: usize = TILE + 2 * RIM;

/// Regressors: one, two for position, then the guides.
const MOST: usize = 9;
type Slopes = [[f32; 3]; MOST];

/// A kind of light, divided by its reflectance.
pub struct Kind {
    pub part: Part,
    pub light: Signal,
    /// How much every pixel counts for: by the samples behind it, and hardly
    /// anything if there are none.
    pub count: Plane,
}

impl Kind {
    /// A pixel without samples has a say only where no others are near.
    pub fn new(part: Part, light: Signal, count: &Plane) -> Kind {
        Kind { part, light, count: count.map(|n| n.max(1e-3)) }
    }

    /// The same at half the size, where noise is half as strong.
    fn half(&self) -> Kind {
        let count = self.count.half();
        let mean = |p: &Plane| p.with(&self.count, |v, n| v * n).half().with(&count, |v, n| v / n);
        let var = self.light.var.with(&self.count, |v, n| v * n * n).half().with(&count, |v, n| 0.25 * v / (n * n));
        Kind { part: self.part, light: Signal { c: self.light.c.iter().map(mean).collect(), var }, count }
    }
}

/// Clean light of some kinds, each by itself: its three channels.
///
/// A window only takes out noise finer than itself. Blotches wider than that
/// are told from light by a fit to the picture at half the size, and so on.
/// They may be taken out all the more where everything is out of focus: `blur`
/// is the radius in pixels of the smallest blur disc nearby.
///
/// Beside something as bright as the sun a straight line may lead anywhere. But
/// no pixel is darker, or brighter, than all that was seen around it.
pub fn fit(light: &[Kind], guides: &[&Plane], blur: &Plane) -> Vec<Vec<Plane>> {
    let clean = pyramid(light, guides, blur, DEEPER, true);
    let bound = |(a, k): (Answer, &Kind)| a.c.iter().zip(&k.light.c).map(|(c, seen)| c.within(seen, NEAR)).collect();
    clean.into_iter().zip(light).map(bound).collect()
}

/// What the fits say of one kind of light: three channels, and the weight of
/// the answers that went into every pixel.
struct Answer {
    c: Vec<Plane>,
    weight: Plane,
}

/// Fits at one size, put right by those at `deeper` smaller ones.
fn pyramid(light: &[Kind], guides: &[&Plane], blur: &Plane, deeper: usize, whole: bool) -> Vec<Answer> {
    let mut fine = level(light, guides, whole);
    if deeper > 0 {
        let light: Vec<Kind> = light.iter().map(Kind::half).collect();
        let guides: Vec<Plane> = guides.iter().map(|g| g.half()).collect();
        // In its own pixels, which are twice as wide.
        let blur = blur.half().map(|b| 0.5 * b);
        let free = blur.map(|b| CHANGE[0] + (CHANGE[1] - CHANGE[0]) * (b - 0.5).clamp(0.0, 1.0));
        let coarse = pyramid(&light, &guides.iter().collect::<Vec<_>>(), &blur, deeper - 1, false);
        for ((fine, coarse), Kind { light, .. }) in fine.iter_mut().zip(&coarse).zip(&light) {
            let noise = light.var.with(&coarse.weight, |v, w| (v * (1.0 / 3.0)).sqrt() * (w * (1.0 / ENOUGH)).min(1.0));
            let most = noise.with(&free, |n, f| n * f);
            fine.c.iter_mut().zip(&coarse.c).for_each(|(f, c)| f.settle(c, &most));
        }
    }
    fine
}

/// Fits at one size. If it is the `whole` answer, no pixel goes without.
fn level(light: &[Kind], guides: &[&Plane], whole: bool) -> Vec<Answer> {
    let (w, h) = (guides[0].w, guides[0].h);
    let tx = w.div_ceil(TILE);
    let tiles = par::map(tx * h.div_ceil(TILE), |t| tile(light, guides, t % tx * TILE, t / tx * TILE, whole));
    // Tiles overlap by their rims; they are added in fixed order, so that the
    // sum does not depend on the threads.
    let total = |k: usize, y: usize, row: &mut [f32]| {
        for (t, tile) in tiles.iter().enumerate() {
            let (x0, y0) = (t % tx * TILE, t / tx * TILE);
            if y + RIM < y0 || y >= y0 + TILE + RIM {
                continue;
            }
            let (a, b) = (x0.saturating_sub(RIM), (x0 + TILE + RIM).min(w));
            let src = &tile[k][(y + RIM - y0) * SIDE + a + RIM - x0..];
            row[a..b].iter_mut().zip(src).for_each(|(d, s)| *d += s);
        }
    };
    let summed = |k: usize| {
        let mut p = Plane::new(w, h);
        p.fill_rows(|y, row| total(k, y, row));
        p.pad();
        p
    };
    let answer = |k: usize| {
        let weight = summed(4 * k + 3);
        Answer { c: (0..3).map(|c| summed(4 * k + c).with(&weight, |v, w| v / w.max(1e-6))).collect(), weight }
    };
    (0..light.len()).map(answer).collect()
}

/// What the fits around some centres say, summed over a tile and its rim.
struct Tile<'a> {
    light: &'a [Kind],
    guides: &'a [&'a Plane],
    /// Corner in the picture.
    x: usize,
    y: usize,
    /// For every kind of light its three channels and the weights.
    sums: Vec<Vec<f32>>,
}

/// Weighted sums of what the fits of a tile say.
fn tile(light: &[Kind], guides: &[&Plane], x: usize, y: usize, whole: bool) -> Vec<Vec<f32>> {
    let (w, h) = (guides[0].w, guides[0].h);
    let mut t = Tile { light, guides, x, y, sums: vec![vec![0.0; SIDE * SIDE]; light.len() * 4] };
    // Centres sit on one grid for the whole picture.
    let centres = |from: usize, size: usize| (from.div_ceil(STRIDE) * STRIDE..(from + TILE).min(size)).step_by(STRIDE);
    for cy in centres(y, h) {
        for cx in centres(x, w) {
            let around = Around::new(guides, cx, cy);
            (0..light.len()).for_each(|k| t.speak(k, &around));
        }
    }
    if !whole {
        return t.sums;
    }
    // Pixels that look like none of these, on edges mostly, become centres.
    for cy in y..(y + TILE).min(h) {
        for cx in x..(x + TILE).min(w) {
            let at = (cy + RIM - y) * SIDE + cx + RIM - x;
            let missed: Vec<usize> = (0..light.len()).filter(|k| t.sums[4 * k + 3][at] < ENOUGH).collect();
            if !missed.is_empty() {
                let around = Around::new(guides, cx, cy);
                missed.into_iter().for_each(|k| t.speak(k, &around));
            }
        }
    }
    t.sums
}

impl Tile<'_> {
    /// Fit light `k` around a centre and add what the fit says of the window.
    fn speak(&mut self, k: usize, a: &Around) {
        let Kind { part, light: s, count } = &self.light[k];
        let light = [0, 1, 2].map(|c| window(&s.c[c], a.cx, a.cy));
        // Much of a picture has no light of some kind: nothing to fit there.
        let dark = light.iter().flatten().all(|v| !v.gt(Fx8::zero()).any());
        let weight = if dark { a.inside } else { alike(s, tolerance(*part), &a.inside, a.cx, a.cy) };
        let x = &a.x[..3 + self.guides.len()];
        let slopes = if dark {
            Slopes::default()
        } else {
            let count = window(count, a.cx, a.cy);
            solve(x, &from_fn(|i| weight[i] * count[i]), &light, s.var.at(a.cx, a.cy))
        };
        // The centre within the sums, which have a rim.
        let (cx, cy) = (a.cx - self.x as isize + RIM as isize, a.cy - self.y as isize + RIM as isize);
        for (i, (px, py)) in cells().enumerate() {
            let at = (cy + py) as usize * SIDE + (cx + px) as usize;
            let mut put = |c: usize, v: Fx8| {
                let d = &mut self.sums[k * 4 + c][at..at + 8];
                v.mul_add(weight[i], Fx8::load(d)).store(d);
            };
            for c in 0..if dark { 0 } else { 3 } {
                let said = x.iter().zip(&slopes).fold(Fx8::zero(), |v, (x, s)| x[i].mul_add(Fx8::splat(s[c]), v));
                // Beside something very bright a straight line may lead below
                // no light at all, and would take away from what others say.
                put(c, said.max(Fx8::zero()));
            }
            put(3, Fx8::one());
        }
    }
}

/// The window around a centre: regressors, and which pixels exist.
struct Around {
    cx: isize,
    cy: isize,
    x: [Cells; MOST],
    inside: Cells,
}

impl Around {
    fn new(guides: &[&Plane], cx: usize, cy: usize) -> Around {
        let (w, h) = (guides[0].w, guides[0].h);
        let (cx, cy) = (cx as isize, cy as isize);
        let mut a = Around { cx, cy, x: [[Fx8::one(); CELLS]; MOST], inside: [Fx8::zero(); CELLS] };
        let steps = Fx8::from_array([0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
        for (i, (px, py)) in cells().enumerate() {
            a.x[1][i] = (steps + px as f32) * (1.0 / RADIUS as f32);
            a.x[2][i] = Fx8::splat(py as f32 / RADIUS as f32);
            if (0..h as isize).contains(&(cy + py)) {
                let xs = steps + (cx + px) as f32;
                a.inside[i] = (xs.ge(Fx8::zero()) & xs.lt(Fx8::splat(w as f32))).select(Fx8::one(), Fx8::zero());
            }
        }
        for (g, x) in guides.iter().zip(&mut a.x[3..]) {
            let mid = Fx8::splat(g.at(cx, cy));
            *x = window(g, cx, cy).map(|v| v - mid);
        }
        a
    }
}

/// Corners of the vectors of a window, relative to its centre.
#[inline(always)]
fn cells() -> impl Iterator<Item = (isize, isize)> {
    (0..CELLS).map(|i| ((i % VECS * 8) as isize - LEFT as isize, (i / VECS) as isize - RADIUS as isize))
}

#[inline(always)]
fn window(p: &Plane, cx: isize, cy: isize) -> Cells {
    let mut out = [Fx8::zero(); CELLS];
    out.iter_mut().zip(cells()).for_each(|(o, (x, y))| *o = p.load(cx + x, cy + y));
    out
}

/// How much every pixel of a window looks like its centre, by patches of 3x3.
#[inline(always)]
fn alike(s: &Signal, tolerance: f32, inside: &Cells, cx: isize, cy: isize) -> Cells {
    const PATCH: [(isize, isize); 9] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (0, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];
    let vp = Fx8::splat(s.var.at(cx, cy));
    let mut mid = [[Fx8::zero(); 9]; 3];
    for (c, mid) in s.c.iter().zip(&mut mid) {
        *mid = PATCH.map(|(x, y)| Fx8::splat(c.at(cx + x, cy + y)));
    }
    let mut out = *inside;
    for (o, (px, py)) in out.iter_mut().zip(cells()) {
        let mut d2 = Fx8::zero();
        for (c, mid) in s.c.iter().zip(&mid) {
            for (m, (x, y)) in mid.iter().zip(PATCH) {
                let d = c.load(cx + px + x, cy + py + y) - *m;
                d2 = d.mul_add(d, d2);
            }
        }
        let vq = s.var.load(cx + px, cy + py);
        let far = (d2 * (1.0 / 9.0) - (vp + vp.min(vq))) / ((vp + vq) * (tolerance * tolerance) + 1e-12);
        *o = *o * (-far.max(Fx8::zero())).exp();
    }
    out
}

/// Weighted least squares for the three channels of light of variance `var`.
fn solve(x: &[Cells], weight: &Cells, light: &[Cells; 3], var: f32) -> Slopes {
    let n = x.len();
    let mut a = [[0.0f64; MOST]; MOST];
    let mut b = [[0.0f64; 3]; MOST];
    let mut wx = [Fx8::zero(); CELLS];
    for i in 0..n {
        for ((wx, x), w) in wx.iter_mut().zip(&x[i]).zip(weight) {
            *wx = *x * *w;
        }
        // Several products at a time keep the adders busy.
        for (j, x) in x[..=i].chunks(4).enumerate() {
            let mut s = [Fx8::zero(); 4];
            for (c, wx) in wx.iter().enumerate() {
                for (s, x) in s.iter_mut().zip(x) {
                    *s = wx.mul_add(x[c], *s);
                }
            }
            for (a, s) in a[i][4 * j..].iter_mut().zip(&s[..x.len()]) {
                *a = s.sum() as f64;
            }
        }
        let mut s = [Fx8::zero(); 3];
        for (c, wx) in wx.iter().enumerate() {
            for (s, l) in s.iter_mut().zip(light) {
                *s = wx.mul_add(l[c], *s);
            }
        }
        b[i] = s.map(|s| s.sum() as f64);
    }
    let square = b[0].map(|b| (b / a[0][0]).powi(2)).iter().sum::<f64>();
    let damp = DAMP * var as f64 / (square + 1e-12) + FIRM * a[0][0];
    for (i, row) in a.iter_mut().enumerate().skip(1) {
        row[i] += damp;
    }
    // Cholesky; the diagonal holds reciprocals.
    for i in 0..n {
        for j in 0..=i {
            let s = (0..j).fold(a[i][j], |s, k| s - a[i][k] * a[j][k]);
            a[i][j] = if i == j { 1.0 / s.max(1e-12).sqrt() } else { s * a[j][j] };
        }
    }
    for c in 0..3 {
        for i in 0..n {
            b[i][c] = (0..i).fold(b[i][c], |s, k| s - a[i][k] * b[k][c]) * a[i][i];
        }
        for i in (0..n).rev() {
            b[i][c] = (i + 1..n).fold(b[i][c], |s, k| s - a[k][i] * b[k][c]) * a[i][i];
        }
    }
    b.map(|b| b.map(|v| v as f32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash, V3};

    /// Light that is seen directly, by as many samples in every pixel.
    fn even(light: Signal) -> Kind {
        let count = light.var.map(|_| 1.0);
        Kind::new(Part::Air, light, &count)
    }

    /// The channels of light with one guide, where everything is sharp.
    fn clean(light: Kind, guide: &Plane) -> Vec<Plane> {
        let sharp = guide.map(|_| 0.0);
        fit(&[light], &[guide], &sharp).remove(0)
    }

    /// Something very bright and noisy must not put out the light beside it.
    #[test]
    fn no_dark_blocks_beside_a_flame() {
        let (w, h) = (64, 48);
        let flame = |i: usize| (28..36).contains(&(i % w)) && (18..26).contains(&(i / w));
        // Mean and standard deviation: wild within the flame, faint around it.
        let of = |i: usize| if flame(i) { (60.0, 60.0) } else { (1.0, 0.3) };
        let wild = |i: usize| -hash::Rng::new(i as u32).f().max(1e-3).ln() - 1.0;
        let noisy = |i: usize| V3::splat((of(i).0 + of(i).1 * wild(i)).max(0.0));
        let light = Signal::colour(w, h, noisy, |i| 3.0 * of(i).1 * of(i).1);
        let ramp = Plane::from_fn(w, h, |i| (i % w) as f32 * 0.01);
        let out = clean(even(light), &ramp);
        let darkest = (0..w * h).filter(|i| !flame(*i)).map(|i| out[0].at((i % w) as isize, (i / w) as isize)).fold(f32::MAX, f32::min);
        assert!(darkest > 0.3, "darkest {darkest}");
    }

    /// Nor may a speck of sunlight leave a hole beside it.
    #[test]
    fn no_hole_beside_the_sun() {
        let (w, h) = (64, 48);
        let sun = |i: usize| i == 24 * w + 31 || i == 24 * w + 32;
        let noisy = |i: usize| V3::splat(if sun(i) { 1e6 } else { 1.0 + 0.5 * hash::Rng::new(i as u32).f() });
        let light = Signal::colour(w, h, noisy, |i| if sun(i) { 1e12 } else { 0.1 });
        let ramp = Plane::from_fn(w, h, |i| hash::Rng::new(i as u32 + 7).f());
        let out = clean(even(light), &ramp);
        let off = (0..w * h).filter(|i| !sun(*i)).map(|i| out[0].at((i % w) as isize, (i / w) as isize)).fold(f32::MAX, f32::min);
        assert!(off > 0.99, "darkest {off}");
    }

    /// Under even light, blotches wider than a window have to go too.
    #[test]
    fn no_blotches_on_a_wall() {
        let (w, h) = (128, 96);
        let noisy = |i: usize| V3::splat((1.0 + hash::Rng::new(i as u32).gauss()).max(0.0));
        let light = Signal::colour(w, h, noisy, |_| 3.0);
        let wall = Plane::from_fn(w, h, |_| 0.0);
        // Root mean square error of the means over squares of 16 pixels.
        let blotches = |c: &Plane| {
            let p = c.half().half().half().half();
            let mean = (0..48).map(|i| p.at(i % 8, i / 8)).sum::<f32>() / 48.0;
            ((0..48).map(|i| (p.at(i % 8, i / 8) - mean).powi(2)).sum::<f32>() / 48.0).sqrt()
        };
        let light = [even(light)];
        let one = blotches(&level(&light, &[&wall], true)[0].c[0]);
        // A wall far out of focus has none at all.
        let [sharp, soft] = [0.0, 20.0].map(|b| blotches(&fit(&light, &[&wall], &wall.map(|_| b))[0][0]));
        assert!(sharp < 0.75 * one && soft < 0.6 * one, "{sharp} and {soft} of {one}");
    }

    /// Three pixels of four have no samples and only show what might be there.
    /// They have no say in what is.
    #[test]
    fn pixels_without_samples_count_for_nothing() {
        let (w, h) = (64, 48);
        let some = |i: usize| (i % w + i / w * 2) % 4 == 0;
        let noise = |i: usize| hash::Rng::new(i as u32).gauss();
        let shown = |i: usize| V3::splat(if some(i) { 1.0 + 0.1 * noise(i) } else { 1.1 });
        let mean = |count: f32| {
            let light = Signal::colour(w, h, shown, |_| 0.03);
            let count = Plane::from_fn(w, h, |i| if some(i) { 1.0 } else { count });
            let out = clean(Kind::new(Part::Air, light, &count), &Plane::from_fn(w, h, |_| 0.0));
            (0..w * h).map(|i| out[0].pixel(i)).sum::<f32>() / (w * h) as f32
        };
        let (none, one) = (mean(0.0), mean(1.0));
        assert!((none - 1.0).abs() < 0.01 && one > 1.05, "{none}, and {one} if they had one");
    }

    /// Light that follows a guide and rises across the picture, under heavy
    /// noise: both relations must survive, up to the border.
    #[test]
    fn keeps_ramps_and_what_guides_explain() {
        let (w, h, sigma) = (70, 50, 0.3f32);
        let stripe = |i: usize| ((i % w) / 5 % 2) as f32;
        let truth = |i: usize| 1.0 + 0.8 * stripe(i) + (i / w) as f32 * 0.02;
        let noise = |i: usize| hash::Rng::new(i as u32).gauss() * sigma;
        let noisy = |i: usize| V3::splat(truth(i)) + V3::new(noise(3 * i), noise(3 * i + 1), noise(3 * i + 2));
        let light = Signal::colour(w, h, noisy, |_| 3.0 * sigma * sigma);
        let noisy = light.c.clone();
        let out = clean(even(light), &Plane::from_fn(w, h, stripe));
        let error = |c: &[Plane], x: isize, y: isize| (c[0].at(x, y) - truth(y as usize * w + x as usize)).powi(2);
        let mean = |c: &[Plane], rows: std::ops::Range<isize>| {
            let n = (rows.len() * w) as f32;
            rows.flat_map(|y| (0..w as isize).map(move |x| (x, y))).map(|(x, y)| error(c, x, y)).sum::<f32>() / n
        };
        let before = mean(&noisy, 0..h as isize);
        let (all, border) = (mean(&out, 0..h as isize), mean(&out, 0..2));
        assert!(all < before * 0.12, "{before} -> {all}");
        assert!(border < before * 0.25, "{before} -> {border} at the border");
    }
}
