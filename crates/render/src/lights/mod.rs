//! Choosing where on which light to look, and how likely that choice was.

mod lamp;
mod luminous;
mod setting;
mod tree;

use crate::env::EnvMap;
use crate::matter::Goal;
use crate::openings::{Glimpse, Opening, Openings, Pane};
use crate::prepare::Outside;
use crate::sky::{Dome, SunDisc};
use crate::sunshine::Sunshine;
use em_base::{Fx8, Ix8, Mx8, V3x8, LANES, V3};
use em_scene::{Light, LightShape};
use lamp::Target;
use std::array::from_fn;
use std::f32::consts::PI;
use std::sync::Arc;
use tree::{Picked, Tree, View, Worth};

pub(crate) use lamp::beam;
pub use lamp::share_of;
pub use luminous::Luminous;
pub(crate) use tree::narrowness;
pub use tree::{Facing, Glow, Sees, BRANCHES};

pub struct Lights {
    /// The lights of the scene in their order there, then the sun.
    list: Vec<Light>,
    /// The same, ready to be aimed at.
    targets: Vec<Target>,
    /// Chooses from the list, then the wide sky, then `openings`, then what is
    /// `luminous`.
    tree: Tree,
    /// Chooses from the list only.
    lamps: Tree,
    env: Option<Arc<EnvMap>>,
    /// The sky in full detail, and how far the wind has carried its clouds.
    sky: Option<(Arc<Dome>, V3)>,
    /// Place of the sun in the list, and where it may shine.
    sun: Option<(u32, Option<Sunshine>)>,
    /// Share of the light of the wide sky that gets to the picture.
    sees: f32,
    /// Where most of the light from outside comes in.
    openings: Openings,
    /// What shines but is no lamp.
    luminous: Luminous,
    /// Colour of the light from outside, of luminance 1.
    tint: V3,
    /// Whether any light is sampled on a square rather than in polar
    /// coordinates on a disc or cone.
    square: bool,
}

/// Eight looks at lights, or at places that `Spots` takes for some.
#[derive(Clone, Copy)]
pub struct Looks {
    pub d: V3x8,
    /// Distance to the light; infinite for sun and sky.
    pub dist: Fx8,
    /// What it sends from there. Good enough to compare looks; `Lit::exact`
    /// has the last word.
    pub radiance: V3x8,
    /// Solid-angle density including the choice of light; zero where nothing
    /// shines this way. And what it would be for a matte surface.
    pub pdf: Fx8,
    pub matte: Fx8,
    /// Which ones of `Lights::list`; negative for everything else.
    pub lamp: Ix8,
    /// How likely nothing is in the way, as far as is known beforehand.
    pub likely: Fx8,
    /// Looks at the sun.
    pub sun: Mx8,
    guess: Mx8,
}

/// The lights as they shine on eight places.
#[derive(Copy, Clone)]
pub struct Lit<'a> {
    all: &'a Lights,
    p: V3x8,
    view: View<'a>,
}

