//! A soft shadow on the ground, as under a sky that is equally bright all over. Seen from a corner it tells what stands and what hangs
//! in the air.

use crate::lowest::Lowest;
use crate::view::View;
use em_base::{v3, Aabb, Fx8, Ix8, Mx8, Xf, LANES, V3};
use em_scene::Scene;
use std::array::from_fn;

/// Cells along the longer side of the ground, and how many places in a row are asked for every cell.
const CELLS: f32 = 96.0;
const PLACES: usize = 2;
/// How far the shadow of what touches the ground spreads, as a share of the width of the picture.
const SOFT: f32 = 0.025;
/// Which share of the light is missing where nothing comes from above.
const DARK: f32 = 0.45;
/// How high something is whose shadow spreads twice as far as that of what touches the ground, and four times as far: so many times as
/// high as the latter spreads. What is higher has the same shadow, only paler.
const HIGH: [f32; 2] = [2.0, 6.0];
/// What cannot be told from nothing.
const UNSEEN: f32 = 1.0 / 512.0;

pub struct Shadow {
    /// Which share of the light is missing in the middle of each cell, row by row.
    cells: Vec<f32>,
    wide: usize,
    high: usize,
    /// The cell of the upper left corner of the picture, and how many cells it is to the next pixel to the right and to the one below: how
    /// far across the ground, and how far down in it.
    from: [f32; 2],
    right: [f32; 2],
    down: [f32; 2],
}

