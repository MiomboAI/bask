//! Choosing where on which light to look, and how likely that choice was.

mod lamp;
mod tree;

use crate::env::{EnvMap, SUN_ANGLE};
use crate::openings::Opening;
use crate::prepare::Outside;
use crate::sky::Dome;
use crate::sunshine::Sunshine;
use em_base::V3;
use em_scene::{Light, LightShape};
use std::f32::consts::PI;
use std::sync::Arc;
use tree::{Tree, View};

pub(crate) use lamp::beam;
pub use tree::Glow;

pub struct Lights {
    /// The lights of the scene in their order there, then the sun.
    list: Vec<Light>,
    /// Chooses from the list, then the wide sky, then `openings`.
    tree: Tree,
    /// Chooses from the list only.
    lamps: Tree,
    env: Option<Arc<EnvMap>>,
    /// The sky in full detail, and how far the wind has carried its clouds.
    sky: Option<(Arc<Dome>, V3)>,
    /// Place of the sun in the list, and where it may shine.
    sun: Option<(u32, Option<Sunshine>)>,
    /// Where most of the light from outside comes in.
    openings: Vec<Opening>,
    /// Colour of the light from outside, of luminance 1.
    tint: V3,
}

pub struct LightSample {
    pub d: V3,
    /// Distance to the light; infinite for sun and sky.
    pub dist: f32,
    /// What it sends from there. Good enough to compare samples; `Lit::exact`
    /// has the last word.
    pub radiance: V3,
    /// Solid-angle density including the choice of light.
    pub pdf: f32,
    /// Which one of `Lights::list`; `None` for light from outside.
    pub lamp: Option<u32>,
    /// The sun: scenery that is otherwise only a picture can block it.
    pub sun: bool,
    guess: bool,
}

/// The lights as they shine on one place.
pub struct Lit<'a> {
    all: &'a Lights,
    p: V3,
    view: View<'a>,
}

impl Lights {
    pub fn new(lights: &[Light], outside: &Outside, sunshine: Option<Sunshine>) -> Lights {
        let env = outside.env.clone();
        let mean = env.as_ref().map_or(V3::ZERO, |e| e.mean);
        // An opening in the scene itself is the only way in for the light
        // outside; how bright it is from here is not known.
        let mut openings: Vec<Opening> = lights.iter().filter_map(|l| Opening::new(&l.shape, mean.luma())).collect();
        let wide = if openings.is_empty() { mean.luma() * PI } else { 0.0 };
        openings.extend(outside.scenery.iter().flat_map(|s| s.openings.iter().cloned()));
        // Index positions of scene lights must stay put; extras go last.
        let mut list = lights.to_vec();
        let sun = outside.sun.map(|(dir, lux)| {
            let emit = lux / (PI * SUN_ANGLE.sin().powi(2));
            list.push(Light::new(LightShape::Sun { dir, angle: SUN_ANGLE }, emit));
            (list.len() as u32 - 1, sunshine)
        });
        let tint = if mean.luma() > 0.0 { mean / mean.luma() } else { V3::ONE };
        let sky = Glow {
            c: V3::ZERO,
            r: f32::INFINITY,
            far: true,
            n: V3::ZERO,
            both: false,
            focus: 0.0,
            power: wide,
            near2: 1.0,
            tint,
        };
        let glows: Vec<Glow> =
            list.iter().map(lamp::glow).chain([sky]).chain(openings.iter().map(|o| o.glow(tint))).collect();
        let sky = outside.sky.clone().map(|s| (s, outside.drift));
        Lights { lamps: Tree::new(&glows[..list.len()]), list, tree: Tree::new(&glows), env, sky, sun, openings, tint }
    }

    /// The lights of the scene in their order there, then the sun.
    pub fn list(&self) -> &[Light] {
        &self.list
    }

    /// Place of the sun in `list`.
    pub fn sun(&self) -> Option<u32> {
        self.sun.as_ref().map(|s| s.0)
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty() && self.env.is_none()
    }

    /// Look at the lights from `p`, where only light from the side to which
    /// `n` points counts, or from everywhere if `n` is zero.
    #[inline(always)]
    pub fn at(&self, p: V3, n: V3) -> Lit<'_> {
        self.through(&self.tree, p, n)
    }

    /// The same without the light from outside, except for the sun.
    pub fn lamps_at(&self, p: V3, n: V3) -> Lit<'_> {
        self.through(&self.lamps, p, n)
    }

    #[inline(always)]
    fn through<'a>(&'a self, tree: &'a Tree, p: V3, n: V3) -> Lit<'a> {
        let view = tree.view(p, n);
        let view = match &self.sun {
            Some((i, Some(s))) if !s.may_reach(p) => view.without(*i),
            _ => view,
        };
        Lit { all: self, p, view }
    }

    /// Roughly how brightly `p` would be lit with nothing in the way, lux.
    pub fn level(&self, p: V3) -> f32 {
        self.at(p, V3::ZERO).view.total()
    }

    /// Radiance that light `i` sends along `d` to a place at distance `t`.
    pub fn radiance(&self, i: u32, p: V3, d: V3, t: f32) -> V3 {
        lamp::met(&self.list[i as usize], p, d, t).0
    }

    /// How far the air of the scene goes along a ray that leaves it: to the
    /// scenery around, where there is some.
    pub fn reach(&self, p: V3, d: V3) -> f32 {
        self.env.as_ref().map_or(f32::INFINITY, |e| e.distance(p, d))
    }
}