impl Lights {
    /// `gaps` let light from outside into the scene; `sees` tells which share
    /// of the light of an environment is in sight apart from what comes
    /// through openings.
    pub fn new(
        lights: &[Light],
        luminous: Luminous,
        outside: &Outside,
        gaps: &[Pane],
        sunshine: Option<Sunshine>,
        sees: impl Fn(&EnvMap, &Openings) -> f32,
    ) -> Lights {
        let env = outside.env.clone();
        let mean = env.as_ref().map_or(V3::ZERO, |e| e.mean);
        // How bright it is behind an opening in the scene itself is not known.
        let mut openings: Vec<Opening> = gaps.iter().map(|g| Opening::new(*g, mean.luma())).collect();
        openings.extend(outside.scenery.iter().flat_map(|s| s.openings.iter().cloned()));
        let openings = Openings::new(openings);
        let sees = env.as_ref().map_or(0.0, |e| sees(e, &openings));
        let wide = mean.luma() * PI * sees;
        // Index positions of scene lights must stay put; extras go last.
        let mut list = lights.to_vec();
        let sun = outside.sunlight().map(|light| {
            list.push(light);
            (list.len() as u32 - 1, sunshine)
        });
        let tint = if mean.luma() > 0.0 { mean / mean.luma() } else { V3::ONE };
        let sky = Glow {
            c: V3::ZERO,
            r: f32::INFINITY,
            far: true,
            n: V3::ZERO,
            both: false,
            bent: 0.0,
            focus: 0.0,
            power: wide,
            near2: 1.0,
            tint,
        };
        let glows: Vec<Glow> =
            list.iter().map(lamp::glow).chain([sky]).chain(openings.list().iter().map(|o| o.glow(tint))).chain(luminous.glows()).collect();
        let sky = outside.sky.clone().map(|s| (s, outside.drift));
        let targets = list.iter().map(Target::new).collect();
        let square = env.is_some()
            || !luminous.is_empty()
            || list.iter().any(|l| matches!(l.shape, LightShape::Rect { .. }));
        Lights { lamps: Tree::new(&glows[..list.len()]), list, targets, tree: Tree::new(&glows), env, sky, sun, sees, openings, luminous, tint, square }
    }

    /// The lights of the scene in their order there, then the sun.
    pub fn list(&self) -> &[Light] {
        &self.list
    }

    /// Place of the sun in `list`.
    pub fn sun(&self) -> Option<u32> {
        self.sun.as_ref().map(|s| s.0)
    }

    /// Its direction and angular radius.
    pub fn sun_disc(&self) -> Option<(V3, f32)> {
        match self.list[self.sun()? as usize].shape {
            LightShape::Sun { dir, angle } => Some((dir, angle)),
            _ => None,
        }
    }

    /// Which places `p` it may reach, as far as that is known beforehand.
    pub fn sun_may_reach(&self, p: V3x8) -> Mx8 {
        self.sun.as_ref().map_or(Mx8::splat(false), |(_, s)| s.as_ref().map_or(Mx8::splat(true), |s| s.may_reach(p)))
    }

    /// What a line of sight to the light with number `i` heads for.
    pub fn goal(&self, i: u32) -> Goal {
        if self.sun() == Some(i) { Goal::Sun } else { Goal::Lamp(i) }
    }

    /// Where most of the light from outside comes in.
    pub fn openings(&self) -> &[Opening] {
        self.openings.list()
    }

    /// Is a triangle of an item asked for its light, from its front or `back`?
    pub fn asks_body(&self, (item, tri, back): (u32, u32, bool)) -> bool {
        self.luminous.aspect(item, tri, back, 1.0).is_some()
    }

    /// Place of the first luminous body in `tree`.
    fn first_body(&self) -> u32 {
        (self.list.len() + 1 + self.openings.list().len()) as u32
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty() && self.env.is_none() && self.luminous.is_empty()
    }

    /// How many branches the tree has that chooses among them.
    pub fn branches(&self) -> usize {
        self.tree.branches()
    }

    /// Does light come from outside, apart from the sun?
    pub fn is_open(&self) -> bool {
        self.env.is_some()
    }

    /// Are there lamps, apart from the sun?
    pub fn has_lamps(&self) -> bool {
        self.list.len() > self.sun.is_some() as usize
    }

    /// Is there a sun alongside other light sources, so that asking for it
    /// apart from them leaves the looks for the rest?
    pub fn splits_sun(&self) -> bool {
        self.sun.is_some() && (self.is_open() || self.has_lamps() || !self.luminous.is_empty())
    }

    /// Are there lights whose points are drawn on a square rather than in
    /// polar coordinates on a disc or cone?
    pub fn has_square_lights(&self) -> bool {
        self.square
    }

