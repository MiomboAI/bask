//! First-order regression. On a sparse grid of centres the light of a window
//! is fitted by a linear function of position and guides, every pixel
//! weighted by how much its light looks like the centre's. Each fit then
//! speaks for its whole window and the answers are averaged, so that one fit
//! serves many pixels. Pixels that look like none of the centres get a fit of
//! their own.
//!
//! A plain mean flattens gradients and loses what the guides explain; a
//! linear fit keeps both.

use super::plane::{self, Plane};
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

/// Distance between centres, and the same for a quick look, in which fewer
/// pixels than these have light of their own.
const STRIDE: usize = 3;
const WIDER: usize = 5;
const SPARSE: f32 = 0.4;
/// Rows of a window above and below its centre.
const RADIUS: usize = 6;
const ROWS: usize = 2 * RADIUS + 1;
/// Its columns: whole vectors, so slightly off centre.
const LEFT: usize = 8;
const VECS: usize = 2;
const WIDE: usize = 8 * VECS;
const CELLS: usize = ROWS * VECS;
/// One value for every pixel of a window.
type Cells = [Fx8; CELLS];

/// Centres are handled in tiles, which write a rim outside their own pixels.
const TILE: usize = 48;
const RIM: usize = 8;
const SIDE: usize = TILE + 2 * RIM;

/// Regressors: one, two for position, then the guides.
const MOST: usize = 9;
/// The same and three channels of light.
const ALL: usize = MOST + 3;
type Slopes = [[Fx8; 3]; MOST];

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
    par::map(light.len(), |k| clean[k].c.iter().zip(&light[k].light.c).map(|(c, seen)| c.within(seen, NEAR)).collect())
}

/// What the fits say of one kind of light: three channels, and the weight of
/// the answers that went into every pixel.
struct Answer {
    c: Vec<Plane>,
    weight: Plane,
}

/// Fits at one size, put right by those at `deeper` smaller ones.
fn pyramid(light: &[Kind], guides: &[&Plane], blur: &Plane, deeper: usize, whole: bool) -> Vec<Answer> {
    if deeper == 0 {
        return level(light, guides, whole);
    }
    // What a smaller picture says, and how much of it may be taken over. It does
    // not wait for the larger one.
    let smaller = || {
        let light = par::map(light.len(), |k| light[k].half());
        let guides = par::map(guides.len(), |k| guides[k].half());
        // In its own pixels, which are twice as wide.
        let blur = blur.half().map(|b| 0.5 * b);
        let free = blur.map(|b| CHANGE[0] + (CHANGE[1] - CHANGE[0]) * (b - 0.5).clamp(0.0, 1.0));
        let coarse = pyramid(&light, &guides.iter().collect::<Vec<_>>(), &blur, deeper - 1, false);
        let most = par::map(light.len(), |k| {
            let noise = light[k].light.var.with(&coarse[k].weight, |v, w| (v * (1.0 / 3.0)).sqrt() * (w * (1.0 / ENOUGH)).min(1.0));
            noise.with(&free, |n, f| n * f)
        });
        (coarse, most)
    };
    let (mut fine, (coarse, most)) = par::join(|| level(light, guides, whole), smaller);
    let all = fine.iter_mut().zip(&coarse).zip(&most).flat_map(|((f, c), most)| f.c.iter_mut().zip(&c.c).map(move |(f, c)| (f, c, most)));
    par::map_into(all.collect(), |_, (fine, coarse, most): (&mut Plane, &Plane, &Plane)| fine.settle(coarse, most));
    fine
}

/// Fits at one size. If it is the `whole` answer, no pixel goes without.
fn level(light: &[Kind], guides: &[&Plane], whole: bool) -> Vec<Answer> {
    let (w, h) = (guides[0].w, guides[0].h);
    let tx = w.div_ceil(TILE);
    let some = light.iter().map(|k| k.count.mean()).fold(1.0, f32::min);
    let stride = if some < SPARSE { WIDER } else { STRIDE };
    let tiles = par::map(tx * h.div_ceil(TILE), |t| tile(light, guides, [t % tx * TILE, t / tx * TILE], stride, whole));
    // Tiles overlap by their rims; they are added in fixed order, so that the
    // sum does not depend on the threads.
    let mut all: Vec<Plane> = (0..4 * light.len()).map(|_| Plane::new(w, h)).collect();
    plane::rows(&mut all, |y, rows| {
        for (t, tile) in tiles.iter().enumerate() {
            let (x0, y0) = (t % tx * TILE, t / tx * TILE);
            if y + RIM < y0 || y >= y0 + TILE + RIM {
                continue;
            }
            let (a, b) = (x0.saturating_sub(RIM), (x0 + TILE + RIM).min(w));
            for (row, sums) in rows.iter_mut().zip(tile) {
                let from = &sums[(y + RIM - y0) * SIDE + a + RIM - x0..];
                row[a..b].iter_mut().zip(from).for_each(|(d, s)| *d += s);
            }
        }
        for kind in rows.chunks_mut(4) {
            let (weight, light) = kind.split_last_mut().expect("three channels and the weight");
            light.iter_mut().for_each(|c| c.iter_mut().zip(&**weight).for_each(|(v, w)| *v /= w.max(1e-6)));
        }
    });
    let mut all = all.into_iter();
    let mut answer = |_| Answer { c: all.by_ref().take(3).collect(), weight: all.next().expect("one for each kind") };
    (0..light.len()).map(&mut answer).collect()
}

