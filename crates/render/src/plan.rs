//! How many samples each pixel of a picture gets.
//!
//! Rendering goes in two rounds. In the first every pixel gets as many paths,
//! often just one. How much those of neighbours disagree, relative to the
//! brightness of the place, and how much work they are tells how to spread the
//! others: the least error is left when their number follows the root of
//! variance over work.
//!
//! There are two kinds of samples: paths, which bring light, and glances, which
//! only see where it would come from. Where leaves or edges share a pixel most
//! of the noise is about how large the share of each is. As far as light goes
//! along with the reflectance that paths have met, glances take it out as well
//! as paths would, for a fraction of the work.
//!
//! Where the sun glitters, on water mostly, even that is not enough: every
//! glint is there for a frame or two, so no other frame tells of it. Such
//! places get more glances than they have a share in, on top of all others, and
//! the more so the more paths there are: with too few of them strokes of light
//! on the waves fall apart into dots, however clean all the rest is.
//!
//! Pixels are judged by squares of four, or by four such squares if every one
//! shares its paths, and only what the squares around it have found decides
//! about one. If it had a say itself, one that has met a
//! rare glint would get more paths that water it down, one that has missed it
//! would not get another chance, and glints would come out too dark.

use crate::path::Probe;
use em_base::par;

/// Side of the squares of places that are judged together.
pub const SIDE: usize = 2;
/// Squares to each side that decide about the one in the middle.
const REACH: usize = 2;
/// Most samples that a pixel gets, as a multiple of the average.
const MOST: u32 = 16;
/// Fewest: one alone does not tell how far off it may be. No pixel has to give
/// up paths for these.
pub const LEAST: u32 = 2;
/// Most that a pixel gets because the sun glitters there, for every path of an
/// average one, or for one if that has less.
const GLITTER: f32 = 8.0;
/// Largest variance relative to the brightness squared that counts. Beyond it
/// are rare bright samples, which more of them would hardly even out.
const WILD: f32 = 16.0;
/// Darkness, as a share of the mean brightness, in which noise stops to show.
const DARK: f32 = 0.05;
/// How much more often noise about what is there shows than noise of the light
/// that falls on it: the filter knows less to tell it by.
const BARE: f32 = 2.0;
/// Least share of the work of a path that light takes.
const LEAST_LIT: f32 = 0.1;

pub struct Plan {
    /// Squares side by side, and pixels along the side of one.
    w: usize,
    side: usize,
    /// By square, how many paths there are to a place in it, and how many
    /// samples in all.
    counts: Vec<[u32; 2]>,
}

/// Paths per pixel in the first round, for an average of `spp`: a quarter of
/// them, if there are so many.
pub fn first_round(spp: u32) -> u32 {
    1 << (spp / 4).max(1).ilog2()
}

/// A power of two close to `ask`, or half as much again: the sampling sequence
/// is most even in such blocks.
fn round(ask: f32, [least, most]: [u32; 2]) -> u32 {
    let ask = ask.clamp(least as f32, most as f32);
    let step = 2f32.powf(ask.log2().floor() - 1.0).max(1.0);
    (ask / step).round() as u32 * step as u32
}

/// Wishes are sorted into bins, so that adding them up is a small matter.
const BINS: usize = 2048;
/// Bins to a doubling: wishes that agree to one part in 90 count as the same.
const STEPS: f32 = 64.0;
/// Wishes below 2^-24 are as good as none.
const NONE: f32 = -24.0;

fn bin(wish: f32) -> u16 {
    (((wish.log2().max(NONE) - NONE) * STEPS) as usize).min(BINS - 1) as u16
}

/// Samples for each bin when all wishes are scaled alike.
fn grant(scale: f32, range: [u32; 2]) -> [u32; BINS] {
    std::array::from_fn(|k| round(2f32.powf((k as f32 + 0.5) / STEPS + NONE) * scale, range))
}