    /// Look at the lights from places `p`, for the sake of such surfaces.
    #[inline(always)]
    pub fn at(&self, p: V3x8, facing: &Facing) -> Lit<'_> {
        self.through(&self.tree, p, facing)
    }

    /// The same without the light from outside, except for the sun.
    pub fn lamps_at(&self, p: V3x8, facing: &Facing) -> Lit<'_> {
        self.through(&self.lamps, p, facing)
    }

    #[inline(always)]
    fn through<'a>(&'a self, tree: &'a Tree, p: V3x8, facing: &Facing) -> Lit<'a> {
        let view = tree.view(p, facing);
        let view = match &self.sun {
            Some((i, Some(_))) => view.without(*i, !self.sun_may_reach(p)),
            _ => view,
        };
        Lit { all: self, p, view }
    }

    /// Roughly how brightly `p` would be lit with nothing in the way, lux.
    pub fn level(&self, p: V3) -> f32 {
        self.at(V3x8::splat(p), &Facing::matte(V3x8::zero())).view.total().lane(0)
    }

    /// Looks at the points `at` of light `i`, as `Lit::sample` would have them if it
    /// were the only one.
    #[inline(always)]
    pub fn at_one(&self, i: u32, p: V3x8, at: (Fx8, Fx8)) -> Looks {
        Looks::at(lamp::aim_at_one(&self.targets[i as usize], p, at), Ix8::splat(i as i32))
    }

    /// The same at that point of it which is seen nearest to `d`, or rather in its middle if
    /// the `lobe` around `d` is a wide one.
    #[inline(always)]
    pub fn near(&self, i: u32, p: V3x8, d: V3x8, lobe: Fx8) -> Looks {
        Looks::at(lamp::aim_near(&self.targets[i as usize], p, d, lobe), Ix8::splat(i as i32))
    }

    /// Does a ray from `p` along `d` leave through an opening before it has come `far`?
    pub fn lead_out(&self, p: V3, d: V3, far: f32) -> bool {
        self.openings.lead(p, d, far)
    }

    /// The same at another light from each place.
    #[inline(always)]
    pub fn at_each(&self, i: &[u32; LANES], p: V3x8, at: (Fx8, Fx8)) -> Looks {
        Looks::at(lamp::aim(i.map(|i| &self.targets[i as usize]), p, at), Ix8::load(i))
    }

    /// Spectral radiance profile of the sky's sun or moon disc, if any.
    fn sun_profile(&self) -> Option<&SunDisc> {
        self.sky.as_ref().map(|(s, _)| s.sun_disc())
    }

    /// Radiance that light `i` sends along `d` to a place at distance `t`.
    pub fn radiance(&self, i: u32, p: V3, d: V3, t: f32) -> V3 {
        let disc = (self.sun() == Some(i)).then(|| self.sun_profile()).flatten();
        lamp::met(&self.list[i as usize], p, d, t, disc).0
    }

    /// Light from outside the scene, but for that of the sun, from the directions
    /// `d`: roughly, for those that only want to know how bright it is there.
    pub fn glance(&self, d: V3x8) -> V3x8 {
        self.env.as_ref().map_or(V3x8::zero(), |e| e.glance(d))
    }

    /// The same as it is seen from `p`, in the detail that `width` radians show if
    /// it is looked at `straight`. Lanes of no use had better repeat one that has some:
    /// clouds are painted wherever somebody looks.
    pub fn beyond(&self, p: V3x8, d: V3x8, width: f32, straight: bool) -> V3x8 {
        match (&self.sky, &self.env) {
            (Some((s, drift)), _) if straight => s.radiance(d, Fx8::splat(width), *drift),
            (_, Some(e)) => e.radiance(p, d),
            _ => V3x8::zero(),
        }
    }

    /// How far the air of the scene goes along a ray that leaves it: to the
    /// scenery around, where there is some.
    pub fn reach(&self, p: V3, d: V3) -> f32 {
        self.env.as_ref().map_or(f32::INFINITY, |e| e.distance(p, d))
    }
}

