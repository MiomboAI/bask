//! Bright light that only few paths come upon, by a way that does not say where
//! else on the film it would show: a lamp in a drop that a smear on the glass
//! has scattered on its way, or the sun by way of mist.
//!
//! Left where it was found each find is a dot, and those that say where else
//! they show are for `sparks`. What came by such a way is spread evenly over
//! what lies around it, though, or more paths would have come upon it in one
//! place than in the next. So these finds are shared with the pixels around
//! that show the same surface: with the more of them the rarer they are, until
//! some dozens as bright have come together. A pixel that has found much more of
//! it than those around has a reason to, and keeps it; and where many paths find
//! some, more of them will do.

use crate::frame::Frame;
use em_base::{par, V3};

/// Finds to bring together.
pub const ENOUGH: f32 = 40.0;
/// How far to look for them, in pixels. As fewer are shared the farther each has
/// to go, no pixel is ever told of many more than that.
const REACHES: [usize; 14] = [1, 2, 3, 5, 8, 12, 18, 26, 38, 56, 80, 115, 160, 220];
/// Standard deviations, and finds, by which a pixel that keeps its own has more
/// than those around it.
const MORE: [f32; 2] = [4.0, 3.0];
/// Share of the samples from which on they are not rare.
pub const OFTEN: f32 = 0.05;
/// The same surface: depth in powers of two, and cosine between the normals.
const DEPTH: f32 = 0.12;
const NORMAL: f32 = 0.85;

/// What the finds of one pixel add to its mean.
#[derive(Copy, Clone, Default)]
pub struct Stray {
    pub light: V3,
    /// Sum of their squares.
    pub squares: f32,
    pub count: f32,
}

impl Stray {
    /// Another find.
    pub fn add(&mut self, light: V3) {
        self.join(&Stray { light, squares: light.len2(), count: 1.0 });
    }

    pub fn join(&mut self, more: &Stray) {
        self.light += more.light;
        self.squares += more.squares;
        self.count += more.count;
    }

    pub fn scaled(&self, k: f32) -> Stray {
        Stray { light: self.light * k, squares: self.squares * k * k, count: self.count }
    }

    /// About as bright as the brightest of its finds.
    pub fn brightest(&self) -> V3 {
        self.light * (self.bright() / self.light.len().max(1e-30)).min(1.0)
    }

    /// How bright its finds are, by those that bring most of the light.
    fn bright(&self) -> f32 {
        self.squares / self.light.len().max(1e-30)
    }

    /// How many finds as bright as that it would take.
    fn times(&self) -> f32 {
        self.light.len2() / self.squares.max(1e-30)
    }
}

/// What rectangles of the picture hold, from sums over all that lies to the left
/// and above.
struct Sums {
    w: usize,
    h: usize,
    upto: Vec<f64>,
}

impl Sums {
    fn new(w: usize, h: usize, of: impl Fn(usize) -> f32) -> Sums {
        let mut upto = vec![0.0; (w + 1) * (h + 1)];
        for y in 0..h {
            let mut row = 0.0;
            for x in 0..w {
                row += of(y * w + x) as f64;
                upto[(y + 1) * (w + 1) + x + 1] = upto[y * (w + 1) + x + 1] + row;
            }
        }
        Sums { w, h, upto }
    }

    /// What there is up to `reach` to each side of a pixel, and how many pixels
    /// that is.
    fn near(&self, (x, y): (usize, usize), reach: usize) -> (f32, f32) {
        let span = |i: usize, n: usize| (i.saturating_sub(reach), (i + reach + 1).min(n));
        let ((x0, x1), (y0, y1)) = (span(x, self.w), span(y, self.h));
        let at = |x: usize, y: usize| self.upto[y * (self.w + 1) + x];
        ((at(x1, y1) - at(x0, y1) - at(x1, y0) + at(x0, y0)) as f32, ((x1 - x0) * (y1 - y0)) as f32)
    }
}