impl Lit<'_> {
    /// Colour of all light together, of luminance 1.
    pub fn tint(&self) -> V3 {
        self.view.tint()
    }

    /// Pick a light by `pick`, a point on it by `(u, v)`.
    #[inline(always)]
    pub fn sample(&self, pick: f32, (u, v): (f32, f32)) -> Option<LightSample> {
        let (i, chance) = self.view.pick(pick)?;
        let (i, lamps) = (i as usize, self.all.list.len());
        if let Some(l) = self.all.list.get(i) {
            let a = lamp::aim(l, self.p, (u, v))?;
            let sun = matches!(l.shape, LightShape::Sun { .. });
            let (lamp, pdf) = (Some(i as u32), a.pdf * chance);
            return Some(LightSample { d: a.d, dist: a.dist, radiance: a.radiance, pdf, lamp, sun, guess: false });
        }
        let e = self.all.env.as_ref()?;
        let sky = |d: V3, radiance: V3, pdf: f32, guess: bool| LightSample { d, dist: f32::INFINITY, radiance, pdf, lamp: None, sun: false, guess };
        if i == lamps {
            let s = e.sample(u, v);
            return self.opening(s.d).is_none().then(|| sky(s.d, s.light, s.pdf * chance, e.is_near()));
        }
        let o = i - lamps - 1;
        let g = self.all.openings[o].sample(self.p, (u, v))?;
        let light = g.lum.map_or_else(|| e.glance(g.d), |lum| self.all.tint * lum);
        let own = o == 0 || self.opening(g.d).is_none_or(|(k, _)| k >= o);
        own.then(|| sky(g.d, light, g.pdf * chance, true))
    }

    /// The light that sample `s` stands for.
    #[inline(always)]
    pub fn exact(&self, s: &LightSample) -> V3 {
        match &self.all.env {
            Some(e) if s.guess => e.radiance(self.p, s.d),
            _ => s.radiance,
        }
    }

    /// The opening through which light from direction `d` comes in, and the
    /// density of looks through it that way. Where several overlap the first
    /// counts, so that every direction belongs to one way of sampling only.
    #[inline(always)]
    fn opening(&self, d: V3) -> Option<(usize, f32)> {
        self.all.openings.iter().enumerate().find_map(|(i, o)| Some((i, o.pdf(self.p, d)?)))
    }

    /// Density with which `sample` looks along `d` for light from outside.
    fn sky_pdf(&self, e: &EnvMap, d: V3) -> f32 {
        let wide = self.all.list.len() as u32;
        match self.opening(d) {
            Some((i, pdf)) => pdf * self.view.chance(wide + 1 + i as u32),
            None => match self.view.chance(wide) {
                chance if chance > 0.0 => chance * e.pdf(d),
                _ => 0.0,
            },
        }
    }

    /// Radiance and sampling density when a ray lands on light `i` after `t`.
    pub fn hit(&self, i: u32, d: V3, t: f32) -> (V3, f32) {
        let (light, pdf) = lamp::met(&self.all.list[i as usize], self.p, d, t);
        (light, pdf * self.view.chance(i))
    }

    /// Sky and sun seen along an unobstructed ray, as `(radiance, sampling
    /// density)` pairs, the sky in the detail that `width` radians show. Tiny
    /// weights keep them separate.
    pub fn escape(&self, d: V3, width: f32) -> [(V3, f32); 2] {
        let sky = self.all.env.as_ref().map_or((V3::ZERO, 0.0), |e| {
            let light = match &self.all.sky {
                Some((s, drift)) => s.radiance(d, width, *drift),
                None => e.radiance(self.p, d),
            };
            (light, self.sky_pdf(e, d))
        });
        let sun = self.all.sun.as_ref().map(|(i, _)| self.hit(*i, d, f32::INFINITY));
        [sky, sun.unwrap_or((V3::ZERO, 0.0))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, v3};

    /// `hit` and `escape` report the density with which `sample` has chosen.
    #[test]
    fn densities_are_consistent() {
        let shapes = [
            LightShape::Rect { c: v3(0.0, 100.0, 0.0), u: v3(30.0, 0.0, 0.0), v: v3(0.0, 0.0, 20.0) },
            LightShape::Disc { c: v3(20.0, 80.0, 0.0), n: -V3::Y, r: 25.0 },
            LightShape::Sphere { c: v3(-40.0, 60.0, 10.0), r: 9.0 },
        ];
        let list: Vec<Light> =
            shapes.into_iter().map(|shape| Light::new(shape, V3::splat(1000.0))).collect();
        let sky = Arc::new(EnvMap::paint(64, 32, |d| V3::splat(300.0 + 900.0 * d.y.max(0.0))));
        let l = Lights::new(&list, &Outside { env: Some(sky), sun: Some((v3(0.0, 0.6, 0.8), V3::splat(2000.0))), ..Outside::default() }, None);
        let mut r = Rng::new(1);
        let mut kinds = [0; 3];
        for n in [V3::ZERO, V3::Y] {
            let lit = l.at(v3(5.0, 0.0, -3.0), n);
            for _ in 0..2000 {
                let s = lit.sample(r.f(), (r.f(), r.f())).unwrap();
                assert!(s.pdf > 0.0 && (s.d.len() - 1.0).abs() < 1e-4);
                let near = |pdf: f32| (pdf / s.pdf - 1.0).abs() < 0.02;
                let [sky, sun] = lit.escape(s.d, 0.0);
                let (kind, ok) = if s.sun {
                    (0, near(sun.1))
                } else if s.dist.is_infinite() {
                    (1, near(sky.1) && (sky.0 - s.radiance).len() < 0.05 * sky.0.len())
                } else {
                    (2, (0..3).any(|i| near(lit.hit(i, s.d, s.dist).1)))
                };
                assert!(ok, "kind {kind}");
                kinds[kind] += 1;
            }
        }
        assert!(kinds.iter().all(|&k| k > 50), "{kinds:?}");
    }
}