impl Looks {
    /// None at all.
    pub fn none() -> Looks {
        let (zero, no) = (Fx8::zero(), Mx8::splat(false));
        Looks { d: V3x8::zero(), dist: zero, radiance: V3x8::zero(), pdf: zero, matte: zero, lamp: Ix8::splat(-1), likely: Fx8::one(), sun: no, guess: no }
    }

    /// At points that are no lights but shine too, so that `light` arrives if
    /// nothing is in the way.
    pub fn at_places(d: V3x8, dist: Fx8, light: V3x8) -> Looks {
        let pdf = light.max_comp().gt(Fx8::zero()).select(Fx8::one(), Fx8::zero());
        Looks { d, dist, radiance: light, pdf, ..Looks::none() }
    }

    /// At these points of lamps of the list.
    #[inline(always)]
    fn at(a: lamp::Aims, lamp: Ix8) -> Looks {
        Looks { d: a.d, dist: a.dist, radiance: a.radiance, pdf: a.pdf, lamp, ..Looks::none() }
    }

    /// Those that go to one of `Lights::list`.
    pub fn at_lamp(&self) -> Mx8 {
        self.lamp.gt(Ix8::splat(-1))
    }

    /// Those at light from outside the scene, the sun among it.
    pub fn from_afar(&self) -> Mx8 {
        self.dist.eq(Fx8::splat(f32::INFINITY))
    }

    /// What the look in lane `l` heads for.
    pub fn goal(&self, l: usize) -> Goal {
        match u32::try_from(self.lamp.to_array()[l]) {
            _ if self.sun.has(l) => Goal::Sun,
            Ok(lamp) => Goal::Lamp(lamp),
            Err(_) if !self.from_afar().has(l) => Goal::Place,
            Err(_) => Goal::Sky,
        }
    }

    /// At light from outside the scene, which comes along `d`.
    fn afar(d: V3x8, radiance: V3x8) -> Looks {
        Looks { d, dist: Fx8::splat(f32::INFINITY), radiance, ..Looks::none() }
    }

    #[inline(always)]
    pub fn select(m: Mx8, a: &Looks, b: &Looks) -> Looks {
        let either = |a: Mx8, b: Mx8| (m & a) | (!m & b);
        Looks {
            d: V3x8::select(m, a.d, b.d),
            dist: m.select(a.dist, b.dist),
            radiance: V3x8::select(m, a.radiance, b.radiance),
            pdf: m.select(a.pdf, b.pdf),
            matte: m.select(a.matte, b.matte),
            lamp: m.select_int(a.lamp, b.lamp),
            likely: m.select(a.likely, b.likely),
            sun: either(a.sun, b.sun),
            guess: either(a.guess, b.guess),
        }
    }
}

impl<'a> Lit<'a> {
    /// The same but for the sun, in some lanes.
    pub fn sunless(self, lanes: Mx8) -> Self {
        match self.all.sun() {
            Some(i) if lanes.any() => Lit { view: self.view.without(i, lanes), ..self },
            _ => self,
        }
    }

    /// The same without asking for the sun in `lanes`, while keeping matte
    /// shares unchanged; also returns the remaining lights' share of the full tree.
    #[inline(always)]
    pub fn without_sun(&self, lanes: Mx8) -> (Lit<'a>, Fx8) {
        match self.all.sun() {
            Some(i) if lanes.any() => {
                let full = self.view.own_sum().max(Fx8::splat(1e-30));
                let view = self.view.skip_far(i, lanes);
                let share = view.own_sum() / full;
                (Lit { all: self.all, p: self.p, view }, share)
            }
            _ => (Lit { all: self.all, p: self.p, view: self.view }, Fx8::one()),
        }
    }

