//! Windows: openings through which the light from outside is sampled. Where
//! they are is found by `gaps`.

use crate::env::EnvMap;
use crate::lights::Glow;
use crate::table::{Grid, Table};
use em_base::{Fx8, Mx8, V3x8, LANES, V3};
use std::f32::consts::TAU;
use std::sync::Arc;

/// Cells along the longer side of the picture that a window makes.
const CELLS: f32 = 40.0;
/// Points along each side of the grid of those worth a look.
const LOOKS: usize = 64;

/// A parallelogram by its centre and half-axes.
#[derive(Clone, Copy, Debug)]
pub struct Pane {
    pub c: V3,
    pub u: V3,
    pub v: V3,
}

impl Pane {
    /// The point at `(x, y)`, both from -1 to 1.
    pub fn at(&self, x: f32, y: f32) -> V3 {
        self.c + self.u * x + self.v * y
    }

    pub fn area(&self) -> f32 {
        4.0 * self.u.cross(self.v).len()
    }

    /// The same with `by` cm more on every side.
    pub fn wider(&self, by: f32) -> Pane {
        let longer = |a: V3| a * (1.0 + by / a.len());
        Pane { u: longer(self.u), v: longer(self.v), ..*self }
    }

    pub fn normal(&self) -> V3 {
        self.u.cross(self.v).norm()
    }

    /// Vectors whose products with a way from the centre say how far it goes
    /// along each half-axis. These may be oblique.
    fn rulers(&self) -> [V3; 2] {
        let (uu, uv, vv) = (self.u.len2(), self.u.dot(self.v), self.v.len2());
        let det = uu * vv - uv * uv;
        [(self.u * vv - self.v * uv) / det, (self.v * uu - self.u * uv) / det]
    }

    /// Distance along `d` at which a ray from `p` passes.
    pub fn cross(&self, p: V3, d: V3) -> Option<f32> {
        let n = self.normal();
        let t = (self.c - p).dot(n) / d.dot(n);
        let q = p + d * t - self.c;
        (t > 0.0 && self.rulers().iter().all(|r| q.dot(*r).abs() <= 1.0)).then_some(t)
    }
}

/// A pane that lets the environment in.
#[derive(Clone)]
pub struct Opening {
    pane: Pane,
    n: V3,
    area: f32,
    /// Mean luminance seen through it.
    lum: f32,
    /// How the light is spread over it, if that is known.
    picture: Option<Arc<Picture>>,
}

/// Openings that a ray is cut with all together.
#[derive(Clone, Default)]
pub struct Openings {
    list: Vec<Opening>,
    eights: Vec<Eight>,
}

/// Eight panes: centres, normals and rulers. Spare ones are never met.
#[derive(Clone)]
struct Eight {
    c: V3x8,
    n: V3x8,
    x: V3x8,
    y: V3x8,
}

/// Where a ray passes an opening.
#[derive(Clone, Copy)]
pub struct Pass {
    /// Place of the opening in the list.
    pub which: usize,
    /// Distance along the ray, and the point of the unit square.
    pub t: f32,
    pub x: f32,
    pub y: f32,
}

/// Brightness over an opening.
struct Picture {
    table: Table,
    /// Points worth a look, with the brightness there relative to the mean.
    looks: Grid<(f32, f32, f32)>,
}

/// A look through an opening.
pub struct Glimpse {
    pub d: V3,
    /// Solid-angle density of such looks.
    pub pdf: f32,
    /// Luminance there, if there is a picture of the view.
    pub lum: Option<f32>,
}

impl Opening {
    pub fn new(pane: Pane, lum: f32) -> Opening {
        Opening { pane, n: pane.normal(), area: pane.area(), lum, picture: None }
    }

    /// The same with `by` cm more on every side, but without a picture.
    pub fn wider(&self, by: f32) -> Opening {
        Opening::new(self.pane.wider(by), self.lum)
    }

