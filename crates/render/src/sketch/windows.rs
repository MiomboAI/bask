//! Windows shine into a room with all that is seen through them, be it the sky or what
//! stands outside in the light that there is. What stands there is looked up once for each,
//! on the whole: by the direction, from points all over it.

use super::outside::{look, Shade};
use super::sides::Sides;
use super::table::{Grid, Table};
use crate::lights::{share_of, Looks};
use crate::prepare::Prepared;
use em_base::sampler::plain;
use em_base::{par, Fx8, Ix8, V3x8, LANES, V3};
use std::array::from_fn;

/// Directions along each side of a square that stands for all there are outwards, for a
/// window or two and for each of many. Eight rays tell what is there.
const FINE: usize = 12;
const COARSE: usize = 6;

pub struct Window {
    c: V3,
    u: V3,
    v: V3,
    area: f32,
    /// Outwards, and two ways across it.
    n: V3,
    across: [V3; 2],
    /// Light of what stands there, by the direction, and the share of the sky beside it.
    shows: Table<4>,
}

impl Window {
    /// All of a scene, under a sky that gives `open` to surfaces that see all of it; and
    /// which share of that gets to surfaces before them.
    pub fn all(r: &Prepared, open: &Sides) -> (Vec<Window>, V3) {
        let list = r.lights.openings();
        let side = if list.len() > 2 { COARSE } else { FINE };
        let (all, shades): (Vec<Window>, Vec<Shade>) = par::map(list.len(), |k| Window::new(r, open, list[k].axes(), side)).into_iter().unzip();
        (all, shades.into_iter().fold(Shade::default(), Shade::and).left())
    }

    fn new(r: &Prepared, open: &Sides, [c, u, v]: [V3; 3], side: usize) -> (Window, Shade) {
        let (n, a) = (u.cross(v), u.norm());
        let (area, n) = (4.0 * n.len(), n.norm());
        let across = [a, n.cross(a)];
        let rays: Vec<(V3, V3)> = (0..side * side).flat_map(|k| {
            let which = Ix8::from_array(from_fn(|l| (k * LANES + l) as i32));
            let ([a, b, _], [x, y, _]) = (plain(which, 10), plain(which, 11));
            let on = |v: Fx8, k: usize| (v + k as f32) * (2.0 / side as f32) - 1.0;
            let (a, b) = (on(a, k % side), on(b, k / side));
            let (a, b) = ((a + b) * 0.5, (a - b) * 0.5);
            let up = Fx8::one() - a.abs() - b.abs();
            let d = (V3x8::splat(across[0]) * a + V3x8::splat(across[1]) * b + V3x8::splat(n) * up).norm();
            let o = V3x8::splat(c) + V3x8::splat(u) * (x * 2.0 - 1.0) + V3x8::splat(v) * (y * 2.0 - 1.0);
            (0..LANES).map(move |l| (o.lane(l), d.lane(l)))
        }).collect();
        let (found, shade) = look(r, open, &rays);
        let mut shows = Table::new(Grid::new(side, side, 0), [0.0; 4]);
        let mut lines = shows.parts(side).remove(0);
        for (k, some) in found.chunks(LANES).enumerate() {
            let sum = some.iter().fold(V3::ZERO, |sum, f| sum + f.light);
            let sky = some.iter().filter(|f| f.sky).count() as f32;
            lines.put_one((k % side, k / side), [sum.x, sum.y, sum.z, sky].map(|v| v / LANES as f32));
        }
        (Window { c, u, v, area, n, across, shows }, shade)
    }

    /// Looks from the places `p` at the points `(x, y)` of its unit square.
    #[inline(always)]
    pub fn at(&self, r: &Prepared, p: V3x8, (x, y): (Fx8, Fx8)) -> Looks {
        let on = |v: Fx8| v * 2.0 - 1.0;
        let to = V3x8::splat(self.c) + V3x8::splat(self.u) * on(x) + V3x8::splat(self.v) * on(y) - p;
        let far2 = to.len2().max(Fx8::splat(1e-8));
        let dist = far2.sqrt();
        let d = to / dist;
        let lean = d.dot(V3x8::splat(self.n));
        // It is not seen from outside.
        let pdf = lean.gt(Fx8::splat(1e-4)).select(far2 / (lean * self.area), Fx8::zero());
        let mut looks = Looks::at_places(d, dist, self.light(r, d));
        looks.pdf = pdf;
        looks
    }

    /// The same at the point that is seen nearest to the directions `d`, or rather in its
    /// middle if the `lobe` around them is a wide one.
    #[inline(always)]
    pub fn near(&self, r: &Prepared, p: V3x8, d: V3x8, lobe: Fx8) -> Looks {
        let (n, to) = (V3x8::splat(self.n), V3x8::splat(self.c) - p);
        // Where a way leads past it one follows it far out.
        let far = to.len2().sqrt() * 8.0;
        let way = to.dot(n) / d.dot(n);
        let way = (way.gt(Fx8::zero()) & way.lt(far)).select(way, far);
        let q = d * way - to;
        let share = share_of(Fx8::splat(self.area), to, n, lobe);
        let on = |a: V3| q.dot(V3x8::splat(a / a.len2())).clamp(-1.0, 1.0) * share * 0.5 + 0.5;
        self.at(r, p, (on(self.u), on(self.v)))
    }

    /// What is seen in the directions `d`, which lead outwards.
    #[inline(always)]
    fn light(&self, r: &Prepared, d: V3x8) -> V3x8 {
        let [a, b] = self.across.map(|a| d.dot(V3x8::splat(a)));
        let all = a.abs() + b.abs() + d.dot(V3x8::splat(self.n)).max(Fx8::splat(1e-6));
        let g = self.shows.g;
        let on = |v: Fx8| ((v / all + 1.0) * (0.5 * g.w as f32) - 0.5).clamp(0.0, g.w as f32 - 1.0);
        let (x, y) = (on(a + b), on(a - b));
        let first = |v: Fx8| v.floor().min(Fx8::splat(g.w as f32 - 2.0));
        let (i, j) = (first(x), first(y));
        let (fx, fy, i, j) = (x - i, y - j, i.to_array(), j.to_array());
        let mut sum = [Fx8::zero(); 4];
        for (dx, dy, share) in [(0, 0, fx.inv() * fy.inv()), (1, 0, fx * fy.inv()), (0, 1, fx.inv() * fy), (1, 1, fx * fy)] {
            let of = self.shows.each(&from_fn(|l| (i[l] as usize + dx, j[l] as usize + dy)));
            sum = from_fn(|k| of[k].mul_add(share, sum[k]));
        }
        let [red, green, blue, open] = sum;
        V3x8::new(red, green, blue) + r.lights.glance(d) * open
    }
}