    /// Look at the sun alone where it may shine here, with its visibility share
    /// and full matte density, plus its share of the full tree.
    #[inline(always)]
    pub fn sun_look(&self, at: (Fx8, Fx8)) -> (Looks, Fx8) {
        let Some(i) = self.all.sun() else { return (Looks::none(), Fx8::zero()) };
        let (shines, sees) = self.view.sees_far(i);
        if !shines.any() {
            return (Looks::none(), Fx8::zero());
        }
        let mut out = self.at_lamps(&[i; LANES], at);
        let Worth { own, matte } = self.view.chance_of_far(i);
        out.sun = shines;
        out.pdf = shines.select(out.pdf, Fx8::zero());
        out.matte = out.pdf * matte;
        out.likely = sees;
        (out, own)
    }

    /// Colour of all light together, of luminance 1.
    pub fn tint(&self) -> V3x8 {
        self.view.tint()
    }

    /// Only the lights of branch `k`.
    pub fn only(self, k: usize) -> Self {
        Lit { view: self.view.only(k), ..self }
    }

    /// Pick lights by `pick`, a point on each by `at`.
    #[inline(always)]
    pub fn sample(&self, pick: Fx8, at: (Fx8, Fx8)) -> Looks {
        let Picked { light: found, chance, sees } = self.view.pick(pick);
        let lamps = self.all.list.len() as u32;
        let bodies = self.all.first_body();
        let lit = chance.own.gt(Fx8::zero());
        let which = |f: &dyn Fn(u32) -> bool| Mx8::from_bits((0..LANES).fold(0, |m, l| m | (f(found[l]) as u32) << l)) & lit;
        let mut out = Looks::none();
        let mut add = |lanes: Mx8, looks: &dyn Fn() -> Looks| {
            if lanes.any() {
                out = Looks::select(lanes, &looks(), &out);
            }
        };
        add(which(&|i| i < lamps), &|| Looks { sun: which(&|i| Some(i) == self.all.sun()), ..self.at_lamps(&found, at) });
        if let Some(e) = &self.all.env {
            add(which(&|i| i == lamps), &|| self.at_sky(e, at));
            add(which(&|i| i > lamps && i < bodies), &|| self.at_openings(e, &found.map(|i| i.wrapping_sub(lamps + 1)), at));
        }
        add(which(&|i| i >= bodies), &|| self.at_bodies(&found.map(|i| i.wrapping_sub(bodies)), at));
        Looks { pdf: out.pdf * chance.own, matte: out.pdf * chance.matte, likely: out.likely * sees, ..out }
    }

    /// Looks at lights of the list.
    #[inline(always)]
    fn at_lamps(&self, found: &[u32; LANES], at: (Fx8, Fx8)) -> Looks {
        let targets = found.map(|i| self.all.targets.get(i as usize).unwrap_or(&self.all.targets[0]));
        Looks::at(lamp::aim(targets, self.p, at), Ix8::from_array(found.map(|i| i as i32)))
    }

    /// Looks at the sun, if there is one.
    pub fn at_sun(&self, at: (Fx8, Fx8)) -> Looks {
        self.all.sun().map_or(Looks::none(), |i| Looks { sun: Mx8::splat(true), ..self.at_lamps(&[i; LANES], at) })
    }

    /// Looks at the wide sky, or at what surrounds the scene. What comes in
    /// through an opening is looked for there.
    #[inline(always)]
    fn at_sky(&self, e: &EnvMap, at: (Fx8, Fx8)) -> Looks {
        let s = e.sample(at.0, at.1);
        let mut pdf = s.pdf;
        if !self.all.openings.is_empty() {
            let (p, d) = (self.p.to_lanes(), s.d.to_lanes());
            pdf *= Fx8::from_array(from_fn(|l| self.all.openings.first(p[l], d[l]).is_none() as u32 as f32));
        }
        Looks { pdf, likely: Fx8::splat(self.all.sees), guess: Mx8::splat(e.is_near()), ..Looks::afar(s.d, s.light) }
    }

