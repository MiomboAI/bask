//! Averages a frame with the frames either side of it. Every pixel is
//! followed to where its surface was then or will be, and what is found there
//! counts as far as it still looks the same, by guides and by light, allowing
//! for the noise in both.

use super::motion::{Seen, LOST};
use super::plane::Plane;
use super::plate::{Guide, Plate, DARK, GUIDES};
use super::regions::Regions;
use super::signal::Signal;
use super::tile::{assemble, Patches, Rimmed, Sum, Tile, Total, BROAD};
use em_base::Fx8;
use std::array::from_fn;

/// Squared difference between guides that never counts.
const SLACK: f32 = 1e-3;
/// How many standard deviations of difference still count as equal, between
/// pixels and between the means of broad patches.
const ALIKE: f32 = 2.0;
const STEADY: f32 = 3.0;
/// How much more differences count in images of the sun. Glints come and go
/// within a frame or two while the water that they are on moves along.
const FLEETING: f32 = 8.0;
/// Difference to a pixel that is not there.
const NEVER: f32 = 1e9;

/// What all frames of a window say about one of them.
pub struct Merged {
    /// Light that is seen directly, and the sun in smooth surfaces.
    pub air: Total,
    pub shine: Total,
    /// In the order of `Part::LIT`: light from surfaces and the reflectance it
    /// has met, three channels each, by the paths that brought it. No paths of
    /// any frame may have come to a pixel.
    pub lit: Vec<Total>,
    /// Indexed by `Guide`.
    pub guides: Vec<Signal>,
}

pub fn merge(window: &[Plate], mid: usize) -> Merged {
    let here = &window[mid];
    let seen = Seen::new(here);
    let other = |there| {
        let way = seen.follow(there);
        Other { regions: Regions::new(here, there, &way), there, way }
    };
    let others: Vec<Other> = window.iter().enumerate().filter(|(i, _)| *i != mid).map(|(_, there)| other(there)).collect();
    let mut all = assemble(here.w, here.h, |tile| {
        let mut sums = Sums::new(here, &tile);
        others.iter().for_each(|o| sums.add(here, o, &tile));
        sums.seen.into_iter().chain(sums.lit).chain(sums.guides).map(Sum::mean).collect()
    });
    let guides = all.split_off(2 + here.lit.len()).into_iter().map(|t| t.mean).collect();
    let lit = all.split_off(2);
    let (shine, air) = (all.remove(1), all.remove(0));
    Merged { air, shine, lit, guides }
}

/// Another frame, the pixels of it that show what this one does, and how alike
/// the light is by regions.
struct Other<'a> {
    there: &'a Plate,
    way: Vec<u32>,
    regions: Regions,
}

/// Sums over the frames for one tile.
struct Sums {
    /// `Air` and `Shine`.
    seen: [Sum; 2],
    lit: Vec<Sum>,
    guides: Vec<Sum>,
}

impl Sums {
    /// Those of the frame `here` itself.
    fn new(here: &Plate, tile: &Tile) -> Sums {
        let whole = |s: &Signal| {
            let mut sum = Sum::new(s.c.len());
            for (x, y, at) in tile.cells() {
                sum.add(at, Fx8::one(), s.c.iter().map(|c| c.load(x, y)), s.var.load(x, y));
            }
            sum
        };
        let mut lit: Vec<Sum> = here.lit.iter().map(|_| Sum::new(6)).collect();
        for (l, sum) in here.lit.iter().zip(&mut lit) {
            for (x, y, at) in tile.cells() {
                sum.add(at, here.paths.load(x, y), l.light.iter().chain(&l.met).map(|c| c.load(x, y)), Fx8::zero());
            }
        }
        Sums { seen: [&here.air, &here.shine].map(whole), lit, guides: here.guides.iter().map(whole).collect() }
    }