/// What the fits around some centres say, summed over a tile and its rim.
struct Tile<'a> {
    light: &'a [Kind],
    /// Corner in the picture.
    x: usize,
    y: usize,
    /// For every kind of light its three channels and the weights.
    sums: Vec<Vec<f32>>,
}

/// Weighted sums of what the fits of a tile say, whose centres are `stride` apart.
fn tile(light: &[Kind], guides: &[&Plane], [x, y]: [usize; 2], stride: usize, whole: bool) -> Vec<Vec<f32>> {
    let (w, h) = (guides[0].w, guides[0].h);
    let mut t = Tile { light, x, y, sums: vec![vec![0.0; SIDE * SIDE]; light.len() * 4] };
    // Centres sit on one grid for the whole picture.
    let centres = |from: usize, size: usize| (from.div_ceil(stride) * stride..(from + TILE).min(size)).step_by(stride);
    for cy in centres(y, h) {
        for cx in centres(x, w) {
            let mut around = Around::new(guides, cx, cy);
            (0..light.len()).for_each(|k| t.speak(k, &mut around));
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
                let mut around = Around::new(guides, cx, cy);
                missed.into_iter().for_each(|k| t.speak(k, &mut around));
            }
        }
    }
    t.sums
}

impl Tile<'_> {
    /// Fit light `k` around a centre and add what the fit says of the window.
    fn speak(&mut self, k: usize, a: &mut Around) {
        let Kind { part, light: s, count } = &self.light[k];
        for (c, light) in s.c.iter().zip(&mut a.x[MOST..]) {
            *light = window(c, a.cx, a.cy);
        }
        // Much of a picture has no light of some kind: nothing to fit there.
        let lit = a.x[MOST..].iter().flatten().fold(Fx8::zero(), |most, v| most.max(*v)).gt(Fx8::zero()).any();
        let (mut weight, mut slopes) = (a.inside, [[Fx8::zero(); 3]; MOST]);
        if lit {
            weight = alike(s, tolerance(*part), &a.inside, a.cx, a.cy);
            let count = window(count, a.cx, a.cy);
            slopes = solve(&a.x, &from_fn(|i| weight[i] * count[i]), s.var.at(a.cx, a.cy));
        }
        // The centre within the sums, which have a rim.
        let (cx, cy) = (a.cx as usize + RIM - self.x, a.cy as usize + RIM - self.y);
        let mut sums = self.sums[4 * k..].iter_mut();
        let [r, g, b, all] = from_fn(|_| sums.next().expect("four for each kind"));
        for y in 0..ROWS {
            let at = (cy + y - RADIUS) * SIDE + cx - LEFT;
            let [r, g, b, all] = [&mut *r, &mut *g, &mut *b, &mut *all].map(|s| s[at..].first_chunk_mut::<WIDE>().expect("a rim as wide as a window"));
            for v in 0..VECS {
                let (i, w) = (y * VECS + v, weight[y * VECS + v]);
                let add = |d: &mut [f32; WIDE], v: Fx8, x: usize| v.mul_add(w, Fx8::load(&d[x..])).store(&mut d[x..]);
                add(all, Fx8::one(), 8 * v);
                if lit {
                    let mut said = [Fx8::zero(); 3];
                    for (x, slope) in a.x.iter().zip(&slopes) {
                        said = from_fn(|c| x[i].mul_add(slope[c], said[c]));
                    }
                    // Beside something very bright a straight line may lead below
                    // no light at all, and would take away from what others say.
                    let said = said.map(|s| s.max(Fx8::zero()));
                    add(r, said[0], 8 * v);
                    add(g, said[1], 8 * v);
                    add(b, said[2], 8 * v);
                }
            }
        }
    }
}

/// The window around a centre: regressors with the light that they are to
/// explain, and which pixels exist.
struct Around {
    cx: isize,
    cy: isize,
    x: [Cells; ALL],
    inside: Cells,
}