    /// Looks through openings, by their place in the list of them.
    fn at_openings(&self, e: &EnvMap, which: &[u32; LANES], (u, v): (Fx8, Fx8)) -> Looks {
        let (p, u, v) = (self.p.to_lanes(), u.to_array(), v.to_array());
        let seen: [Option<Glimpse>; LANES] = from_fn(|l| {
            let o = which[l] as usize;
            let g = self.all.openings.list().get(o)?.sample(p[l], (u[l], v[l]))?;
            // Where several overlap the first counts, so that every direction
            // belongs to one way of sampling only.
            (o == 0 || self.all.openings.first(p[l], g.d).is_none_or(|at| at.which >= o)).then_some(g)
        });
        let d = V3x8::from_lanes(|l| seen[l].as_ref().map_or(V3::Y, |g| g.d));
        let lum = Fx8::from_array(from_fn(|l| seen[l].as_ref().and_then(|g| g.lum).unwrap_or(-1.0)));
        let known = lum.ge(Fx8::zero());
        let mut light = V3x8::splat(self.all.tint) * lum;
        if !known.all() {
            light = V3x8::select(known, light, e.glance(d));
        }
        let pdf = Fx8::from_array(from_fn(|l| seen[l].as_ref().map_or(0.0, |g| g.pdf)));
        Looks { pdf, guess: Mx8::splat(true), ..Looks::afar(d, light) }
    }

    /// Looks at luminous bodies, by their place in the list of them.
    fn at_bodies(&self, which: &[u32; LANES], (u, v): (Fx8, Fx8)) -> Looks {
        let (p, u, v) = (self.p.to_lanes(), u.to_array(), v.to_array());
        let seen: [Option<luminous::Look>; LANES] = from_fn(|l| self.all.luminous.sample(which[l] as usize, p[l], (u[l], v[l])));
        let of = |f: &dyn Fn(&luminous::Look) -> f32| Fx8::from_array(from_fn(|l| seen[l].as_ref().map_or(0.0, f)));
        Looks {
            d: V3x8::from_lanes(|l| seen[l].as_ref().map_or(V3::Y, |s| s.d)),
            dist: of(&|s| s.dist),
            radiance: V3x8::from_lanes(|l| seen[l].as_ref().map_or(V3::ZERO, |s| s.light)),
            pdf: of(&|s| s.pdf),
            likely: of(&|s| s.clears),
            ..Looks::none()
        }
    }

    /// Density per area with which `sample` looks from place `l` at a triangle
    /// of an item, from its front or `back`, where its luminance is `lum`.
    pub fn on_body(&self, l: usize, (item, tri, back): (u32, u32, bool), lum: f32) -> f32 {
        let aspect = self.all.luminous.aspect(item, tri, back, lum);
        aspect.map_or(0.0, |(k, density)| self.view.chance(l, self.all.first_body() + k).own * density)
    }

    /// The light that looks `s` stand for.
    #[inline(always)]
    pub fn exact(&self, s: &Looks) -> V3x8 {
        let mut light = match &self.all.env {
            Some(e) if s.guess.any() => V3x8::select(s.guess, e.radiance(self.p, s.d), s.radiance),
            _ => s.radiance,
        };
        if s.sun.any() {
            if let (Some(i), Some(disc)) = (self.all.sun(), self.all.sun_profile()) {
                let exact = lamp::sunny(&self.all.list[i as usize], s.d, Some(disc)).0;
                light = V3x8::select(s.sun, exact, light);
            }
        }
        light
    }

    /// Density with which `sample` looks along `d` for light from outside.
    fn sky_pdf(&self, e: &EnvMap, d: V3x8) -> Fx8 {
        let wide = self.all.list.len() as u32;
        let mut pdf = e.pdf(d) * self.view.chance_of_far(wide).own;
        if !self.all.openings.is_empty() {
            let (p, d, mut each) = (self.p.to_lanes(), d.to_lanes(), pdf.to_array());
            for (l, pdf) in each.iter_mut().enumerate() {
                if let Some(at) = self.all.openings.first(p[l], d[l]) {
                    *pdf = self.all.openings.list()[at.which].density(d[l], at) * self.view.chance(l, wide + 1 + at.which as u32).own;
                }
            }
            pdf = Fx8::from_array(each);
        }
        pdf
    }

