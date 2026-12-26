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
use em_render::PARTS;

/// Squared difference between guides that never counts.
const SLACK: f32 = 1e-3;
/// How many standard deviations of difference in light still count as equal,
/// between pixels and between the means of broad patches.
const ALIKE: f32 = 2.0;
const STEADY: f32 = 2.5;
/// Difference to a pixel that is not there.
const NEVER: f32 = 1e9;

/// Frame `mid` of a window with the samples of all of them.
pub fn merge(window: &[Plate], mid: usize) -> Layers {
    let f = &window[mid];
    let others = window.iter().enumerate().filter(|(k, _)| *k != mid).map(|(_, o)| (&o.layers, follow(f, o)));
    let others: Vec<(&Layers, Vec<u32>)> = others.collect();
    let all = |tile: Tile| {
        let mut sums: Vec<Sum> = f.layers.all().map(|s| Sum::new(s.c.len())).collect();
        for (s, sum) in f.layers.all().zip(&mut sums) {
            for (x, y, at) in tile.cells() {
                sum.add(at, Fx8::one(), s.c.iter().map(|c| c.load(x, y)), s.var.load(x, y));
            }
        }
        for (there, way) in &others {
            add(&f.layers, there, way, &tile, &mut sums);
        }
        sums.into_iter().map(Sum::mean).collect()
    };
    let mut merged = assemble(f.w, f.h, all).into_iter();
    let mut next = || merged.next().unwrap();
    Layers { light: std::array::from_fn(|_| next()), guides: std::array::from_fn(|_| next()) }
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
    let mut diff = Rimmed::new();
    // The guide that differs most decides, for all kinds of light.
    let mut far = vec![Fx8::zero(); tile.cells().count()];
    for ((k, s), m) in GUIDES.iter().zip(&here.guides).zip(&moved[PARTS..]) {
        compare(s, m, &found, tile, &mut diff, |value, var| var + slack(*k, value));
        let diff = diff.patches::<3>(tile);
        for ((_, _, at), far) in tile.cells().zip(&mut far) {
            *far = far.max(diff.at(at));
        }
    }
    for (m, sum) in moved[PARTS..].iter().zip(&mut sums[PARTS..]) {
        for ((_, _, at), far) in tile.cells().zip(&far) {
            m.add_to(sum, at, (-*far).exp());
        }
    }
    for ((s, m), sum) in here.light.iter().zip(&moved).zip(sums) {
        // Much of a picture has no light of some kind, in no frame.
        if dark(s, m, tile) {
            continue;
        }
        compare(s, m, &found, tile, &mut diff, |_, var| var * (ALIKE * ALIKE) + 1e-12);
        let diff = diff.patches::<3>(tile);
        let drift = drift(s, m, &found, tile);
        for ((_, _, at), far) in tile.cells().zip(&far) {
            let far = *far + diff.at(at).max(Fx8::zero()) + drift(at);
            m.add_to(sum, at, (-far).exp());
        }
    }
}

/// Is there no light in a tile and its rim, here or there?
fn dark(s: &Signal, m: &Moved, tile: &Tile) -> bool {
    let lit = |v: Fx8| v.gt(Fx8::zero()).any();
    tile.rimmed::<BROAD>().all(|(x, y, at)| !s.c.iter().zip(&m.c).any(|(a, b)| lit(a.load(x, y)) || lit(b.get(at))))
}

/// How much brighter or darker a frame is than another. Averaged over a broad
/// patch this shows a shadow or a mirror image that wanders, or a flame that
/// flickers, long before single pixels do; unseen they would lag behind.
///
/// Tells the squared difference of the means beyond what chance explains,
/// relative to what counts as equal. How far chance goes the differences tell
/// themselves: whatever pattern the light has is not in them any more.
#[inline(always)]
fn drift(s: &Signal, m: &Moved, found: &Found, tile: &Tile) -> impl Fn(usize) -> Fx8 {
    // Zero for pixels that are not there.
    let mut diff: [Rimmed; 3] = std::array::from_fn(|_| Rimmed::new());
    let mut square = Rimmed::new();
    for (x, y, at) in tile.rimmed::<BROAD>() {
        let there = found.lost.get(at).lt(Fx8::splat(NEVER));
        let mut d2 = Fx8::zero();
        for ((d, here), other) in diff.iter_mut().zip(&s.c).zip(&m.c) {
            let v = there.select(here.load(x, y) - other.get(at), Fx8::zero());
            d.put(at, v);
            d2 = v.mul_add(v, d2);
        }
        square.put(at, d2);
    }
    let (diff, square) = (diff.map(|d| d.patches::<BROAD>(tile)), square.patches::<BROAD>(tile));
    move |at| {
        let d2 = diff.iter().map(|d| d.at(at)).fold(Fx8::zero(), |s, d| d.mul_add(d, s));
        let var = (square.at(at) - d2).max(Fx8::zero()) * (1.0 / (BROAD * BROAD - 1) as f32);
        ((d2 - var) / (var * (STEADY * STEADY) + 1e-12)).max(Fx8::zero())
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

/// Squared difference beyond what noise explains, relative to a `scale` made
/// of the value and the variance.
#[inline(always)]
fn compare(s: &Signal, m: &Moved, found: &Found, tile: &Tile, diff: &mut Rimmed, scale: impl Fn(&[Fx8], Fx8) -> Fx8) {
    for (x, y, at) in tile.rimmed::<3>() {
        let mut value = [Fx8::zero(); 3];
        let mut d2 = Fx8::zero();
        for ((v, here), there) in value.iter_mut().zip(&s.c).zip(&m.c) {
            *v = here.load(x, y);
            let d = *v - there.get(at);
            d2 = d.mul_add(d, d2);
        }
        let var = s.var.load(x, y) + m.var.get(at);
        diff.put(at, (d2 - var) / scale(&value, var) + found.lost.get(at));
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
        let out = merge(&window, 2).light;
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
        assert!(lag.abs() < all * 0.25, "lag of {lag}, {all} if nothing were noticed");
    }
}