impl Around {
    fn new(guides: &[&Plane], cx: usize, cy: usize) -> Around {
        let (w, h) = (guides[0].w, guides[0].h);
        let (cx, cy) = (cx as isize, cy as isize);
        let mut a = Around { cx, cy, x: [[Fx8::zero(); CELLS]; ALL], inside: [Fx8::zero(); CELLS] };
        let steps = Fx8::from_array([0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
        for i in 0..CELLS {
            let (px, py) = ((i % VECS * 8) as f32 - LEFT as f32, (i / VECS) as isize - RADIUS as isize);
            a.x[0][i] = Fx8::one();
            a.x[1][i] = (steps + px) * (1.0 / RADIUS as f32);
            a.x[2][i] = Fx8::splat(py as f32 / RADIUS as f32);
            if (0..h as isize).contains(&(cy + py)) {
                let xs = steps + (cx as f32 + px);
                a.inside[i] = (xs.ge(Fx8::zero()) & xs.lt(Fx8::splat(w as f32))).select(Fx8::one(), Fx8::zero());
            }
        }
        for (g, x) in guides.iter().zip(&mut a.x[3..MOST]) {
            let mid = Fx8::splat(g.at(cx, cy));
            *x = window(g, cx, cy).map(|v| v - mid);
        }
        a
    }
}

#[inline(always)]
fn window(p: &Plane, cx: isize, cy: isize) -> Cells {
    let mut out = [Fx8::zero(); CELLS];
    for y in 0..ROWS {
        let row: &[f32; WIDE] = p.row(cx - LEFT as isize, cy + y as isize - RADIUS as isize);
        (0..VECS).for_each(|v| out[y * VECS + v] = Fx8::load(&row[8 * v..]));
    }
    out
}

/// How much every pixel of a window looks like its centre, by patches of 3x3.
#[inline(always)]
fn alike(s: &Signal, tolerance: f32, inside: &Cells, cx: isize, cy: isize) -> Cells {
    let (left, top) = (cx - LEFT as isize, cy - RADIUS as isize);
    let mut d2 = [Fx8::zero(); CELLS];
    for c in &s.c {
        let mid: [[Fx8; 3]; 3] = from_fn(|j| c.row::<3>(cx - 1, cy + j as isize - 1).map(Fx8::splat));
        for y in 0..ROWS {
            let rows: [&[f32; WIDE + 8]; 3] = from_fn(|j| c.row(left - 1, top + (y + j) as isize - 1));
            for v in 0..VECS {
                // Several sums at a time keep the adders busy.
                let [a, b, c] = from_fn(|j| {
                    (0..3).fold(Fx8::zero(), |sum, i| {
                        let d = Fx8::load(&rows[j][8 * v + i..]) - mid[j][i];
                        d.mul_add(d, sum)
                    })
                });
                d2[y * VECS + v] += a + b + c;
            }
        }
    }
    let vp = Fx8::splat(s.var.at(cx, cy));
    let var = window(&s.var, cx, cy);
    from_fn(|i| {
        let far = (d2[i] * (1.0 / 9.0) - (vp + vp.min(var[i]))) / ((vp + var[i]) * (tolerance * tolerance) + 1e-12);
        inside[i] * (-far.max(Fx8::zero())).exp()
    })
}

/// Weighted least squares for the three channels of light of variance `var`,
/// which come after the regressors.
fn solve(x: &[Cells; ALL], weight: &Cells, var: f32) -> Slopes {
    // Rows of the equations with their right sides. They are symmetric, and
    // what lies left of the diagonal is not needed.
    let mut a = [[0.0f64; ALL]; MOST];
    for (i, row) in a.iter_mut().enumerate() {
        let wx: Cells = from_fn(|c| x[i][c] * weight[c]);
        match i / 4 {
            0 => products::<12>(&wx, x, row),
            1 => products::<8>(&wx, x, row),
            _ => products::<4>(&wx, x, row),
        }
    }
    let square = a[0][MOST..].iter().map(|b| (b / a[0][0]).powi(2)).sum::<f64>();
    let damp = DAMP * var as f64 / (square + 1e-12) + FIRM * a[0][0];
    for (i, row) in a.iter_mut().enumerate().skip(1) {
        row[i] += damp;
    }
    // Elimination, by whole rows; `one` divided by the diagonal is kept.
    let mut one = [0.0; MOST];
    for i in 0..MOST {
        let (done, rest) = a.split_at_mut(i + 1);
        let row = &done[i];
        one[i] = 1.0 / row[i].max(1e-12);
        for (j, below) in rest.iter_mut().enumerate() {
            let k = row[i + 1 + j] * one[i];
            below.iter_mut().zip(row).for_each(|(b, r)| *b -= k * r);
        }
    }
    // Then back from the last, which leaves its answer on the right.
    for i in (0..MOST).rev() {
        let (above, row) = a.split_at_mut(i);
        let right: &mut [f64; 3] = row[0].last_chunk_mut().expect("three channels");
        right.iter_mut().for_each(|b| *b *= one[i]);
        for above in above {
            let k = above[i];
            above[MOST..].iter_mut().zip(&*right).for_each(|(b, r)| *b -= k * r);
        }
    }
    a.map(|row| from_fn(|c| Fx8::splat(row[MOST + c] as f32)))
}

/// Products of a column with the last `N` of all, added up.
#[inline(always)]
fn products<const N: usize>(wx: &Cells, x: &[Cells; ALL], to: &mut [f64; ALL]) {
    let with: &[Cells; N] = x.last_chunk().expect("no more than all");
    let mut s = [Fx8::zero(); N];
    for c in 0..CELLS {
        for k in 0..N {
            s[k] = wx[c].mul_add(with[k][c], s[k]);
        }
    }
    for (to, s) in to[ALL - N..].chunks_exact_mut(4).zip(s.chunks_exact(4)) {
        to.iter_mut().zip(Fx8::sums([s[0], s[1], s[2], s[3]])).for_each(|(to, s)| *to = s as f64);
    }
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