    /// Radiance when a ray from place `l` lands on light `i` after `t`, and the
    /// density with which `sample` looks there, for the surface and for a matte
    /// one.
    pub fn hit(&self, l: usize, i: u32, d: V3, t: f32) -> (V3, [f32; 2]) {
        let disc = (self.all.sun() == Some(i)).then(|| self.all.sun_profile()).flatten();
        let (light, pdf) = lamp::met(&self.all.list[i as usize], self.p.lane(l), d, t, disc);
        let Worth { own, matte } = self.view.chance(l, i);
        (light, [pdf * own, pdf * matte])
    }

    /// The sky seen along unobstructed rays, in the detail that `width` radians
    /// show, and the density with which `sample` looks there. Only the first
    /// `n` lanes matter.
    pub fn sky(&self, d: V3x8, width: Fx8, n: usize) -> (V3x8, Fx8) {
        self.all.env.as_ref().map_or((V3x8::zero(), Fx8::zero()), |e| {
            let light = match &self.all.sky {
                Some((s, drift)) => {
                    // The others look where the first does, so that nothing is painted
                    // for them.
                    let some = Mx8::first(n);
                    s.radiance(V3x8::select(some, d, V3x8::splat(d.lane(0))), some.select(width, Fx8::splat(width.lane(0))), *drift)
                }
                None => e.radiance(self.p, d),
            };
            (light, self.sky_pdf(e, d))
        })
    }

    /// The sun `i` seen that way, with densities as for `hit`. In `direct` lanes
    /// the sun was asked for on its own, so its density carries no tree share.
    pub fn sun(&self, i: u32, d: V3x8, direct: Mx8) -> (V3x8, [Fx8; 2]) {
        let disc = (self.all.sun() == Some(i)).then(|| self.all.sun_profile()).flatten();
        let (light, pdf) = lamp::sunny(&self.all.list[i as usize], d, disc);
        let (shines, _) = self.view.sees_far(i);
        let Worth { own, matte } = self.view.chance_of_far(i);
        let asked = direct.select(shines.select(Fx8::one(), Fx8::zero()), own);
        (light, [pdf * asked, pdf * matte])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_scene::LightShape;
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
        let sky = Arc::new(EnvMap::paint(64, 32, |d| V3x8::gray(d.y.max(Fx8::zero()) * 900.0 + 300.0)));
        let l = Lights::new(&list, Luminous::default(), &Outside { env: Some(sky), sun: Some((v3(0.0, 0.6, 0.8), V3::splat(2000.0))), ..Outside::default() }, &[], None, |_, _| 1.0);
        let mut r = Rng::new(1);
        let mut kinds = [0; 3];
        let shiny = Facing { body: Fx8::splat(0.2), gloss: Fx8::splat(0.6), mirrors: V3x8::splat(v3(0.6, 0.8, 0.0)), width2: Fx8::splat(0.01), ..Facing::matte(V3x8::splat(V3::Y)) };
        for facing in [Facing::matte(V3x8::zero()), Facing::matte(V3x8::splat(V3::Y)), shiny] {
            let lit = l.at(V3x8::splat(v3(5.0, 0.0, -3.0)), &facing);
            for _ in 0..200 {
                let mut any = || Fx8::from_array(from_fn(|_| r.f()));
                let s = lit.sample(any(), (any(), any()));
                let (sky, (_, [sun, _])) = (lit.sky(s.d, Fx8::zero(), LANES), lit.sun(l.sun().unwrap(), s.d, Mx8::splat(false)));
                for k in 0..LANES {
                    let (d, pdf, dist) = (s.d.lane(k), s.pdf.lane(k), s.dist.lane(k));
                    assert!(pdf > 0.0 && (d.len() - 1.0).abs() < 1e-4);
                    let near = |x: f32| (x / pdf - 1.0).abs() < 0.02;
                    let is = |m: Mx8| m.bits() >> k & 1 == 1;
                    let (kind, ok) = if is(s.sun) {
                        (0, near(sun.lane(k)))
                    } else if !is(s.at_lamp()) {
                        (1, near(sky.1.lane(k)) && (sky.0 - s.radiance).lane(k).len() < 0.05 * sky.0.lane(k).len())
                    } else {
                        (2, (0..3).any(|i| near(lit.hit(k, i, d, dist).1[0])))
                    };
                    assert!(ok, "kind {kind}");
                    kinds[kind] += 1;
                }
            }
        }
        assert!(kinds.iter().all(|&k| k > 50), "{kinds:?}");
    }