/// How far to share what each pixel has found, and which pixels already find
/// strays so often that they keep their own without receiving others' spread.
fn reaches(strays: &[Stray], f: &Frame) -> (Vec<usize>, Vec<bool>) {
    let mut reach = vec![0; strays.len()];
    let mut common = vec![false; strays.len()];
    let class: Vec<Option<i32>> = strays.iter().map(|s| Some(s.bright()).filter(|b| *b > 0.0).map(|b| (b.log2() * 0.5).floor() as i32)).collect();
    let of = |of: &dyn Fn(i32) -> bool, px: usize, v: fn(&Stray) -> f32| if class[px].is_some_and(of) { v(&strays[px]) } else { 0.0 };
    let mut classes: Vec<i32> = class.iter().flatten().copied().collect();
    classes.sort_unstable();
    classes.dedup();
    for c in classes {
        let light = Sums::new(f.w, f.h, |px| of(&|o| o <= c, px, |s| s.light.len()));
        let finds = Sums::new(f.w, f.h, |px| of(&|o| o >= c, px, Stray::times));
        for px in (0..strays.len()).filter(|px| class[*px] == Some(c)) {
            let (s, at) = (&strays[px], (px % f.w, px / f.w));
            let far = REACHES.into_iter().find(|r| light.near(at, *r).0 >= ENOUGH * s.bright()).unwrap_or(REACHES[REACHES.len() - 1]);
            let (all, pixels) = finds.near(at, far);
            let usual = ((all - s.times()) / (pixels - 1.0).max(1.0)).max(0.0);
            let often = usual > OFTEN * f.air.light.count[px] as f32;
            let stays = often || s.times() > usual + MORE[0] * usual.sqrt() + MORE[1];
            common[px] = often;
            reach[px] = if stays { 0 } else { far };
        }
    }
    (reach, common)
}

/// Share the finds of all pixels out in the picture `f`.
pub fn spread(strays: &[Stray], f: &mut Frame) {
    let (w, h) = (f.w, f.h);
    let (reach, common) = reaches(strays, f);
    const ROWS: usize = 32;
    // Every band of rows gathers what its finds come to, those rows beyond it
    // included that they reach.
    let bands = par::map(h.div_ceil(ROWS), |k| {
        let (first, last) = (k * ROWS, ((k + 1) * ROWS).min(h));
        let found = || (first * w..last * w).filter(|px| strays[*px].count > 0.0);
        let Some(most) = found().map(|px| reach[px]).max() else { return (0, vec![]) };
        let top = first.saturating_sub(most);
        let mut sums = vec![Stray::default(); ((last + most).min(h) - top) * w];
        for px in found() {
            share(f, &common, px, reach[px], |q, part| sums[q - top * w].join(&strays[px].scaled(part)));
        }
        (top, sums)
    });
    for (top, sums) in bands {
        for (k, s) in sums.iter().enumerate().filter(|(_, s)| s.count > 0.0) {
            f.air.add_spread(top * w + k, s.light, s.squares);
        }
    }
}

