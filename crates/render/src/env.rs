//! Light from outside the scene and how it is sampled.

use crate::table::{cells, Grid, Table};
use em_base::simd::{columns4, columns8};
use em_base::{par, v3, Fx8, Image, V3x8, LANES, V3};
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

/// Angular radius of the sun and the moon, radians.
pub const SUN_ANGLE: f32 = 0.004_65;

/// Cells along each side of the coarse picture, a few degrees each.
const COARSE: usize = 64;
/// Most directions along each side of the grid of those worth a look. All of
/// them together fit in the cache of one core.
const FINE: usize = 128;

/// Light from all around as a picture that can be looked up and sampled.
pub struct EnvMap {
    pub map: Image<V3>,
    weights: Weights,
    /// Mean radiance over the sphere, as far as it is sampled.
    pub mean: V3,
    /// Set when all directions have this same radiance, needing no tables.
    uniform: Option<V3>,
    /// Set when the picture shows things at a finite distance.
    near: Option<Near>,
    /// Directions worth a look, built when first sampled.
    rows: Table,
    looks: OnceLock<Grid<Look>>,
    /// The picture in few cells, spread over an octahedron.
    coarse: Grid<[f32; 4]>,
}

/// A direction in which to look for light, its density over solid angle, and
/// the light from there as seen from where the picture was taken; in a row
/// that loads in one go.
#[derive(Clone, Copy)]
#[repr(align(32))]
struct Look([f32; 8]);

/// Eight directions in which to look for light.
pub struct Looks {
    pub d: V3x8,
    /// Solid-angle density of such looks.
    pub pdf: Fx8,
    /// Light from there, as seen from the place where the picture was taken.
    pub light: V3x8,
}

/// How often each texel of a picture is looked at, against the others.
struct Weights {
    w: usize,
    h: usize,
    each: Vec<f32>,
    sum: f32,
}

/// Where a picture was taken, and how far from there each texel lies.
pub struct Near {
    pub center: V3,
    pub dist: Vec<f32>,
}

/// Where eight directions lie on a picture of all directions that is `w` by
/// `h` texels large.
#[inline(always)]
fn on_map(d: V3x8, w: usize, h: usize) -> (Fx8, Fx8) {
    ((d.x.atan2(-d.z) / TAU + 0.5) * w as f32, d.y.clamp(-1.0, 1.0).acos() / PI * h as f32)
}

pub fn dir_to_uv(d: V3) -> (f32, f32) {
    // Takes a third of the time that the functions for one number take.
    let (u, v) = on_map(V3x8::splat(d), 1, 1);
    (u.lane(0), v.lane(0))
}

pub fn uv_to_dir(u: f32, v: f32) -> V3 {
    way(azimuth(u), zenith(v))
}

/// The azimuth of a column and the angle of a row from the zenith, as sine and cosine,
/// and the way that both give together.
fn azimuth(u: f32) -> (f32, f32) {
    ((u - 0.5) * TAU).sin_cos()
}
fn zenith(v: f32) -> (f32, f32) {
    (v * PI).sin_cos()
}
fn way((sin, cos): (f32, f32), (out, up): (f32, f32)) -> V3 {
    v3(sin * out, up, -cos * out)
}

/// Places of directions on an octahedron that is unfolded to the unit square.
#[inline(always)]
fn fold(d: V3x8) -> (Fx8, Fx8) {
    let s = (d.x.abs() + d.y.abs() + d.z.abs()).recip();
    let (x, z) = (d.x * s, d.z * s);
    let up = d.y.ge(Fx8::zero());
    let (x, z) = (up.select(x, z.abs().inv().copysign(x)), up.select(z, x.abs().inv().copysign(z)));
    (x * 0.5 + 0.5, z * 0.5 + 0.5)
}

/// Inverse of `fold`.
fn unfold(u: f32, v: f32) -> V3 {
    let (x, z) = (2.0 * u - 1.0, 2.0 * v - 1.0);
    let y = 1.0 - x.abs() - z.abs();
    if y >= 0.0 { v3(x, y, z) } else { v3((1.0 - z.abs()).copysign(x), y, (1.0 - x.abs()).copysign(z)) }.norm()
}

