//! Averages a frame with the frames either side of it. Every pixel is
//! followed to where its surface was then or will be, and what is found there
//! counts as far as it still looks the same, by guides and by light, allowing
//! for the noise in both.

use super::motion::{follow, LOST};
use super::plane::Plane;
use super::plate::{Guide, Layers, Plate, DARK, GUIDES};
use super::signal::Signal;
use super::tile::{assemble, Rimmed, Sum, Tile, BROAD};
use em_base::Fx8;

/// Squared difference between guides that never counts.
const SLACK: f32 = 1e-3;
/// How many standard deviations of difference still count as equal, between
/// pixels and between the means of broad patches.
const ALIKE: f32 = 2.0;
const STEADY: f32 = 3.0;
/// Difference to a pixel that is not there.
const NEVER: f32 = 1e9;

/// Light and guides of frame `mid` of a window with the samples of all of them.
pub struct Merged {
    pub light: Vec<Signal>,
    pub guides: [Signal; GUIDES.len()],
}

/// The layers `k` of the plates, which are of one size.
pub fn merge(window: &[Plate], mid: usize, k: usize) -> Merged {
    let (f, here) = (&window[mid], &window[mid].layers[k]);
    let others = window.iter().enumerate().filter(|(i, _)| *i != mid).map(|(_, o)| (&o.layers[k], follow(f, o, k)));
    let others: Vec<(&Layers, Vec<u32>)> = others.collect();
    let all = |tile: Tile| {
        let mut sums: Vec<Sum> = here.all().map(|s| Sum::new(s.c.len())).collect();
        for (s, sum) in here.all().zip(&mut sums) {
            for (x, y, at) in tile.cells() {
                sum.add(at, Fx8::one(), s.c.iter().map(|c| c.load(x, y)), s.var.load(x, y));
            }
        }
        for (there, way) in &others {
            add(here, there, way, &tile, &mut sums);
        }
        sums.into_iter().map(Sum::mean).collect()
    };
    let mut light = assemble(here.w, here.h, all);
    let mut guides = light.split_off(here.light.len()).into_iter();
    Merged { light, guides: std::array::from_fn(|_| guides.next().unwrap()) }
}

impl Layers {
    fn all(&self) -> impl Iterator<Item = &Signal> {
        self.light.iter().chain(&self.guides)
    }
}

/// Add what another frame shows of the surfaces of a tile.
fn add(here: &Layers, there: &Layers, way: &[u32], tile: &Tile, sums: &mut [Sum]) {
    let found = Found::new(&here.light[0].var, way, tile);
    let moved: Vec<Moved> = there.all().map(|s| Moved::new(s, &found, tile)).collect();
    // The guide that differs most decides, for all kinds of light.
    let mut far = vec![Fx8::zero(); tile.cells().count()];
    let kinds = here.light.len();
    for ((k, s), m) in GUIDES.iter().zip(&here.guides).zip(&moved[kinds..]) {
        let apart = apart(s, m, &found, tile, |value| slack(*k, value));
        for ((x, y, at), far) in tile.cells().zip(&mut far) {
            *far = far.max(apart(x, y, at));
        }
    }
    for (m, sum) in moved[kinds..].iter().zip(&mut sums[kinds..]) {
        for ((_, _, at), far) in tile.cells().zip(&far) {
            m.add_to(sum, at, (-*far).exp());
        }
    }
    for ((s, m), sum) in here.light.iter().zip(&moved).zip(sums) {
        // Much of a picture has no light of some kind, in no frame.
        if dark(s, m, tile) {
            continue;
        }
        let apart = apart(s, m, &found, tile, |_| Fx8::zero());
        for ((x, y, at), far) in tile.cells().zip(&far) {
            m.add_to(sum, at, (-(*far + apart(x, y, at))).exp());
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
/// is not in them any more.
#[inline(always)]
fn apart<'a>(s: &'a Signal, m: &Moved, found: &Found, tile: &Tile, slack: impl Fn(&[Fx8]) -> Fx8 + 'a) -> impl Fn(isize, isize, usize) -> Fx8 + 'a {
    let value = move |x: isize, y: isize| -> [Fx8; 3] { std::array::from_fn(|k| s.c.get(k).map_or(Fx8::zero(), |c| c.load(x, y))) };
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
        let var = (square.at(at) - d2).max(Fx8::zero()) * (1.0 / (BROAD * BROAD - 1) as f32);
        let broad = (d2 - var) / (var * (STEADY * STEADY) + slack(&value(x, y)) + 1e-12);
        near.at(at).max(Fx8::zero()) + broad.max(Fx8::zero())
    }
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
            let to: [u32; 8] = std::array::from_fn(|l| way[row + (x + l as isize).clamp(0, like.w as isize - 1) as usize]);
            out.lost.put(at, Fx8::from_array(to.map(|q| if q == LOST { NEVER } else { 0.0 })));
            out.places.push(to.map(|q| like.place(if q == LOST { 0 } else { q })));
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
        let bring = |p: &Plane| {
            let mut out = Rimmed::new();
            for ((_, _, at), places) in tile.rimmed::<BROAD>().zip(&found.places) {
                out.put(at, p.fetch(places));
            }
            out
        };
        Moved { c: s.c.iter().map(bring).collect(), var: bring(&s.var) }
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
    use em_render::{Frame, Part, Projection};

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
            f.guides.met[0][i] = V3::ONE;
            f.guides.normal[i] = V3::Z;
            f.guides.depth[i] = 6.6;
            let l = &mut f.light[Part::Body as usize];
            let v = light * stripe(i % W, shift) + hash::Rng::new((seed * W * H + i) as u32).gauss() * SIGMA;
            l.mean[i] = V3::splat(v);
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
        let out = merge(&window, 2, 0).light;
        let inner: Vec<usize> = (0..W * H).filter(|i| (12..W - 12).contains(&(i % W))).collect();
        let off = |i: &usize| out[Part::Body as usize].pixel(*i).x - light * stripe(i % W, 6.0);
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