    /// Add what another frame shows of the surfaces of a tile.
    fn add(&mut self, here: &Plate, Other { there, way, regions }: &Other, tile: &Tile) {
        let found = Found::new(&here.air.var, way, tile);
        // The guide that differs most decides, for all kinds of light.
        let mut far = vec![Fx8::zero(); tile.cells().count()];
        let moved = there.guides.each_ref().map(|s| Moved::new(s, &found, tile));
        for ((k, s), m) in GUIDES.iter().zip(&here.guides).zip(&moved) {
            let apart = apart(s, m, &found, tile, None, |value| slack(*k, value));
            for ((x, y, at), far) in tile.cells().zip(&mut far) {
                *far = far.max(apart(x, y, at));
            }
        }
        for (m, sum) in moved.iter().zip(&mut self.guides) {
            for ((_, _, at), far) in tile.cells().zip(&far) {
                m.add_to(sum, at, (-*far).exp());
            }
        }
        let seen = [(&here.air, &there.air, 1.0), (&here.shine, &there.shine, FLEETING)];
        for ((s, o, counts), sum) in seen.into_iter().zip(&mut self.seen) {
            let m = Moved::new(o, &found, tile);
            // Much of a picture has no light of some kind, in no frame.
            if dark(s, &m, tile) {
                continue;
            }
            let apart = apart(s, &m, &found, tile, None, |_| Fx8::zero());
            for ((x, y, at), far) in tile.cells().zip(&far) {
                m.add_to(sum, at, (-(*far + apart(x, y, at) * counts)).exp());
            }
        }
        let (paths, places) = (found.bring(&there.paths, tile), found.inner(tile));
        let rare = rare(&here.paths, &paths, &found, tile);
        for (kind, ((l, o), sum)) in here.lit.iter().zip(&there.lit).zip(&mut self.lit).enumerate() {
            let m = Moved::new(&o.even, &found, tile);
            if dark(&l.even, &m, tile) {
                continue;
            }
            let apart = apart(&l.even, &m, &found, tile, Some(&rare), |_| Fx8::zero());
            for (((x, y, at), far), places) in tile.cells().zip(&far).zip(&places) {
                let k = (-(*far + apart(x, y, at) + regions.far(kind, x, y))).exp() * paths.inner(at);
                sum.add(at, k, o.light.iter().chain(&o.met).map(|c| c.fetch(places)), Fx8::zero());
            }
        }
    }
}

/// Is there no light in a tile and its rim, here or there?
fn dark(s: &Signal, m: &Moved, tile: &Tile) -> bool {
    let lit = |v: Fx8| v.gt(Fx8::zero()).any();
    tile.rimmed::<BROAD>().all(|(x, y, at)| !s.c.iter().zip(&m.c).any(|(a, b)| lit(a.load(x, y)) || lit(b.get(at))))
}

/// How far what a frame shows is from what another does, at a place of a sum:
/// squared differences beyond what chance explains, relative to what counts as
/// equal, which is the `slack` for a value at least.
///
/// Pixels are compared, and the means of broad patches. These show a shadow or
/// a mirror image that wanders, a flame that flickers or a thing that spins
/// long before single pixels do; unseen they would lag behind. How far chance
/// goes in a mean the differences tell themselves: whatever pattern there is
/// is not in them any more. But pixels without samples only repeat what others
/// have said, so the mean is as much less certain as these are `rare`.
#[inline(always)]
fn apart<'a>(s: &'a Signal, m: &Moved, found: &Found, tile: &Tile, rare: Option<&'a Rare>, slack: impl Fn(&[Fx8]) -> Fx8 + 'a) -> impl Fn(isize, isize, usize) -> Fx8 + 'a {
    let value = move |x: isize, y: isize| -> [Fx8; 3] { from_fn(|k| s.c.get(k).map_or(Fx8::zero(), |c| c.load(x, y))) };
    let mut diff: Vec<Rimmed> = s.c.iter().map(|_| Rimmed::new()).collect();
    let (mut square, mut near) = (Rimmed::new(), Rimmed::new());
    for (x, y, at) in tile.rimmed::<BROAD>() {
        let value = value(x, y);
        let lost = found.lost.get(at);
        // Zero for pixels that are not there.
        let there = lost.lt(Fx8::splat(NEVER));
        let mut d2 = Fx8::zero();
        for ((d, here), other) in diff.iter_mut().zip(value).zip(&m.c) {
            let v = there.select(here - other.get(at), Fx8::zero());
            d.put(at, v);
            d2 = v.mul_add(v, d2);
        }
        square.put(at, d2);
        let var = s.var.load(x, y) + m.var.get(at);
        near.put(at, (d2 - var) / (var * (ALIKE * ALIKE) + slack(&value) + 1e-12) + lost);
    }
    let near = near.patches::<3>(tile);
    let (diff, square) = (diff.iter().map(|d| d.patches::<BROAD>(tile)).collect::<Vec<_>>(), square.patches::<BROAD>(tile));
    move |x, y, at| {
        let d2 = diff.iter().map(|d| d.at(at)).fold(Fx8::zero(), |s, d| d.mul_add(d, s));
        let luck = rare.map_or(Fx8::one(), |[here, there]| (here.at(at) * there.at(at)).max(Fx8::splat(1e-3)).recip());
        let var = (square.at(at) - d2).max(Fx8::zero()) * luck * (1.0 / (BROAD * BROAD - 1) as f32);
        let broad = (d2 - var) / (var * (STEADY * STEADY) + slack(&value(x, y)) + 1e-12);
        near.at(at).max(Fx8::zero()) + broad.max(Fx8::zero())
    }
}

