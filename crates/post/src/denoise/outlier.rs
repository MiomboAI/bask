//! Fireflies: single samples that carry far more light than anything around
//! them. Spread by a filter they turn into blotches, so they are first
//! brought down to what their surroundings support.

use super::plane::{all, each, eights, Plane};
use em_base::{par, Fx8, V3};
use em_render::{Frame, Light, Part};
use std::array::from_fn;

/// How many of the brightest samples around a pixel may be a coincidence; the
/// next one is believed.
const RANK: usize = 5;
/// Samples that it takes to tell. The fewer there are to a pixel, the further
/// around it they are looked for, up to so many pixels away.
const ENOUGH: f32 = 75.0;
const FAR: isize = 6;
/// From so far on it will do to look by blocks of 2x2 pixels.
const COARSE: isize = 5;
/// A sample may stand out this much from the one that is believed ...
const GAIN: f32 = 5.0;
/// ... or from the mean brightness around it.
const LEVEL: f32 = 30.0;

/// Kinds of light that the same samples have brought.
struct Sheet<'a> {
    w: usize,
    h: usize,
    light: Vec<&'a Light>,
    /// How bright samples may be by the brightest ones around them.
    believed: Vec<Believed>,
}

/// One value for every pixel, or for every block of 2x2.
struct Believed {
    most: Plane,
    /// Width of the picture, and by how much a place in it is halved.
    w: usize,
    by: u32,
}

impl Believed {
    fn at(&self, i: usize) -> f32 {
        self.most.pixel((i / self.w >> self.by) * self.most.w + (i % self.w >> self.by))
    }
}

impl<'a> Sheet<'a> {
    fn new(w: usize, h: usize, light: Vec<&'a Light>) -> Sheet<'a> {
        let believed = par::map(light.len(), |k| believed(w, h, light[k]));
        Sheet { w, h, light, believed }
    }

    /// Mean brightness of the samples around every pixel, as far as it is
    /// certain. There may be none in most pixels.
    fn around(&self) -> Plane {
        let sure = |(l, b): (&&Light, &Believed), i: usize| {
            let [x, y] = over(l, b.at(i), i);
            (l.mean[i] - l.peak[0][i] * x - l.peak[1][i] * y).strength().max(0.0)
        };
        let [sum, count] = each(self.w, self.h, |i| {
            let n = self.light[0].count[i] as f32;
            if n == 0.0 {
                return [0.0; 2];
            }
            [n * self.light.iter().zip(&self.believed).map(|s| sure(s, i)).sum::<f32>(), n]
        });
        sum.blur(3).with(&count.blur(3), |s, n| s / n.max(1e-6))
    }

    /// By how much the two brightest samples of a pixel are above what is
    /// believed, if it is so bright `around`.
    fn excess(&self, k: usize, around: impl Fn(usize) -> f32, i: usize) -> [f32; 2] {
        over(self.light[k], self.believed[k].at(i).max(LEVEL * around(i)), i)
    }

    fn calm(&self, k: usize, around: impl Fn(usize) -> f32 + Sync) -> Vec<V3> {
        let l = self.light[k];
        all(self.w, self.h, |i| {
            // Most pixels have no samples if there is less than one for each.
            if l.count[i] == 0 {
                return l.mean[i];
            }
            let [x, y] = self.excess(k, &around, i);
            (l.mean[i] - l.peak[0][i] * x - l.peak[1][i] * y).max(V3::ZERO)
        })
    }

    /// Squares of how far the samples of a pixel are from their mean, added up,
    /// now that this has become `calm`. `var` is what the variance of the mean
    /// has been. The excess goes out of the squares as well.
    fn apart(&self, k: usize, around: impl Fn(usize) -> f32, var: &[f32], calm: &[V3], i: usize) -> f32 {
        let (l, n) = (self.light[k], self.light[k].count[i] as f32);
        if n < 1.5 {
            return 0.0;
        }
        let wild: f32 = self.excess(k, around, i).iter().zip(&l.peak).map(|(x, p)| p[i].len2() * (1.0 - (1.0 - x).powi(2))).sum();
        n * (var[i] * (n - 1.0) + l.mean[i].len2() - wild * n - calm[i].len2()).max(0.0)
    }
}

/// By how much single samples of a pixel are above what is believed there, or
/// is brought by its others: the sun between leaves shines on some of the many
/// samples of very few pixels.
fn over(l: &Light, most: f32, i: usize) -> [f32; 2] {
    let others = (l.mean[i] - l.peak[0][i] - l.peak[1][i]).strength();
    let most = (most / l.count[i].max(1) as f32).max(others);
    l.peak.each_ref().map(|p| (1.0 - most / p[i].strength().max(1e-30)).max(0.0))
}

/// The light of a frame without its outliers.
pub struct Calm {
    /// `Air` light, and the variance of its mean.
    pub air: Vec<V3>,
    pub var: Vec<f32>,
    /// That from surfaces, in the order of `Part::LIT`, and squares of how far
    /// the samples of a pixel are from their mean, added up.
    pub lit: [Vec<V3>; Part::LIT.len()],
    pub apart: [Plane; Part::LIT.len()],
}

pub fn calm(f: &Frame) -> Calm {
    let of = |light: Vec<_>| {
        let sheet = Sheet::new(f.w, f.h, light);
        let around = sheet.around();
        (sheet, around)
    };
    // Either kind of light makes the other's sparks more likely to be true.
    let ((air, seen), (from, thrown)) = par::join(|| of(vec![&f.air.light]), || of(f.lit.iter().map(|l| &l.light).collect()));
    let around = |i: usize| seen.pixel(i) + thrown.pixel(i);
    let lit: [Vec<V3>; Part::LIT.len()] = par::array(|k| from.calm(k, around));
    let apart = par::array(|k| Plane::from_fn(f.w, f.h, |i| from.apart(k, around, &f.lit[k].var, &lit[k], i)));
    let mean = air.calm(0, around);
    let var = all(f.w, f.h, |i| {
        let n = f.air.light.count[i] as f32;
        air.apart(0, around, &f.air.var, &mean, i) / (n * (n - 1.0)).max(1.0)
    });
    Calm { air: mean, var, lit, apart }
}

/// How bright a sample may be, by the brightest ones around it.
fn believed(w: usize, h: usize, l: &Light) -> Believed {
    let usual = l.count.iter().sum::<u32>() as f32 / (w * h) as f32;
    let reach = (2..FAR).find(|r| ((2 * r + 1) * (2 * r + 1)) as f32 * usual >= ENOUGH).unwrap_or(FAR);
    let of = |i: usize| l.peak.each_ref().map(|p| p[i].strength() * l.count[i] as f32);
    if reach < COARSE {
        return Believed { most: sixth(&each(w, h, of), reach), w, by: 0 };
    }
    let (bw, bh) = (w.div_ceil(2), h.div_ceil(2));
    let two = each(bw, bh, |b| {
        let (x, y) = (b % bw * 2, b / bw * 2);
        let pixels = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| (x + dx, y + dy));
        let some = pixels.into_iter().filter(|(x, y)| *x < w && *y < h).map(|(x, y)| y * w + x).filter(|i| l.count[*i] > 0);
        some.flat_map(of).fold([0.0f32; 2], |[a, b], v| [a.max(v), b.max(a.min(v))])
    });
    Believed { most: sixth(&two, reach / 2), w, by: 1 }
}