    /// An opening in scenery that `env` is a picture of. The picture sticks to
    /// the pane, so each spot of the pane looks the same from everywhere.
    pub fn onto(pane: &Pane, env: &EnvMap, center: V3) -> Option<Opening> {
        // Between texels the picture is smooth, so the light of a window
        // reaches a little past its edge. It is part of the opening too.
        let to = pane.c - center;
        let texel = to.len() * TAU / env.map.w as f32 / to.norm().dot(pane.normal()).abs().max(0.1);
        let o = Opening::new(pane.wider(1.5 * texel), 0.0);
        let cell = 2.0 * o.pane.u.len().max(o.pane.v.len()) / CELLS;
        let [w, h] = [o.pane.u, o.pane.v].map(|a| (2.0 * a.len() / cell).round().max(1.0) as usize);
        let light = |x: usize, y: usize| {
            let q = o.point((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            env.radiance(V3x8::splat(center), V3x8::splat((q - center).norm())).lane(0).luma()
        };
        let mean = Table::new(w, h, light).sum / (w * h) as f32;
        // Dark spots keep a small share: the picture is only this fine.
        let table = Table::new(w, h, |x, y| light(x, y) + 0.03 * mean);
        let looks = Grid::new(LOOKS, |a, b| {
            let (x, y) = table.sample(a, b);
            (x, y, table.density(x, y))
        });
        (mean > 0.0).then(|| Opening { lum: mean, picture: Some(Arc::new(Picture { table, looks })), ..o })
    }

    /// Area as seen from direction `d`.
    pub fn area_from(&self, d: V3) -> f32 {
        self.area * self.n.dot(d).abs()
    }

    /// Point at `(x, y)` of the unit square.
    pub fn point(&self, x: f32, y: f32) -> V3 {
        self.pane.at(2.0 * x - 1.0, 2.0 * y - 1.0)
    }

    /// How it shines from some distance, with light of colour `tint`.
    pub fn glow(&self, tint: V3) -> Glow {
        Glow {
            c: self.pane.c,
            r: self.pane.u.len() + self.pane.v.len(),
            far: false,
            n: self.n,
            both: true,
            bent: 0.0,
            focus: 0.0,
            power: self.lum * self.area,
            near2: self.area * 0.1,
            tint,
        }
    }

    /// Look from `p` at a point of the opening.
    pub fn sample(&self, p: V3, (a, b): (f32, f32)) -> Option<Glimpse> {
        let (x, y, share) = self.picture.as_ref().map_or((a, b, 1.0), |i| *i.looks.at(a, b));
        let d = self.point(x, y) - p;
        let r = d.len().max(1e-4);
        let cos = d.dot(self.n).abs() / r;
        let lum = self.picture.is_some().then_some(self.lum * share);
        (cos > 1e-4).then(|| Glimpse { d: d / r, pdf: share * r * r / (self.area * cos), lum })
    }

    /// Its middle and its half-axes.
    pub fn axes(&self) -> [V3; 3] {
        [self.pane.c, self.pane.u, self.pane.v]
    }

    /// Density of `sample` in direction `d` for a ray that passes there.
    pub fn density(&self, d: V3, at: Pass) -> f32 {
        let share = self.picture.as_ref().map_or(1.0, |i| i.table.density(at.x, at.y));
        share * at.t * at.t / (self.area * d.dot(self.n).abs().max(1e-4))
    }
}

impl Openings {
    pub fn new(list: Vec<Opening>) -> Openings {
        let eight = |some: &[Opening]| {
            let v = |f: &dyn Fn(&Pane) -> V3| V3x8::from_lanes(|l| some.get(l).map_or(V3::ZERO, |o| f(&o.pane)));
            Eight { c: v(&|p| p.c), n: v(&|p| p.normal()), x: v(&|p| p.rulers()[0]), y: v(&|p| p.rulers()[1]) }
        };
        Openings { eights: list.chunks(LANES).map(eight).collect(), list }
    }

    pub fn list(&self) -> &[Opening] {
        &self.list
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The first of the list that a ray from `p` along `d` goes through.
    #[inline]
    pub fn first(&self, p: V3, d: V3) -> Option<Pass> {
        self.eights.iter().enumerate().find_map(|(k, e)| {
            let (t, x, y, met) = e.cross(p, d);
            met.each().next().map(|l| Pass { which: k * LANES + l, t: t.lane(l), x: x.lane(l) * 0.5 + 0.5, y: y.lane(l) * 0.5 + 0.5 })
        })
    }

    /// Does a ray from `p` along `d` go out through one of them, along its normal, before it
    /// has come `far`? What is seen right beside one, but lies behind it, belongs to it too.
    pub fn lead(&self, p: V3, d: V3, far: f32) -> bool {
        const RIM: f32 = 1.25;
        const BEHIND: f32 = 5.0;
        let one = Fx8::one();
        self.eights.iter().any(|e| {
            let (t, x, y, met) = e.within(p, d, RIM);
            let out = V3x8::splat(d).dot(e.n);
            let inside = x.abs().le(one) & y.abs().le(one) & t.lt(Fx8::splat(far));
            let beside = ((Fx8::splat(far) - t) * out).gt(Fx8::splat(BEHIND));
            (met & out.gt(Fx8::zero()) & (inside | beside)).any()
        })
    }

    /// How many it goes through.
    pub fn count(&self, p: V3, d: V3) -> u32 {
        self.eights.iter().map(|e| e.cross(p, d).3.bits().count_ones()).sum()
    }
}

impl Eight {
    /// Distances along `d` at which a ray from `p` passes, where, and whether
    /// it does.
    #[inline(always)]
    fn cross(&self, p: V3, d: V3) -> (Fx8, Fx8, Fx8, Mx8) {
        self.within(p, d, 1.0)
    }

    /// The same for panes that are `wider` by so many times.
    #[inline(always)]
    fn within(&self, p: V3, d: V3, wider: f32) -> (Fx8, Fx8, Fx8, Mx8) {
        let (p, d, one) = (V3x8::splat(p), V3x8::splat(d), Fx8::splat(wider));
        let t = (self.c - p).dot(self.n) / d.dot(self.n);
        let q = p + d * t - self.c;
        let (x, y) = (q.dot(self.x), q.dot(self.y));
        // Where there is no pane nothing is a number, and no number is less.
        (t, x, y, t.gt(Fx8::zero()) & x.abs().le(one) & y.abs().le(one))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, v3, Image};

    /// What `sample` reports is what `pdf` says of the same direction, and the
    /// mean of 1/pdf is the solid angle of the opening.
    #[test]
    fn densities_are_consistent() {
        let mut map = Image::new(64, 32);
        (0..64 * 32).for_each(|i| map.px[i] = V3::splat(1.0 + (i % 7) as f32));
        let env = EnvMap::new(map);
        let pane = Pane { c: v3(-200.0, 30.0, -40.0), u: v3(5.0, 0.0, 60.0), v: v3(0.0, 70.0, 8.0) };
        let p = v3(12.0, 5.0, 9.0);
        for o in [Opening::new(pane, 1.0), Opening::onto(&pane, &env, V3::ZERO).unwrap()] {
            let mut r = Rng::new(5);
            let n = 20_000;
            let all_around = |r: &mut Rng| {
                let (y, turn) = (r.range(-1.0, 1.0), TAU * r.f());
                let flat = (1.0 - y * y).sqrt();
                v3(flat * turn.cos(), y, flat * turn.sin())
            };
            let all = Openings::new(vec![o.clone()]);
            let through = (0..10 * n).filter(|_| all.first(p, all_around(&mut r)).is_some()).count();
            let angle = 2.0 * TAU * through as f32 / (10 * n) as f32;
            let mut sum = 0.0;
            for _ in 0..n {
                let g = o.sample(p, (r.f(), r.f())).unwrap();
                assert!(all.first(p, g.d).is_none_or(|at| (o.density(g.d, at) / g.pdf - 1.0).abs() < 0.02));
                sum += 1.0 / g.pdf / n as f32;
            }
            assert!((sum / angle - 1.0).abs() < 0.03, "{sum} for {angle}");
        }
    }
}