/// Shares of the pixels of broad patches that have paths, here and there.
type Rare = [Patches; 2];

fn rare(here: &Plane, there: &Rimmed, found: &Found, tile: &Tile) -> Rare {
    let (mut a, mut b) = (Rimmed::new(), Rimmed::new());
    let any = |n: Fx8| n.min(Fx8::one());
    for (x, y, at) in tile.rimmed::<BROAD>() {
        a.put(at, any(here.load(x, y)));
        // Pixels that are not there differ by nothing and change nothing.
        b.put(at, any(there.get(at) + found.lost.get(at)));
    }
    [a.patches::<BROAD>(tile), b.patches::<BROAD>(tile)]
}

/// Reflectances may differ in proportion, as the eye sees it.
#[inline(always)]
fn slack(k: Guide, value: &[Fx8]) -> Fx8 {
    match k {
        Guide::Body | Guide::Gloss => ((value[0] + value[1] + value[2]) * (1.0 / 3.0)).max(Fx8::splat(DARK)) * (4.0 * SLACK),
        Guide::Normal | Guide::Depth => Fx8::splat(SLACK),
    }
}

/// Where the pixels of a tile and its rim are stored in another frame.
struct Found {
    places: Vec<[u32; 8]>,
    /// Zero for a pixel that is there.
    lost: Rimmed,
}

impl Found {
    fn new(like: &Plane, way: &[u32], tile: &Tile) -> Found {
        let mut out = Found { places: vec![], lost: Rimmed::new() };
        for (x, y, at) in tile.rimmed::<BROAD>() {
            let row = y.clamp(0, like.h as isize - 1) as usize * like.w;
            let to: [u32; 8] = from_fn(|l| way[row + (x + l as isize).clamp(0, like.w as isize - 1) as usize]);
            out.lost.put(at, Fx8::from_array(to.map(|q| if q == LOST { NEVER } else { 0.0 })));
            out.places.push(to.map(|q| like.place(if q == LOST { 0 } else { q })));
        }
        out
    }

    /// Those of the tile without its rim.
    fn inner(&self, tile: &Tile) -> Vec<[u32; 8]> {
        tile.within::<BROAD>().map(|i| self.places[i]).collect()
    }

    /// What a plane of the other frame has there.
    fn bring(&self, p: &Plane, tile: &Tile) -> Rimmed {
        let mut out = Rimmed::new();
        for ((_, _, at), places) in tile.rimmed::<BROAD>().zip(&self.places) {
            out.put(at, p.fetch(places));
        }
        out
    }
}

/// A signal of another frame, brought to the places of this one.
struct Moved {
    c: Vec<Rimmed>,
    var: Rimmed,
}

impl Moved {
    fn new(s: &Signal, found: &Found, tile: &Tile) -> Moved {
        Moved { c: s.c.iter().map(|c| found.bring(c, tile)).collect(), var: found.bring(&s.var, tile) }
    }

    #[inline(always)]
    fn add_to(&self, sum: &mut Sum, at: usize, k: Fx8) {
        sum.add(at, k, self.c.iter().map(|c| c.inner(at)), self.var.inner(at));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash, v3, Xf, V3};
    use em_render::{Frame, Projection};

    const W: usize = 64;
    const H: usize = 36;
    const SIGMA: f32 = 0.2;

    /// A board across the whole view that has moved `shift` pixels to the
    /// right. It is lit in stripes that travel with it.
    fn board(seed: usize, shift: f32, light: f32) -> Frame {
        let mut f = Frame::new(W, H);
        // How far one pixel is at a distance of 100.
        let view = Projection::new(&f.camera, W, H);
        let px = 1.0 / (view.of(v3(1.0, 0.0, -100.0)).unwrap().0 - view.of(v3(0.0, 0.0, -100.0)).unwrap().0);
        f.items = vec![(7, Xf { o: v3(shift * px, 0.0, 0.0), ..Xf::ID })];
        for i in 0..W * H {
            let (x, y) = ((i % W) as f32 + 0.5 - W as f32 * 0.5, (i / W) as f32 + 0.5 - H as f32 * 0.5);
            f.item[i] = 0;
            f.pos[i] = v3((x - shift) * px, -y * px, -100.0);
            f.guides.body[i] = V3::ONE;
            f.lit[0].met[i] = V3::ONE;
            f.guides.normal[i] = V3::Z;
            f.guides.depth[i] = 6.6;
            let l = &mut f.lit[0].light;
            let v = light * stripe(i % W, shift) + hash::Rng::new((seed * W * H + i) as u32).gauss() * SIGMA;
            (l.count[i], l.mean[i]) = (1, V3::splat(v));
        }
        f
    }

