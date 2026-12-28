//! The light of whole regions, as two frames show it.
//!
//! When the shadow of something passes, all that it falls on is darker for a
//! frame or two. As few samples as a pixel has, neither it nor a patch around it
//! can tell that from chance, and the frames before and after would wash the
//! shadow out. But a region has hundreds of samples, and all of them say so.

use super::motion::LOST;
use super::plane::Plane;
use super::plate::Plate;
use super::tile::{Inner, Tile};
use em_base::{par, Fx8};
use em_render::{blurred, Part};
use std::array::from_fn;

/// Pixels along the side of a block, which is added up as a whole, and how many
/// blocks to each side make up a region with it.
const BLOCK: usize = 4;
const REACH: isize = 3;
/// So many standard deviations between two frames may be chance, and so many
/// more are not.
const CHANCE: f32 = 3.0;
const BEYOND: f32 = 2.0;
/// Things far out of focus share what is known of their light, and with it what
/// that is off by: about this part of it.
const SHARED: f32 = 0.5;

const KINDS: usize = Part::LIT.len();

/// How far the light of another frame is from that of this one, by blocks: in
/// the order of `Part::LIT`.
pub struct Regions([Plane; KINDS]);

impl Regions {
    /// Compare `here` with `there`, where the pixels `way` show the same.
    pub fn new(here: &Plate, there: &Plate, way: &[u32]) -> Regions {
        let sums = blocks(here.w, here.h, |x, y| {
            let to: [u32; 8] = from_fn(|l| if x + l < here.w { way[y * here.w + x + l] } else { LOST });
            let there_is = Fx8::from_array(to.map(|q| if q == LOST { 0.0 } else { 1.0 }));
            let places = there.paths.places(to.map(|q| if q == LOST { 0 } else { q }));
            let (x, y) = (x as isize, y as isize);
            let any = |n: Fx8| n.min(Fx8::one()) * there_is;
            let soft = here.blur.load(x, y).gt(Fx8::splat(blurred::LEAST)).select(there_is, Fx8::zero());
            let mut out = [Fx8::zero(); ALL];
            out[..4].copy_from_slice(&[there_is, any(here.paths.load(x, y)), any(there.paths.fetch(&places)), soft]);
            for ((l, o), out) in here.even.iter().zip(&there.even).zip(out[4..].chunks_mut(3)) {
                let (a, b) = (l.bright.load(x, y) * there_is, o.bright.fetch(&places) * there_is);
                out.copy_from_slice(&[a - b, (a - b).sq(), a + b]);
            }
            out
        });
        let sums = sums.map(|s| s.blur(REACH));
        let area = (2 * REACH + 1).pow(2) as f32;
        Regions(from_fn(|k| {
            Plane::from_fn(sums[0].w, sums[0].h, |i| {
                let of = |k: usize| sums[k].pixel(i);
                let n = of(0);
                if n * area < 2.0 {
                    return 0.0;
                }
                let [d, squares, level] = from_fn(|j| of(4 + 3 * k + j) / n);
                // Pixels without samples repeat what others say.
                let each = (n * area - 1.0) * (of(1) * of(2) / (n * n)).max(1e-3);
                let var = (squares - d * d).max(0.0) / each;
                let shared = (0.5 * level * SHARED).powi(2) * of(3) / n;
                (d * d - var * CHANCE.powi(2)).max(0.0) / (var * BEYOND.powi(2) + shared + 1e-12)
            })
        }))
    }

    /// The same for the pixels of a tile and light of kind `k`, or nothing if it
    /// is not far anywhere, as is usual.
    pub fn far(&self, k: usize, tile: &Tile) -> Option<Inner> {
        // Those of its blocks, and of the ones beside them.
        let [[x0, y0], [x1, y1]] = tile.corners().map(|c| c.map(|v| (v / BLOCK) as isize));
        let any = |y: isize| (x0 - 1..=x1).step_by(8).any(|x| self.0[k].load(x, y).gt(Fx8::zero()).any());
        if !(y0 - 1..=y1 + 1).any(any) {
            return None;
        }
        let mut out = Inner::new();
        tile.cells(|x, y, at| out.put(at, self.eight(k, x, y)));
        Some(out)
    }