impl Plan {
    /// Spread the work of `spp` paths per place over a picture that is `w`
    /// squares of `side` pixels wide, by what those of the `first` round say
    /// of each. A place is a pixel, or several that share their paths.
    pub fn new([w, side]: [usize; 2], first: u32, spp: u32, probes: &[Probe]) -> Plan {
        let n = probes.len();
        let mean = probes.iter().map(|p| p.light).sum::<f32>() / n as f32;
        let dark = (mean * DARK).powi(2).max(1e-30);
        let shows = |p: &Probe, var: f32| (var / (p.light * p.light + dark)).min(WILD);
        let of = |f: &(dyn Fn(&Probe) -> f32 + Sync)| around(w, probes, f);
        let (lit, seen) = (of(&|p| shows(p, p.lit)), of(&|p| shows(p, p.seen)));
        let (work, glance) = (of(&|p| p.work), of(&|p| p.glance));
        let share = |k: usize| {
            let met = of(&|p| p.met[k]);
            // Scale covariance by the same clamp as `shows`, so wild lighting
            // variance cannot make reflectance seem to explain all of it.
            let both = of(&|p| p.both[k] / (p.light * p.light + dark).max(p.lit / WILD).sqrt());
            (met, both)
        };
        let [body, gloss] = [share(0), share(1)];
        let bins = rows(w, n, |y, x| {
            let i = y * w + x;
            // What the reflectance explains of the light.
            let told = |(met, both): &(Vec<f32>, Vec<f32>)| both[i] * both[i] / met[i].max(1e-9);
            let told = (told(&body) + told(&gloss)).min(lit[i]);
            let light = (work[i] - glance[i]).max(LEAST_LIT * work[i]);
            let paths = ((lit[i] - told) / light).sqrt();
            let all = ((told + seen[i]) * BARE / glance[i]).sqrt();
            [bin(paths), bin(all.max(paths))]
        });
        // Work by bin: what only paths do, and what all samples do.
        let mut sums = [[0.0f64; 2]; BINS];
        for (k, p) in bins.iter().zip(probes) {
            sums[k[0] as usize][0] += (p.work - p.glance) as f64;
            sums[k[1] as usize][1] += p.glance as f64;
        }
        let pixels = ((side / SIDE) as u32).pow(2);
        let free = LEAST * pixels;
        let cost = |n: u32, [light, glance]: &[f64; 2]| n as f64 * light + n.max(free) as f64 * glance;
        // Find the scale at which the wishes add up to what there is.
        let budget: f64 = sums.iter().map(|s| cost(spp, s)).sum();
        let range = [first, MOST * spp];
        let (mut lo, mut hi) = (1e-6f32, 1e6f32);
        for _ in 0..32 {
            let mid = (lo * hi).sqrt();
            let used: f64 = grant(mid, range).iter().zip(&sums).map(|(n, s)| cost(*n, s)).sum();
            if used <= budget {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let grant = grant(lo, range);
        // Glints are so rare that brightness and variance have to be compared
        // by whole neighbourhoods.
        let (light, shine) = (of(&|p| p.light), of(&|p| p.shine));
        let looks = spp.max(pixels) as f32;
        let glitter = |i: usize| round((shine[i] / (light[i].powi(2) + dark)).min(GLITTER) * looks, [1, u32::MAX]);
        let counts = rows(w, n, |y, x| {
            let i = y * w + x;
            let [paths, all] = bins[i].map(|k| grant[k as usize]);
            [paths, all.max(glitter(i))]
        });
        Plan { w, side, counts }
    }

    /// How many paths the place of a pixel gets.
    pub fn paths(&self, x: usize, y: usize) -> u32 {
        self.of(x, y)[0]
    }

    /// How many samples it gets in all.
    pub fn samples(&self, x: usize, y: usize) -> u32 {
        self.of(x, y)[1]
    }

    fn of(&self, x: usize, y: usize) -> [u32; 2] {
        self.counts[y / self.side * self.w + x / self.side]
    }
}

/// `f(y, x)` for a picture of `n` squares.
fn rows<T: Default + Copy + Send>(w: usize, n: usize, f: impl Fn(usize, usize) -> T + Sync) -> Vec<T> {
    let mut out = vec![T::default(); n];
    par::chunks_mut(&mut out, w, |y, row| row.iter_mut().enumerate().for_each(|(x, v)| *v = f(y, x)));
    out
}

/// Mean of `f` over the squares up to `REACH` to each side, but for the one in
/// the middle.
fn around(w: usize, probes: &[Probe], f: impl Fn(&Probe) -> f32 + Sync) -> Vec<f32> {
    let near = |i: usize, n: usize| i.saturating_sub(REACH)..(i + REACH + 1).min(n);
    let (n, h) = (probes.len(), probes.len() / w);
    let own = rows(w, n, |y, x| f(&probes[y * w + x]));
    let across = rows(w, n, |y, x| near(x, w).map(|x| own[y * w + x]).sum::<f32>());
    rows(w, n, |y, x| {
        let all = near(y, h).map(|y| across[y * w + x]).sum::<f32>();
        let others = near(x, w).len() * near(y, h).len() - 1;
        (all - own[y * w + x]).max(0.0) / others.max(1) as f32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROBE: Probe = Probe { light: 1.0, seen: 0.0, shine: 0.0, lit: 0.01, met: [0.0; 2], both: [0.0; 2], work: 5.0, glance: 1.0 };

    /// Noisy places get more, everything together gets what was asked for.
    #[test]
    fn samples_go_where_the_noise_is() {
        let (w, h) = (64, 32);
        let probe = |i: usize| Probe { lit: if i % w < 16 { 1.0 } else { 0.01 }, ..PROBE };
        let p = Plan::new([w, SIDE], 1, 16, &(0..w * h).map(probe).collect::<Vec<_>>());
        let sum: u32 = p.counts.iter().map(|c| c[0]).sum();
        assert!(sum <= (16 * w * h) as u32 && sum > (12 * w * h) as u32, "{sum}");
        assert!(p.paths(4, 10) >= 32 && p.paths(100, 10) <= 12, "{} {}", p.paths(4, 10), p.paths(100, 10));
        assert_eq!(p.samples(4, 10), p.paths(4, 10), "nothing but light to be found out");
        assert_eq!([0.3, 1.4, 2.6, 5.2, 7.2, 1e9].map(|v| round(v, [1, 64])), [1, 1, 3, 6, 8, 64]);
    }

    /// Where light goes along with what the samples meet, or is seen directly,
    /// most of them are glances.
    #[test]
    fn glances_tell_what_is_there() {
        let (w, h) = (64, 32);
        // Leaves of a reflectance of .5 on the left, under even light, that
        // fill half of every pixel; and lamps on the right.
        let leaves = Probe { lit: 1.0, met: [0.0625, 0.0], both: [0.25, 0.0], ..PROBE };
        let lamps = Probe { lit: 0.0, seen: 1.0, ..PROBE };
        let probe = |i: usize| if i % w < 32 { leaves } else { lamps };
        let p = Plan::new([w, SIDE], 1, 16, &(0..w * h).map(probe).collect::<Vec<_>>());
        for x in [10, 100] {
            assert!(p.paths(x, 10) == 1 && p.samples(x, 10) >= 48, "{} of {}", p.paths(x, 10), p.samples(x, 10));
        }
    }

    /// Where every pixel wants looks more than light, those that it gets anyway
    /// cost no paths. And each reads what its own square has been given.
    #[test]
    fn looks_that_are_free_cost_no_paths() {
        let (w, h, side) = (32, 16, 2 * SIDE);
        let leaves = Probe { lit: 0.5, seen: 4.0, work: 3.0, ..PROBE };
        let even = Plan::new([w, side], 1, 2, &vec![leaves; w * h]);
        assert!(even.counts.iter().all(|c| c[0] == 2), "{:?} for the paths asked", even.counts[0]);
        let noisy = |i: usize| Probe { lit: if i % w < 8 { 4.0 } else { 0.05 }, ..PROBE };
        let p = Plan::new([w, side], 1, 2, &(0..w * h).map(noisy).collect::<Vec<_>>());
        for (x, y) in [(0, 0), (3, 1), (12, 7), (31, 15)] {
            let own = p.counts[y * w + x];
            for (dx, dy) in [(0, 0), (side - 1, 0), (0, side - 1), (side - 1, side - 1)] {
                let (x, y) = (x * side + dx, y * side + dy);
                assert_eq!([p.paths(x, y), p.samples(x, y)], own, "at {x}, {y}");
            }
        }
        assert!(p.paths(4, 20) > p.paths(100, 20));
    }

    /// Where the sun glitters there are more looks, up to a limit, and as many
    /// paths as ever. More paths make glints cleaner like all else.
    #[test]
    fn glitter_gets_looks_of_its_own() {
        let (w, h) = (32, 16);
        let sea = |side: usize, spp: u32, shine: f32| Plan::new([w, side], 1, spp, &vec![Probe { shine, ..PROBE }; w * h]).counts[w * 4 + 9];
        let shared = |shine: f32| sea(2 * SIDE, 2, shine);
        let calm = shared(0.0);
        assert_eq!([shared(0.5), shared(4.0), shared(1e6)], [calm, [calm[0], 16], [calm[0], 32]]);
        assert_eq!([1, 4, 32].map(|spp| sea(SIDE, spp, 4.0)), [[1, 4], [4, 16], [32, 128]]);
    }

    /// Pixels that have met a glint get as many as those that have not.
    #[test]
    fn nobody_judges_himself() {
        let (w, h, at, far) = (64, 32, 8 * 64 + 9, 20 * 64 + 40);
        let mut probes = vec![PROBE; w * h];
        probes[at] = Probe { light: 9.0, lit: 700.0, seen: 700.0, ..PROBE };
        let counts = Plan::new([w, SIDE], 1, 16, &probes).counts;
        assert_eq!(counts[at], counts[far]);
        assert!(counts[at + 1] > counts[far], "{:?} {:?}", counts[at + 1], counts[far]);
    }

    /// A wild lighting variance that `WILD` clamps still keeps its share of
    /// unexplained light instead of letting unclamped covariance claim all of it.
    #[test]
    fn wild_variance_keeps_paths_when_reflectance_explains_part() {
        let (w, h) = (64, 32);
        // Variance is 160 (10x WILD); reflectance explains only 25% of it
        // (both^2 / met = 40), leaving 75% unexplained lighting variance.
        let wild = Probe { lit: 160.0, met: [0.0625, 0.0], both: [1.5811388, 0.0], ..PROBE };
        let probe = |i: usize| if i % w < 32 { wild } else { PROBE };
        let p = Plan::new([w, SIDE], 1, 16, &(0..w * h).map(probe).collect::<Vec<_>>());
        assert!(p.paths(10, 10) > 12, "wild high-variance region starved of paths: {:?}", p.of(10, 10));
    }
}