/// Tell `to` which part of what the pixel `px` has found goes to which pixels up
/// to `reach` away: all of it in the end.
fn share(f: &Frame, common: &[bool], px: usize, reach: usize, mut to: impl FnMut(usize, f32)) {
    if reach == 0 {
        return to(px, 1.0);
    }
    let (x, y) = (px % f.w, px / f.w);
    let g = &f.guides;
    let normal = g.normal[px].norm();
    let edge = ((reach + 1) * (reach + 1)) as f32;
    let part = |qx: usize, qy: usize| {
        let q = qy * f.w + qx;
        let far = (qx.abs_diff(x).pow(2) + qy.abs_diff(y).pow(2)) as f32;
        let alike = || !common[q] && f.item[q] == f.item[px] && (g.depth[q] - g.depth[px]).abs() < DEPTH && g.normal[q].norm().dot(normal) > NORMAL;
        if far < edge && (q == px || alike()) { 1.0 - far / edge } else { 0.0 }
    };
    let span = |i: usize, n: usize| i.saturating_sub(reach)..(i + reach + 1).min(n);
    let all: f32 = span(y, f.h).flat_map(|qy| span(x, f.w).map(move |qx| (qx, qy))).map(|(qx, qy)| part(qx, qy)).sum();
    for qy in span(y, f.h) {
        for qx in span(x, f.w) {
            let p = part(qx, qy);
            if p > 0.0 {
                to(qy * f.w + qx, p / all);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{Guides, Seen};
    use em_base::hash::Rng;

    const SIDE: usize = 400;

    /// A plain wall that every pixel has sent 16 samples to, and on its right
    /// half another thing.
    fn wall() -> Frame {
        let n = SIDE * SIDE;
        let guides = Guides { normal: vec![V3::Z; n], ..Guides::new(n) };
        let mut f = Frame { w: SIDE, h: SIDE, air: Seen::new(n), guides, item: (0..n).map(|i| (i % SIDE * 2 / SIDE) as u32).collect(), ..Frame::default() };
        f.air.light.count.fill(16);
        f
    }

    fn found(light: f32) -> Stray {
        let mut s = Stray::default();
        s.add(V3::splat(light));
        s
    }

    fn all(v: &[V3]) -> f32 {
        v.iter().map(|c| c.x).sum()
    }

    #[test]
    fn lone_finds_are_an_even_light_in_the_end() {
        // One find on every so many pixels, on the left half only.
        for rare in [30, 3000] {
            let (mut f, mut r) = (wall(), Rng::new(3));
            let mut strays = vec![Stray::default(); SIDE * SIDE];
            let finds = SIDE * SIDE / 2 / rare;
            for _ in 0..finds {
                let (x, y) = ((r.f() * 0.5 * SIDE as f32) as usize, (r.f() * SIDE as f32) as usize);
                strays[y.min(SIDE - 1) * SIDE + x].add(V3::ONE);
            }
            spread(&strays, &mut f);
            let light = &f.air.light.mean;
            assert!((all(light) / finds as f32 - 1.0).abs() < 1e-3, "{} of {finds}", all(light));
            // What it would be if it had been shared by all of them.
            let even = 1.0 / rare as f32;
            let most = light.iter().map(|c| c.x).fold(0.0, f32::max);
            assert!(most < 3.0 * even, "{most} where {even} would be even");
            assert!(light.iter().enumerate().all(|(i, c)| i % SIDE < SIDE / 2 || c.x == 0.0), "some went to another thing");
        }
    }

    #[test]
    fn a_bright_find_among_faint_ones_goes_farther_than_they_do() {
        let mut f = wall();
        let mut strays: Vec<_> = (0..SIDE * SIDE).map(|i| if i % 31 == 0 { found(0.05) } else { Stray::default() }).collect();
        strays[200 * SIDE + 90] = found(500.0);
        spread(&strays, &mut f);
        let most = f.air.light.mean.iter().map(|c| c.x).fold(0.0, f32::max);
        assert!(most < 0.05, "{most}");
    }

    #[test]
    fn what_a_pixel_finds_again_and_again_stays() {
        let mut f = wall();
        let mut strays = vec![Stray::default(); SIDE * SIDE];
        let glint = 200 * SIDE + 90;
        (0..12).for_each(|_| strays[glint].add(V3::ONE));
        spread(&strays, &mut f);
        assert_eq!(f.air.light.mean[glint], V3::splat(12.0));
    }

    /// Pixels that already find strays often keep their own without receiving
    /// spread from sparser neighbours across the boundary.
    #[test]
    fn rare_strays_do_not_spill_into_common_pixels() {
        let mut f = wall();
        let mut strays = vec![Stray::default(); SIDE * SIDE];
        // Dense region on the left quarter of the same surface (`item == 0`).
        for y in 150..250 {
            for x in 40..100 {
                for _ in 0..4 {
                    strays[y * SIDE + x].add(V3::ONE);
                }
            }
        }
        // One rare stray just outside that dense region on the same surface.
        let outside = 200 * SIDE + 104;
        strays[outside].add(V3::splat(4.0));
        spread(&strays, &mut f);
        let border = f.air.light.mean[200 * SIDE + 99].x;
        assert!((border - 4.0).abs() < 1e-4, "common border got {border} instead of 4.0");
        assert!(f.air.light.mean[outside].x < 1.0, "rare stray was not shared outside: {}", f.air.light.mean[outside].x);
    }
}