impl Shadow {
    /// That of all that is above the ground in `scene`, for a picture `w` by `h` pixels large. There is none if one looks along the ground, or
    /// if nothing casts one in the picture.
    pub fn new(scene: &Scene, view: &View, w: usize, h: usize) -> Option<Shadow> {
        let back = view.eye.inverse();
        if back.z.y < 0.1 {
            return None;
        }
        let pixel = 2.0 * view.half() / w as f32;
        // Where the lines of sight meet the ground.
        let ground = |x: f32, y: f32| {
            let p = back.point(v3((x - 0.5 * w as f32) * pixel, (0.5 * h as f32 - y) * pixel, 0.0));
            p - back.z * (p.y / back.z.y)
        };
        let soft = SOFT * 2.0 * view.half();
        let room = |b: Aabb| Aabb::new(b.lo - V3::splat(8.0 * soft), b.hi + V3::splat(8.0 * soft));
        let seen = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(x, y)| ground(x * w as f32, y * h as f32));
        let seen = room(seen.iter().fold(Aabb::EMPTY, |all, p| Aabb::new(all.lo.min(*p), all.hi.max(*p))));
        let casts = || scene.items.iter().filter(|i| !i.off_camera && !i.shape.mesh.p.is_empty()).map(|i| (i, i.shape.bounds().transformed(&i.xf[0]))).filter(|(_, b)| {
            b.hi.y > 0.0 && b.lo.x < seen.hi.x && seen.lo.x < b.hi.x && b.lo.z < seen.hi.z && seen.lo.z < b.hi.z
        });
        let all = casts().fold(Aabb::EMPTY, |all, (_, b)| all.union(&b));
        if all.is_empty() {
            return None;
        }
        let (lo, hi) = (room(all).lo.max(seen.lo), room(all).hi.min(seen.hi));
        let cell = (hi.x - lo.x).max(hi.z - lo.z) / CELLS;
        let (wide, high) = ((((hi.x - lo.x) / cell).ceil() as usize).next_multiple_of(LANES), ((hi.z - lo.z) / cell).ceil() as usize);
        let mut lowest = Lowest::new(wide * PLACES, high * PLACES);
        let each = PLACES as f32 / cell;
        let to = Xf { x: V3::X * each, y: V3::Y, z: V3::Z * each, o: v3(-lo.x, 0.0, -lo.z) * each };
        casts().for_each(|(i, _)| lowest.take(&i.shape.mesh, &(to * i.xf[0])));
        let mut shadow = Shadow { cells: vec![0.0; wide * high], wide, high, from: [0.0; 2], right: [0.0; 2], down: [0.0; 2] };
        for (k, net) in nets(&lowest, soft).into_iter().enumerate() {
            shadow.add(net, soft / cell * (1 << k) as f32);
        }
        let on_net = |p: V3| [(p.x - lo.x) / cell, (p.z - lo.z) / cell];
        let [from, right, down] = [ground(0.0, 0.0), ground(1.0, 0.0), ground(0.0, 1.0)].map(on_net);
        (shadow.from, shadow.right, shadow.down) = (from, from_fn(|a| right[a] - from[a]), from_fn(|a| down[a] - from[a]));
        Some(shadow)
    }

    /// Add what is missing on a net where every cell spreads that so many cells far.
    fn add(&mut self, net: Vec<f32>, far: f32) {
        if net.iter().all(|c| *c == 0.0) {
            return;
        }
        let reach = (2.5 * far).ceil() as usize;
        let parts: Vec<f32> = (0..=reach).map(|k| (-0.5 * (k as f32 / far).powi(2)).exp()).collect();
        let all = DARK.sqrt() / (2.0 * parts.iter().sum::<f32>() - parts[0]);
        // Down first, with room beside every row, and then across.
        let room = reach.next_multiple_of(LANES);
        let mut row = vec![0.0; self.wide + 2 * room];
        for (y, out) in self.cells.chunks_exact_mut(self.wide).enumerate() {
            for (k, o) in row[room..room + self.wide].chunks_exact_mut(LANES).enumerate() {
                let near = |y: usize| Fx8::load(&net[y * self.wide + k * LANES..][..LANES]);
                let mut sum = near(y) * parts[0];
                for (d, part) in parts.iter().enumerate().skip(1) {
                    if y >= d { sum += near(y - d) * *part; }
                    if y + d < self.high { sum += near(y + d) * *part; }
                }
                (sum * all).store(o);
            }
            for (k, o) in out.chunks_exact_mut(LANES).enumerate() {
                let at = |x: usize| Fx8::load(&row[x..x + LANES]);
                let x = room + k * LANES;
                let sum = parts.iter().enumerate().skip(1).fold(at(x) * parts[0], |sum, (d, part)| sum + (at(x - d) + at(x + d)) * *part);
                (Fx8::load(o) + sum * all).store(o);
            }
        }
    }

    /// Which share of the light is missing in eight pixels from `x` on. None if that cannot be seen.
    #[inline(always)]
    pub fn at(&self, x: usize, y: usize) -> Option<Fx8> {
        let (x, y) = (Fx8::from_array(from_fn(|l| l as f32)) + (x as f32 + 0.5), y as f32 + 0.5);
        let [u, v] = from_fn(|a| x.mul_add(Fx8::splat(self.right[a]), Fx8::splat(self.from[a] + self.down[a] * y - 0.5)));
        let inside = |c: Fx8, end: usize| Fx8::zero().le(c) & c.lt(Fx8::splat(end as f32 - 1.0));
        let inside: Mx8 = inside(u, self.wide) & inside(v, self.high);
        if !inside.any() {
            return None;
        }
        let (left, up) = (u.floor(), v.floor());
        let at = up.to_int() * Ix8::splat(self.wide as i32) + left.to_int();
        let cell = |d: usize| Fx8::gather(&self.cells, at + Ix8::splat(d as i32));
        let (right, low) = (u - left, v - up);
        let across = |d: usize| {
            let first = cell(d);
            right.mul_add(cell(d + 1) - first, first)
        };
        let first = across(0);
        let dark = inside.select(low.mul_add(across(self.wide) - first, first), Fx8::zero());
        Fx8::splat(UNSEEN).lt(dark).any().then_some(dark)
    }
}