    /// Splitting the sun out keeps non-sun densities consistent with `without_sun`
    /// and preserves matte shares for `Spots`.
    #[test]
    fn sun_split_densities_match() {
        let lamps = [Light::new(LightShape::Disc { c: v3(20.0, 80.0, 0.0), n: -V3::Y, r: 25.0 }, V3::splat(500.0))];
        let sky = Arc::new(EnvMap::paint(64, 32, |d| V3x8::gray(d.y.max(Fx8::zero()) * 200.0 + 50.0)));
        let outside = Outside { env: Some(sky), sun: Some((v3(0.0, 0.6, 0.8), V3::splat(50_000.0))), ..Outside::default() };
        let l = Lights::new(&lamps, Luminous::default(), &outside, &[], None, |_, _| 1.0);
        let facing = Facing::matte(V3x8::splat(V3::Y));
        let lit = l.at(V3x8::splat(v3(0.0, 0.0, 0.0)), &facing);
        let all = Mx8::splat(true);
        let (rest, rest_share) = lit.without_sun(all);
        let (sun, sun_share) = lit.sun_look((Fx8::splat(0.5), Fx8::splat(0.5)));
        assert!((rest_share.lane(0) + sun_share.lane(0) - 1.0).abs() < 1e-4);
        assert!(sun_share.lane(0) > 0.8 && rest_share.lane(0) < 0.2);
        let (_, [direct_pdf, direct_matte]) = lit.sun(l.sun().unwrap(), sun.d, all);
        assert!((direct_pdf.lane(0) / sun.pdf.lane(0) - 1.0).abs() < 1e-4);
        assert!((direct_matte.lane(0) / sun.matte.lane(0) - 1.0).abs() < 1e-4);
        let mut r = Rng::new(9);
        for _ in 0..100 {
            let mut any = || Fx8::from_array(from_fn(|_| r.f()));
            let s = rest.sample(any(), (any(), any()));
            assert!(!s.sun.any(), "sun must not appear in sunless draws");
            let (_, sky_pdf) = rest.sky(s.d, Fx8::zero(), LANES);
            for k in 0..LANES {
                if s.at_lamp().has(k) {
                    let (_, [own, matte]) = rest.hit(k, 0, s.d.lane(k), s.dist.lane(k));
                    let (_, [_, full_matte]) = lit.hit(k, 0, s.d.lane(k), s.dist.lane(k));
                    assert!((own / s.pdf.lane(k) - 1.0).abs() < 0.02);
                    assert!((matte / full_matte - 1.0).abs() < 1e-4);
                } else {
                    assert!((sky_pdf.lane(k) / s.pdf.lane(k) - 1.0).abs() < 0.02);
                }
            }
        }
        assert!(l.has_square_lights());
        let round = Lights::new(
            &[Light::new(LightShape::Sphere { c: v3(0.0, 10.0, 0.0), r: 1.0 }, V3::ONE)],
            Luminous::default(),
            &Outside::default(),
            &[],
            None,
            |_, _| 0.0,
        );
        assert!(!round.has_square_lights());
    }
}