    fn stripe(x: usize, shift: f32) -> f32 {
        if (x as f32 - shift).rem_euclid(16.0) < 8.0 { 1.0 } else { 3.0 }
    }

    /// Mean error and mean squared error of the middle frame, away from the
    /// sides, where nothing is lost.
    fn error(frames: Vec<Frame>, light: f32) -> (f32, f32) {
        let window: Vec<Plate> = frames.iter().map(Plate::new).collect();
        let body = &merge(&window, 2).lit[0].mean;
        let inner: Vec<usize> = (0..W * H).filter(|i| (12..W - 12).contains(&(i % W))).collect();
        let off = |i: &usize| body.pixel(*i).x - light * stripe(i % W, 6.0);
        let mean = |f: &dyn Fn(&usize) -> f32| inner.iter().map(f).sum::<f32>() / inner.len() as f32;
        (mean(&off), mean(&|i| off(i).powi(2)))
    }

    #[test]
    fn follows_what_moves_and_leaves_what_changed() {
        let noise = SIGMA * SIGMA;
        // Five frames of a board that moves three pixels a frame.
        let (_, steady) = error((0..5).map(|k| board(k, 3.0 * k as f32, 1.0)).collect(), 1.0);
        assert!(steady < noise * 0.3, "moving: {steady} of {noise}");
        // The lamp was only lit in the middle frame.
        let (_, flash) = error((0..5).map(|k| board(k, 3.0 * k as f32, if k == 2 { 2.0 } else { 0.2 })).collect(), 2.0);
        assert!(flash < noise * 1.2, "flash: {flash} of {noise}");
    }

    /// A post stands still before a board that moves by. The pixels on its
    /// outline are half post, half board, and what they have met first is one
    /// or the other. All of them have to stay with the post.
    #[test]
    fn outlines_go_with_what_is_in_front() {
        const EDGE: usize = 30;
        let post = |seed: usize| {
            let mut f = board(seed, 3.0 * seed as f32, 1.0);
            f.items.push((8, Xf::ID));
            for i in (0..W * H).filter(|i| i % W <= EDGE) {
                let edge = i % W == EDGE;
                if !edge || (i / W + seed) % 2 == 0 {
                    let (x, y) = ((i % W) as f32 + 0.5 - W as f32 * 0.5, (i / W) as f32 + 0.5 - H as f32 * 0.5);
                    let px = (f.pos[1].x - f.pos[0].x) * 0.5;
                    (f.item[i], f.pos[i]) = (1, v3(x * px, -y * px, -50.0));
                }
                f.guides.depth[i] = if edge { 6.1 } else { 5.6 };
                f.lit[0].light.mean[i] = V3::splat(1.0 + hash::Rng::new((seed * W * H + i) as u32 ^ 0x9e37).gauss() * SIGMA);
            }
            f
        };
        let window: Vec<Plate> = (0..5).map(|k| Plate::new(&post(k))).collect();
        let body = &merge(&window, 2).lit[0].mean;
        let off = (4..H - 4).map(|y| (body.pixel(y * W + EDGE).x - 1.0).powi(2)).sum::<f32>() / (H - 8) as f32;
        assert!(off < 2.0 * SIGMA * SIGMA, "{off} of {}", SIGMA * SIGMA);
    }

    /// Frames in which one pixel of four has a sample are as alike as any, and
    /// all their samples count. Nothing is left of those that show another
    /// thing.
    #[test]
    fn few_samples_make_no_difference() {
        let few = |seed: usize, light: f32| {
            let mut f = board(seed, 3.0 * seed as f32, 1.0);
            for i in 0..W * H {
                let (x, y) = (i % W, i / W);
                let some = x % 2 + y % 2 * 2 == (seed + x / 2 + y / 2) % 4;
                let v = light + hash::Rng::new((seed * W * H + i) as u32).gauss() * SIGMA;
                let l = &mut f.lit[0].light;
                (l.count[i], l.mean[i]) = if some { (1, V3::splat(v)) } else { (0, V3::ZERO) };
            }
            f
        };
        let counted = |frames: Vec<Frame>| {
            let window: Vec<Plate> = frames.iter().map(Plate::new).collect();
            let all = &merge(&window, 2).lit[0].weight;
            let inner = (0..W * H).filter(|i| (12..W - 12).contains(&(i % W)));
            inner.clone().map(|i| all.pixel(i)).sum::<f32>() / inner.count() as f32
        };
        let same = counted((0..5).map(|k| few(k, 1.0)).collect());
        assert!(same > 0.9 * 1.25, "{same} samples of 1.25");
        let other = counted((0..5).map(|k| few(k, if k == 2 { 1.0 } else { 9.0 })).collect());
        assert_eq!(other, 0.25);
    }