/// Which share of every cell of the ground has something above it, on a net each for what touches the ground, for what is higher, and for
/// what is higher still. The latter counts less the higher it is.
fn nets(lowest: &Lowest, soft: f32) -> [Vec<f32>; 3] {
    let (wide, high) = (lowest.wide / PLACES, lowest.high / PLACES);
    let mut nets = [(); 3].map(|_| vec![0.0; wide * high]);
    let [first, second] = HIGH.map(|h| h * soft);
    for y in 0..lowest.high {
        for (k, up) in lowest.row(y).chunks_exact(LANES).enumerate() {
            let up = Fx8::load(up).max(Fx8::splat(1e-6));
            let left = (Fx8::splat(second) / up).min(Fx8::one());
            let there = left * left * (1.0 / (PLACES * PLACES) as f32);
            let (low, top) = ((up * (-1.0 / first) + 1.0).saturate(), ((up - Fx8::splat(first)) * (1.0 / (second - first))).saturate());
            let cells = y / PLACES * wide + k * LANES / PLACES;
            for (net, share) in nets.iter_mut().zip([low, Fx8::one() - low - top, top]) {
                let sum = (there * share).to_array();
                net[cells..cells + LANES / PLACES].iter_mut().zip(sum.chunks_exact(PLACES)).for_each(|(c, s)| *c += s.iter().sum::<f32>());
            }
        }
    }
    nets
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::thing;
    use crate::Lines;
    use em_geo::shapes;

    /// What is missing 10 cm above a plate, at its edge and beside it: the plate is 20 cm wide and `up` cm above the ground, and one looks down on
    /// it from above, where a cm is two pixels.
    fn across(up: f32) -> [f32; 3] {
        let scene = Scene { items: vec![thing(shapes::rounded_box(v3(20.0, 2.0, 20.0), 0.0, 1), Xf::translate(v3(0.0, up, 0.0)), [0.6; 3])], ..Scene::default() };
        let view = View { eye: Xf { x: V3::X, y: V3::Z, z: -V3::Y, o: v3(0.0, 0.0, -60.0) }, lines: Lines::Parallel(40.0, 200.0) };
        let shadow = Shadow::new(&scene, &view, 160, 160).expect("there is one");
        [80, 100, 104].map(|x| shadow.at(x / LANES * LANES, 80).map_or(0.0, |dark| dark.lane(x % LANES)))
    }

    #[test]
    fn what_hangs_higher_has_a_wider_and_paler_shadow() {
        let [stands, low, high, far] = [0.0, 4.0, 12.0, 40.0].map(across);
        // Something as large as that hides all of the sky from its middle, half of it from its edge, and next to nothing from twice as
        // far away as its shadow spreads.
        for (dark, wanted) in stands.into_iter().zip([1.0, 0.45, 0.13]) {
            assert!((dark / DARK - wanted).abs() < 0.02, "{stands:?}");
        }
        assert!(stands[0] > high[0] + 0.1 && low[2] > 2.0 * stands[2] && high[2] > low[2], "{stands:?} {low:?} {high:?}");
        assert!(far.iter().all(|dark| *dark > 0.0 && *dark < 0.03), "{far:?}");
    }

    #[test]
    fn there_is_no_shadow_where_the_ground_cannot_be_seen() {
        let block = |y: f32| Scene { items: vec![thing(shapes::rounded_box(V3::splat(2.0), 0.0, 1), Xf::translate(v3(0.0, y, 0.0)), [0.6; 3])], ..Scene::default() };
        let along = View { eye: Xf::translate(v3(0.0, 0.0, -9.0)), lines: Lines::Parallel(4.0, 20.0) };
        let down = View { eye: Xf { x: V3::X, y: V3::Z, z: -V3::Y, o: v3(0.0, 0.0, -9.0) }, lines: Lines::Parallel(4.0, 20.0) };
        assert!(Shadow::new(&block(0.0), &along, 80, 80).is_none() && Shadow::new(&block(-5.0), &down, 80, 80).is_none());
        assert!(Shadow::new(&block(0.0), &down, 80, 80).is_some() && Shadow::new(&Scene::default(), &down, 80, 80).is_none());
    }
}