    /// The same for the eight pixels from `(x, y)` on, a whole number of blocks
    /// from the border.
    #[inline(always)]
    fn eight(&self, k: usize, x: isize, y: isize) -> Fx8 {
        // Between the middles of four blocks.
        let at = |v: usize| (v as f32 + 0.5) / BLOCK as f32 + 0.5;
        let (block, row) = (x / BLOCK as isize - 1, at(y as usize));
        let (y0, down) = (row as isize - 1, row.fract());
        let rows = [y0, y0 + 1].map(|y| self.0[k].load(block, y));
        let near = (rows[0] * (1.0 - down) + rows[1] * down).to_array();
        Fx8::from_array(from_fn(|l| {
            let (i, across) = (at(l) as usize, at(l).fract());
            near[i] * (1.0 - across) + near[i + 1] * across
        }))
    }
}

/// Sums over a block: of its pixels, of those with samples here and there, of
/// those far out of focus; and for each kind of light the differences, their
/// squares, and how bright both are.
const ALL: usize = 4 + 3 * KINDS;

/// What `f(x, y)` returns for the eight pixels from there on, added up by blocks.
fn blocks(w: usize, h: usize, f: impl Fn(usize, usize) -> [Fx8; ALL] + Sync) -> [Plane; ALL] {
    let (across, down) = (w.div_ceil(BLOCK), h.div_ceil(BLOCK));
    let rows = par::map(down, |b| {
        let mut row = vec![[0.0f32; ALL]; across.next_multiple_of(2)];
        for (two, x) in row.chunks_mut(8 / BLOCK).zip((0..).step_by(8)) {
            let mut sum = [Fx8::zero(); ALL];
            for y in b * BLOCK..((b + 1) * BLOCK).min(h) {
                sum.iter_mut().zip(f(x, y)).for_each(|(s, v)| *s += v);
            }
            for (k, s) in sum.iter().enumerate() {
                let s = s.to_array();
                two.iter_mut().zip(s.chunks(BLOCK)).for_each(|(t, s)| t[k] = s.iter().sum());
            }
        }
        row
    });
    from_fn(|k| Plane::from_fn(across, down, |i| rows[i / across][i % across][k]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, V3};
    use em_render::Frame;

    const W: usize = 96;
    const H: usize = 64;

    /// A white wall, `blur` pixels out of focus, under such `light`. One pixel of
    /// four has a sample, and that is off by the `noise`.
    fn wall(seed: usize, light: f32, noise: f32, blur: f32) -> Plate {
        let mut f = Frame::new(W, H);
        f.guides.body.fill(V3::ONE);
        f.guides.blur.fill(blur);
        for i in 0..W * H {
            let (x, y) = (i % W, i / W);
            if x % 2 + y % 2 * 2 == (seed + x / 2 + y / 2) % 4 {
                let luck = -Rng::new((seed * W * H + i) as u32).f().max(1e-6).ln() - 1.0;
                f.lit[0].light.count[i] = 1;
                (f.lit[0].light.mean[i], f.lit[0].met[i]) = (V3::splat(light * (1.0 + noise * luck)), V3::ONE);
            }
        }
        Plate::new(&f)
    }

    /// How much one of two frames that stand still counts for the other.
    fn kept(here: &Plate, there: &Plate) -> f32 {
        let r = Regions::new(here, there, &(0..(W * H) as u32).collect::<Vec<_>>());
        let rows = (0..H).flat_map(|y| (0..W).step_by(8).map(move |x| (x as isize, y as isize)));
        rows.map(|(x, y)| (-r.eight(0, x, y)).exp().sum()).sum::<f32>() / (W * H) as f32
    }

    /// With one sample for four pixels, each off by as much as there is.
    #[test]
    fn a_shadow_shows_however_few_samples_there_are() {
        let lit = |seed: usize, light: f32| wall(seed, light, 1.0, 0.0);
        let same = kept(&lit(0, 1.0), &lit(1, 1.0));
        let shadow = kept(&lit(0, 0.4), &lit(1, 1.0));
        assert!(same > 0.95 && shadow < 0.1, "{same} of the same, {shadow} of the shadow");
    }

    /// What is far out of focus is off together, by more than its noise tells.
    #[test]
    fn shared_light_may_be_off() {
        let lit = |light: f32, blur: f32| wall(0, light, 0.01, blur);
        let against = |light: f32, blur: f32| kept(&lit(1.0, blur), &lit(light, blur));
        let [sharp, soft, dark] = [against(0.75, 0.0), against(0.75, 12.0), against(0.2, 12.0)];
        assert!(sharp < 0.01 && soft > 0.7 && dark < 0.2, "{sharp}, {soft} out of focus, {dark} in the shade");
    }
}