    /// A shadow that falls on the board for one frame stays in that frame, even
    /// if a sample is off by more than the shadow takes away.
    #[test]
    fn a_shadow_that_passes_leaves_no_trace() {
        let noisy = |seed: usize| {
            let light = if seed == 2 { 0.4 } else { 1.0 };
            let mut f = board(seed, 3.0 * seed as f32, 1.0);
            for i in 0..W * H {
                let luck = -hash::Rng::new((seed * W * H + i) as u32).f().max(1e-6).ln();
                f.lit[0].light.mean[i] = V3::splat(light * luck);
                f.lit[0].light.count[i] = ((i % W + i / W + seed) % 2) as u32;
            }
            f
        };
        let window: Vec<Plate> = (0..5).map(|k| Plate::new(&noisy(k))).collect();
        let all = &merge(&window, 2).lit[0];
        let inner = (0..W * H).filter(|i| (12..W - 12).contains(&(i % W)));
        let (light, n) = inner.fold((0.0, 0.0), |(l, n), i| (l + all.mean.pixel(i).x * all.weight.pixel(i), n + all.weight.pixel(i)));
        assert!((light / n - 0.4).abs() < 0.06, "{} instead of 0.4", light / n);
    }

    /// Glints on ripples are others in every frame, those on a kettle stay where
    /// they are. The former keep their brightness, though they stand out of the
    /// noise by little, and the latter lose their noise.
    #[test]
    fn glints_come_and_go() {
        const GLINT: f32 = 4.0 * SIGMA;
        // Is there one at this place of the board?
        let glints = |x: usize, y: usize, seed: usize, stay: bool| {
            let place = ((x + W - 3 * seed) * H + y) * 8 + if stay { 0 } else { seed };
            hash::Rng::new(place as u32).f() < 0.15
        };
        let error = |stay: bool| {
            let frame = |seed: usize| {
                let mut f = board(seed, 3.0 * seed as f32, 1.0);
                for i in 0..W * H {
                    let noise = hash::Rng::new((seed * W * H + i) as u32).gauss() * SIGMA;
                    let light = if glints(i % W, i / W, seed, stay) { GLINT } else { 0.0 };
                    f.shine.light.mean[i] = V3::splat(light + noise);
                    (f.shine.light.count[i], f.shine.var[i]) = (1, SIGMA * SIGMA);
                }
                f
            };
            let window: Vec<Plate> = (0..5).map(|k| Plate::new(&frame(k))).collect();
            let shine = &merge(&window, 2).shine.mean;
            let on: Vec<usize> = (0..W * H).filter(|i| (12..W - 12).contains(&(i % W)) && glints(i % W, i / W, 2, stay)).collect();
            let mean = |f: &dyn Fn(f32) -> f32| on.iter().map(|i| f(shine.pixel(*i).x / GLINT)).sum::<f32>() / on.len() as f32;
            (mean(&|v| v), mean(&|v| (v - 1.0).powi(2)) / (SIGMA / GLINT).powi(2))
        };
        let ((come, _), (stay, noise)) = (error(false), error(true));
        assert!(come > 0.9, "glints that come and go keep {come} of their light");
        assert!((stay - 1.0).abs() < 0.05 && noise < 0.8, "glints that stay keep {stay} of their light and {noise} of their noise");
    }

    /// Light that changes by less than the noise of a pixel must not lag.
    #[test]
    fn follows_light_that_changes_faintly() {
        let faint = SIGMA * 0.5;
        let (lag, _) = error((0..5).map(|k| board(k, 3.0 * k as f32, if k == 2 { 1.0 } else { 1.0 + faint })).collect(), 1.0);
        // The stripes are 1 and 3 times as bright; four frames of five differ.
        let all = faint * 2.0 * 0.8;
        assert!(lag.abs() < all * 0.3, "lag of {lag}, {all} if nothing were noticed");
    }
}
