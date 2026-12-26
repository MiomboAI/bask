//! Light from surfaces, by the squares of pixels that share it. Where every
//! pixel has paths of its own the squares are the pixels.

use em_base::{par, V3};
use em_render::{Frame, Light, Part};
use std::borrow::Cow;

/// The kinds of light that come from surfaces.
pub const LIT: [Part; 2] = [Part::Body, Part::Gloss];

pub struct Lit<'f> {
    pub w: usize,
    pub h: usize,
    /// By kind, the light and the reflectance that it has met.
    pub light: [Cow<'f, Light>; LIT.len()],
    pub met: [Cow<'f, [V3]>; LIT.len()],
    /// What the paths have met first, as in `Frame`.
    pub item: Cow<'f, [u32]>,
    pub pos: Cow<'f, [V3]>,
}

impl<'f> Lit<'f> {
    pub fn new(f: &'f Frame) -> Lit<'f> {
        let (side, met) = (f.side, &f.guides.met);
        if side == 1 {
            return Lit {
                w: f.w,
                h: f.h,
                light: LIT.map(|part| Cow::Borrowed(&f.light[part as usize])),
                met: met.each_ref().map(|m| Cow::Borrowed(&m[..])),
                item: Cow::Borrowed(&f.item),
                pos: Cow::Borrowed(&f.pos),
            };
        }
        let (w, h) = (f.w.div_ceil(side), f.h.div_ceil(side));
        let near = |k: usize, n: usize| k * side..((k + 1) * side).min(n);
        let square = |s: usize| near(s / w, f.h).flat_map(move |y| near(s % w, f.w).map(move |x| y * f.w + x));
        // One that a path went through, for all that it has met.
        let through = |s: usize| square(s).find(|i| f.light[Part::Body as usize].count[*i] > 0).unwrap_or(s / w * side * f.w + s % w * side);
        let light = LIT.map(|part| {
            let l = &f.light[part as usize];
            let count = all(w, h, |s| square(s).map(|i| l.count[i]).sum::<u32>());
            // Of all paths together a pixel has brought so much.
            let part = |s: usize, i: usize| l.count[i] as f32 / count[s].max(1) as f32;
            let mean = all(w, h, |s| square(s).fold(V3::ZERO, |sum, i| sum + l.mean[i] * part(s, i)));
            let peaks = all(w, h, |s| {
                let mut two = [V3::ZERO; 2];
                for (i, p) in square(s).flat_map(|i| l.peak.iter().map(move |p| (i, p))) {
                    let mut v = p[i] * part(s, i);
                    for t in &mut two {
                        if v.luma() > t.luma() {
                            std::mem::swap(&mut v, t);
                        }
                    }
                }
                two
            });
            let peak = [0, 1].map(|k| peaks.iter().map(|p| p[k]).collect());
            Cow::Owned(Light { count, mean, peak })
        });
        let count = |i: usize| f.light[Part::Body as usize].count[i] as f32;
        let mean = |m: &Vec<V3>| {
            all(w, h, |s| {
                let (sum, n) = square(s).fold((V3::ZERO, 0.0), |(sum, n), i| (sum + m[i] * count(i), n + count(i)));
                sum * (1.0 / n.max(1.0))
            })
        };
        Lit {
            w,
            h,
            light,
            met: met.each_ref().map(|m| Cow::Owned(mean(m))),
            item: Cow::Owned(all(w, h, |s| f.item[through(s)])),
            pos: Cow::Owned(all(w, h, |s| f.pos[through(s)])),
        }
    }
}

/// A value for every pixel of a picture.
pub fn all<T: Send>(w: usize, h: usize, of: impl Fn(usize) -> T + Sync) -> Vec<T> {
    par::map(h, |y| (y * w..(y + 1) * w).map(&of).collect::<Vec<_>>()).into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two paths of a square went through different pixels, and one of them
    /// has met a glint; the other two pixels have no light of their own.
    #[test]
    fn squares_share_their_paths() {
        let mut f = Frame { side: 2, ..Frame::new(6, 4) };
        let (a, b) = (2 * 6 + 2, 3 * 6 + 3);
        for (i, v) in [(a, 1.0), (b, 9.0)] {
            let l = &mut f.light[Part::Gloss as usize];
            l.count[i] = 1;
            l.mean[i] = V3::splat(v);
            l.peak[0][i] = V3::splat(v);
            f.light[Part::Body as usize].count[i] = 1;
            f.guides.met[1][i] = V3::splat(0.1 * v);
            f.item[i] = 7;
        }
        let lit = Lit::new(&f);
        let (gloss, s) = (&lit.light[1], 3 + 1);
        assert_eq!((lit.w, lit.h, gloss.count[s], lit.item[s]), (3, 2, 2, 7));
        assert_eq!(gloss.mean[s], V3::splat(5.0));
        assert_eq!([gloss.peak[0][s], gloss.peak[1][s]], [V3::splat(4.5), V3::splat(0.5)]);
        assert!((lit.met[1][s].x - 0.5).abs() < 1e-6);
        assert_eq!((gloss.count[0], gloss.mean[0]), (0, V3::ZERO));
    }
}