/// Direction of the centre of texel `(x, y)`.
pub fn texel_dir(x: usize, y: usize, w: usize, h: usize) -> V3 {
    uv_to_dir((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32)
}

/// Solid angle of a texel in row `y`.
pub fn texel_angle(y: usize, w: usize, h: usize) -> f32 {
    2.0 * PI * PI / (w * h) as f32 * ((y as f32 + 0.5) / h as f32 * PI).sin()
}

/// Fill a row with what `f` finds in the direction of each place in it, eight at a time.
fn fill<T: Copy>(row: &mut [T], ways: impl Iterator<Item = V3>, f: impl Fn(V3x8) -> [T; LANES]) {
    let ways: Vec<V3> = ways.collect();
    for (row, ways) in row.chunks_mut(LANES).zip(ways.chunks(LANES)) {
        let all = f(V3x8::from_lanes(|l| ways[l.min(ways.len() - 1)]));
        row.copy_from_slice(&all[..row.len()]);
    }
}

impl EnvMap {
    /// Map of a function of direction.
    pub fn paint(w: usize, h: usize, f: impl Fn(V3x8) -> V3x8 + Sync) -> EnvMap {
        let around: Vec<_> = (0..w).map(|x| azimuth((x as f32 + 0.5) / w as f32)).collect();
        let mut map = Image::new(w, h);
        par::chunks_mut(&mut map.px, w, |y, row| {
            let zenith = zenith((y as f32 + 0.5) / h as f32);
            fill(row, around.iter().map(|a| way(*a, zenith)), |d| f(d).to_lanes());
        });
        EnvMap::new(map)
    }

    /// Even radiance from every direction, without allocating direction tables.
    pub fn uniform(c: V3) -> EnvMap {
        let map = Image { w: 1, h: 1, px: vec![c] };
        let weights = Weights { w: 1, h: 1, each: vec![1.0], sum: 1.0 };
        let rows = Table::new(1, 1, |_, _| 1.0);
        let coarse = Grid::rows(1, [c.x, c.y, c.z, 0.0], |_, _, _| {});
        EnvMap { mean: c, uniform: Some(c), map, weights, near: None, rows, looks: OnceLock::new(), coarse }
    }

    pub fn new(map: Image<V3>) -> EnvMap {
        EnvMap::sampled(map, |_, _| 1.0)
    }

    /// A picture taken from a point among the things it shows.
    pub fn around(map: Image<V3>, near: Near, share: impl Fn(usize, usize) -> f32) -> EnvMap {
        EnvMap { near: Some(near), ..EnvMap::sampled(map, share) }
    }

    /// `share` scales how often a texel is sampled relative to its brightness.
    fn sampled(map: Image<V3>, share: impl Fn(usize, usize) -> f32) -> EnvMap {
        let (w, h) = (map.w, map.h);
        let (mut each, mut rows, mut mean) = (Vec::with_capacity(w * h), vec![0.0; h], V3::ZERO);
        for (y, row) in rows.iter_mut().enumerate() {
            let (angle, mut sum) = (texel_angle(y, w, h), V3::ZERO);
            for x in 0..w {
                let (light, share) = (map.at(x, y), share(x, y));
                let weight = (light.luma() * share).max(1e-6) * angle;
                each.push(weight);
                *row += weight;
                sum += light * share;
            }
            mean += sum * (angle / (4.0 * PI));
        }
        let rows = Table::new(1, h, |_, y| rows[y]);
        let weights = Weights { w, h, each, sum: rows.sum };
        // A spot that is dark in the picture may still be bright from nearby.
        let least = V3x8::splat(mean * 0.01);
        let from = |d: V3x8| texel(&map, d).max(least);
        let coarse = Grid::rows(COARSE, [0.0; 4], |u, v, row| {
            fill(row, u.iter().map(|u| unfold(*u, v)), |d| from(d).to_lanes().map(|c| [c.x, c.y, c.z, 0.0]))
        });
        EnvMap { mean, uniform: None, map, weights, near: None, rows, looks: OnceLock::new(), coarse }
    }

    fn looks(&self) -> &Grid<Look> {
        self.looks.get_or_init(|| {
            let (w, h) = (self.map.w, self.map.h);
            let least = V3x8::splat(self.mean * 0.01);
            let from = |d: V3x8| texel(&self.map, d).max(least);
            Grid::rows((w / 2).clamp(32, FINE), Look([0.0; 8]), |u, v, looks| {
                // All of them lie in one row of the picture, so no other needs a table.
                let (y, down) = self.rows.row(v);
                let (row, zenith) = (Table::new(w, 1, |x, _| self.weights.each[y * w + x]), zenith((y as f32 + down) / h as f32));
                fill(looks, row.along(u, 0.5).map(|(u, _)| way(azimuth(u), zenith)), |d| {
                    let (c, pdf) = (from(d), self.weights.density(d));
                    columns8([d.x, d.y, d.z, pdf, c.x, c.y, c.z, Fx8::zero()].map(Fx8::to_array).each_ref()).map(|look| Look(look.to_array()))
                })
            })
        })
    }

    /// Looks different from different places.
    pub fn is_near(&self) -> bool {
        self.near.is_some()
    }

    /// Radiance arriving at `p` from direction `d`.
    pub fn radiance(&self, p: V3x8, d: V3x8) -> V3x8 {
        if let Some(c) = self.uniform {
            return V3x8::splat(c);
        }
        texel(&self.map, self.near.as_ref().map_or(d, |n| n.meet(p, d, self.map.w, self.map.h).1))
    }

    /// Roughly the radiance from direction `d`, never quite dark. Takes a
    /// tenth of the time that `radiance` does.
    #[inline(always)]
    pub fn glance(&self, d: V3x8) -> V3x8 {
        if let Some(c) = self.uniform {
            return V3x8::splat(c);
        }
        let (u, v) = fold(d);
        let [x, y, z, _] = columns4(self.coarse.at8(u, v));
        V3x8::new(x, y, z)
    }

    /// How far it is from `p` along `d` to what the picture shows there.
    pub fn distance(&self, p: V3, d: V3) -> f32 {
        let meet = |n: &Near| n.meet(V3x8::splat(p), V3x8::splat(d), self.map.w, self.map.h).0.lane(0);
        self.near.as_ref().map_or(f32::INFINITY, meet)
    }

    /// Directions chosen in proportion to brightness.
    #[inline(always)]
    pub fn sample(&self, u: Fx8, v: Fx8) -> Looks {
        let [dx, dy, dz, pdf, x, y, z, _] = columns8(self.looks().at8(u, v).map(|l| &l.0));
        Looks { d: V3x8::new(dx, dy, dz), pdf, light: V3x8::new(x, y, z) }
    }

    /// Solid-angle density of `sample` in direction `d`.
    pub fn pdf(&self, d: V3x8) -> Fx8 {
        self.weights.density(d)
    }
}

/// A picture of all directions seen in direction `d`, smooth between texels.
fn texel(map: &Image<V3>, d: V3x8) -> V3x8 {
    let (x, y) = on_map(d, map.w, map.h);
    let (x, y) = (x - 0.5, y - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    // Wraps around the horizon and ends at the poles.
    let (none, all) = (Fx8::zero(), Fx8::splat(map.w as f32));
    let wrap = |x: Fx8| x + x.lt(none).select(all, none) - x.ge(all).select(all, none);
    let at = |x: Fx8, y: Fx8| V3x8::load_at(&map.px, &cells(wrap(x), y, map.w, map.h));
    let row = |y: Fx8| V3x8::mix(at(x0, y), at(x0 + 1.0, y), fx);
    V3x8::mix(row(y0), row(y0 + 1.0), fy)
}

impl Weights {
    /// Solid-angle density of directions drawn by them.
    fn density(&self, d: V3x8) -> Fx8 {
        let (x, y) = on_map(d, self.w, self.h);
        let round = (d.x.sq() + d.z.sq()).sqrt().max(Fx8::splat(1e-4));
        let often = Fx8::load_at(&self.each, &cells(x, y, self.w, self.h)) * (self.w * self.h) as f32 / self.sum;
        often / (round * (2.0 * PI * PI))
    }
}

impl Near {
    /// How far a ray from `p` along `d` goes until it meets what the picture
    /// shows, and in which direction from the centre that lies.
    ///
    /// The ray is cut with the sphere on which the texel in question lies,
    /// which names a new texel, and so on; the offset of `p` is small against
    /// the distances, so this settles within a few steps.
    fn meet(&self, p: V3x8, d: V3x8, w: usize, h: usize) -> (Fx8, V3x8) {
        let o = p - V3x8::splat(self.center);
        let b = o.dot(d);
        let miss2 = o.len2() - b.sq();
        let (mut t, mut way) = (Fx8::zero(), d);
        for _ in 0..3 {
            let (x, y) = on_map(way, w, h);
            let r = Fx8::load_at(&self.dist, &cells(x, y, w, h));
            t = (r.sq() - miss2).max(Fx8::zero()).sqrt() - b;
            way = V3x8::select(t.is_finite(), (o + d * t).norm(), d);
        }
        (t, way)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Inside a sphere of radius 100 painted with its own direction, any point
    /// must see the paint where its ray really meets the sphere.
    #[test]
    fn pictures_taken_nearby_shift_with_the_viewer() {
        let (w, h) = (256, 128);
        let mut map = Image::new(w, h);
        (0..w * h).for_each(|i| map.px[i] = texel_dir(i % w, i / w, w, h) + V3::ONE);
        let c = v3(5.0, 80.0, -3.0);
        let e = EnvMap::around(map, Near { center: c, dist: vec![100.0; w * h] }, |_, _| 1.0);
        for (p, d) in [(v3(30.0, 60.0, 10.0), v3(0.2, 0.1, -1.0)), (v3(-20.0, 95.0, 25.0), v3(-1.0, -0.4, 0.3))] {
            let (o, d) = (p - c, d.norm());
            let t = -o.dot(d) + (o.dot(d).powi(2) - o.len2() + 1e4).sqrt();
            let want = (o + d * t) / 100.0 + V3::ONE;
            let (p, c, d) = (V3x8::splat(p), V3x8::splat(c), V3x8::splat(d));
            assert!((e.radiance(p, d).lane(3) - want).len() < 0.02);
            assert!((e.glance(d) - e.radiance(c, d)).lane(3).len() < 0.05);
        }
    }

    /// Also in a row that does not end with a whole number of eights.
    #[test]
    fn every_texel_is_painted_with_its_own_direction() {
        let (w, h) = (37, 19);
        let e = EnvMap::paint(w, h, |d| d + V3x8::splat(V3::ONE));
        for i in 0..w * h {
            assert!((e.map.px[i] - texel_dir(i % w, i / w, w, h) - V3::ONE).len() < 1e-6, "{i}");
        }
    }

    /// The part of a picture that is not to be sampled is hardly looked at, and its light
    /// does not count.
    #[test]
    fn half_a_picture_can_be_left_out() {
        let (w, h) = (24, 16);
        let near = Near { center: V3::ZERO, dist: vec![100.0; w * h] };
        let e = EnvMap::around(Image { w, h, px: vec![V3::splat(2.0); w * h] }, near, |_, y| (y >= h / 2) as u32 as f32);
        assert!((e.mean - V3::ONE).len() < 0.01, "{:?}", e.mean);
        let pdf = e.pdf(V3x8::from_lanes(|l| v3(1.0, if l < 4 { 0.8 } else { -0.8 }, 0.3 * l as f32).norm()));
        assert!((0..LANES).all(|l| if l < 4 { pdf.lane(l) < 1e-5 } else { (pdf.lane(l) * 2.0 * PI - 1.0).abs() < 0.05 }), "{pdf:?}");
    }

    /// What is black in a picture is given a hundredth of the mean at a glance.
    #[test]
    fn a_glance_is_never_quite_dark() {
        let mut map = Image::new(32, 16);
        map.px[..256].fill(V3::splat(2.0));
        let e = EnvMap::new(map);
        let [up, down] = [V3::Y, -V3::Y].map(|d| e.glance(V3x8::splat(d)).lane(0));
        assert!((up - V3::splat(2.0)).len() < 1e-5 && (down - e.mean * 0.01).len() < 1e-7, "{up:?} {down:?}");
    }

    #[test]
    fn sampling_density_integrates_to_one_and_matches() {
        let mut m = Image::new(64, 32);
        for (i, p) in m.px.iter_mut().enumerate() {
            let d = uv_to_dir((i % 64) as f32 / 64.0, (i / 64) as f32 / 32.0);
            *p = V3::splat(1.0 + 60.0 * d.dot(v3(0.6, 0.64, 0.48)).max(0.0).powi(30));
        }
        let e = EnvMap::new(m);
        // Mean of 1/pdf over samples is the sphere's solid angle; that of
        // light/pdf is all the light there is.
        let (mut s, mut light) = (0.0, V3::ZERO);
        let n = 20_000;
        for i in (0..n).step_by(8) {
            let at = |f: &dyn Fn(usize) -> f32| Fx8::from_array(std::array::from_fn(|l| f(i + l)));
            let (u, v) = (at(&|i| (i as f32 + 0.5) / n as f32), at(&|i| (i as u32).reverse_bits() as f32 / 4_294_967_296.0));
            let l = e.sample(u, v);
            let w = (l.pdf * n as f32).recip();
            s += w.sum();
            light += V3::new((l.light.x * w).sum(), (l.light.y * w).sum(), (l.light.z * w).sum());
            assert!((e.pdf(l.d) / l.pdf - Fx8::one()).abs().lt(Fx8::splat(0.01)).all());
        }
        assert!((s - 4.0 * PI).abs() < 0.3, "{s}");
        assert!((light.luma() / (e.mean.luma() * 4.0 * PI) - 1.0).abs() < 0.03, "{light:?} {:?}", e.mean);
    }

    #[test]
    fn uniform_and_unsampled_maps_skip_direction_tables() {
        let c = v3(0.4, 0.7, 1.1);
        let u = EnvMap::uniform(c);
        assert!(u.looks.get().is_none() && u.map.px.len() == 1);
        let d = V3x8::from_lanes(|l| uv_to_dir((l as f32 + 0.5) / 8.0, 0.3));
        assert_eq!(u.radiance(V3x8::zero(), d).lane(3), c);
        assert_eq!(u.glance(d).lane(5), c);

        let m = EnvMap::new(Image { w: 16, h: 8, px: vec![c; 128] });
        assert!(m.looks.get().is_none());
        let _ = m.glance(d);
        assert!(m.looks.get().is_none());
        let _ = m.sample(Fx8::splat(0.25), Fx8::splat(0.5));
        assert!(m.looks.get().is_some());
    }
}