/// `GAIN` times the brightest but `RANK` of the `peaks` as far as `reach` around
/// every place.
fn sixth(peaks: &[Plane; 2], reach: isize) -> Plane {
    let (w, h) = (peaks[0].w, peaks[0].h);
    // First along the rows, then across them.
    let rows: [Plane; RANK + 1] = eights(w, h, |x, y| {
        let mut top = [Fx8::zero(); RANK + 1];
        for p in peaks {
            for dx in -reach..=reach {
                let mut v = p.load(x + dx, y);
                for t in &mut top {
                    (*t, v) = (t.max(v), t.min(v));
                }
            }
        }
        top
    });
    let [most] = eights(w, h, |x, y| {
        let row = |dy: isize| rows.each_ref().map(|p| p.load(x, y + dy));
        [(1 - reach..=reach).fold(row(-reach), |top, dy| brightest(&top, &row(dy)))[RANK] * GAIN]
    });
    most
}

/// The first of two lists together, each in falling order: a value is the k-th of
/// all if i of the one are no less, and k - i of the other.
#[inline(always)]
fn brightest<const N: usize>(a: &[Fx8; N], b: &[Fx8; N]) -> [Fx8; N] {
    from_fn(|k| (0..k).fold(a[k].max(b[k]), |most, i| most.max(a[i].min(b[k - 1 - i]))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One wild sample must go, and with it the variance it brought. A lamp
    /// that fills several pixels must stay as it is, and so must the sun where
    /// it shows between leaves in a single one.
    #[test]
    fn sparks_go_and_lamps_stay() {
        let (w, h) = (32, 24);
        let mut f = Frame::new(w, h);
        let l = &mut f.air.light;
        l.count.fill(8);
        let at = |x: usize, y: usize| y * w + x;
        for i in 0..w * h {
            let lamp = (20..23).contains(&(i % w)) && (10..13).contains(&(i / w));
            let v = V3::splat(if lamp { 500.0 } else { 1.0 });
            l.mean[i] = v;
            l.peak.iter_mut().for_each(|p| p[i] = v * (1.0 / 8.0));
        }
        // One of the eight samples is 4000 instead of 1.
        let spark = at(6, 6);
        let mean = 4007.0 / 8.0;
        l.mean[spark] = V3::splat(mean);
        l.peak[0][spark] = V3::splat(500.0);
        let square = (4000.0f32 * 4000.0 + 7.0) / 8.0;
        f.air.var[spark] = 3.0 * (square - mean * mean) / 7.0;
        // Four of sixty-four samples meet the sun.
        let sun = at(26, 18);
        l.count[sun] = 64;
        l.mean[sun] = V3::splat((4.0 * 1e6 + 60.0) / 64.0);
        l.peak.iter_mut().for_each(|p| p[sun] = V3::splat(1e6 / 64.0));
        let whole = l.mean[sun].x;
        let Calm { air: mean, var, .. } = calm(&f);
        assert_eq!(mean[sun].x, whole);
        assert!(mean[spark].x < 8.0, "spark left at {}", mean[spark].x);
        assert!(var[spark] < 60.0, "variance left at {}", var[spark]);
        assert_eq!(mean[at(21, 11)].x, 500.0);
        assert_eq!(mean[at(20, 10)].x, 500.0);
    }

    /// A sample is not wild for being the only one around: it is measured by
    /// what others have brought, not by how many pixels there are.
    #[test]
    fn few_samples_are_no_sparks() {
        let (w, h) = (32, 24);
        let bright = 12 * w + 16;
        let left = |every: usize| {
            let mut f = Frame::new(w, h);
            let l = &mut f.lit[0].light;
            for i in (0..w * h).filter(|i| (i % w + i / w * 2) % every == 0) {
                let v = V3::splat(if i == bright { 20.0 } else { 1.0 });
                (l.count[i], l.mean[i], l.peak[0][i]) = (1, v, v);
            }
            calm(&f).lit[0][bright].x
        };
        assert_eq!([1, 4].map(left), [20.0; 2]);
    }
}
