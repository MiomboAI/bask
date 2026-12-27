//! Per-frame set-up: resolves a `Scene` into the tables the integrator reads.

use crate::airlight::Airlight;
use crate::blurred::Blurred;
use crate::bokeh::Bokeh;
use crate::bounced::Bounced;
use crate::caustics::Caustics;
use crate::clouds::Clouds;
use crate::env::{EnvMap, SUN_ANGLE};
use crate::frame::{Frame, Settings};
use crate::gaps::gaps;
use crate::glow::Glow;
use crate::lights::{Lights, Luminous};
use crate::matter::{Goal, Matter, Sight};
use crate::media;
use crate::openings::Pane;
use crate::openness::openness;
use crate::outlook::Outlook;
use crate::rush::Rush;
use crate::scenery::{self, Scenery};
use crate::shafts::Shafts;
use crate::sky::Dome;
use crate::spots::Spots;
use crate::sunshine::Sunshine;
use crate::view::View;
use em_base::{Aabb, V3};
use em_field::Machine;
use em_scene::{Backdrop, Env, Haze, Light, LightShape, Scene, Sky};
use std::f32::consts::PI;
use std::sync::Arc;

/// Turns a noisy frame into clean radiance.
pub type Filter = fn(&Frame) -> Vec<V3>;

/// Work that survives from frame to frame of a shot.
#[derive(Default)]
pub struct ShotCache {
    /// Applied to the pictures the renderer takes for its own use.
    pub filter: Option<Filter>,
    /// Whether these pictures have to be exact, like a reference.
    exact: bool,
    /// How many paths the whole shot takes, and so how much care the work
    /// done once for all of it deserves.
    pub paths: u64,
    sky: Option<(Sky, Arc<EnvMap>, Arc<Dome>)>,
    map: Option<(usize, Arc<EnvMap>)>,
    backdrop: Option<(Arc<Backdrop>, Outside)>,
}

/// Everything that lights a scene from outside.
#[derive(Clone, Default)]
pub struct Outside {
    pub env: Option<Arc<EnvMap>>,
    /// Direction to the sun and its illuminance.
    pub sun: Option<(V3, V3)>,
    /// The solved sky that `env` is a coarse picture of.
    pub sky: Option<Arc<Dome>>,
    /// How far the wind has carried the clouds, km.
    pub drift: V3,
    /// Present when `env` is a picture of scenery.
    pub scenery: Option<Arc<Scenery>>,
}

impl Outside {
    /// The sun as a lamp.
    pub fn sunlight(&self) -> Option<Light> {
        let light = |(dir, lux): (V3, V3)| Light::new(LightShape::Sun { dir, angle: SUN_ANGLE }, lux / (PI * SUN_ANGLE.sin().powi(2)));
        self.sun.map(light)
    }
}

/// Points in the picture that tell where most of it lies.
const SEEN: usize = 256;

pub struct Prepared<'a> {
    pub scene: &'a Scene,
    pub view: View<'a>,
    pub matter: Matter,
    /// Openings of the scene itself.
    pub gaps: Vec<Pane>,
    pub lights: Lights,
    /// Which of them can be seen from where.
    pub outlook: Outlook,
    /// The sky, when the scene stands under one, and how far the wind has
    /// carried its clouds, km.
    pub sky: Option<Arc<Dome>>,
    drift: V3,
    /// All that is built, scenery too, where light comes in from outside.
    room: Option<Aabb>,
    pub bokeh: Bokeh,
    pub rush: Rush,
    scenery: Option<Arc<Scenery>>,
    pub clouds: Clouds,
    pub caustics: Caustics,
    pub glow: Glow,
    pub spots: Spots,
    pub bounced: Bounced,
    pub blurred: Blurred,
    /// Where the sun shines in the haze, and how much of the light from sky
    /// and windows there is.
    pub shafts: Option<Shafts>,
    pub airlight: Airlight,
}

impl<'a> Prepared<'a> {
    pub fn new(scene: &'a Scene, cache: &mut ShotCache, set: &Settings) -> Prepared<'a> {
        let outside = cache.environment(&scene.env);
        let bokeh = Bokeh::new(scene, outside.sunlight(), set.w);
        let rush = Rush::new(scene, &bokeh, set);
        let matter = Matter::new(scene.items.iter(), scene.time, |i| bokeh.has_speck(i));
        let around = outside.scenery.as_ref().map_or(vec![], |s| s.worlds());
        let open = outside.sky.is_some() || outside.scenery.is_some();
        let room = open.then(|| around.iter().fold(matter.world.bounds(), |b, w| b.union(&w.bounds())));
        let view = View::new(scene, &bokeh, &rush, set);
        let lot = if set.exact { set.seed } else { 0 };
        let shafts = outside.sun.filter(|_| scene.haze.is_some()).map(|sun| Shafts::new(sun, &scene.camera, &matter.world, lot));
        let clouds = Clouds::new(&scene.volumes, scene.lights.len(), scene.time, &view, set);
        let gaps = if outside.env.is_some() { gaps(&matter, &view) } else { vec![] };
        // In the open it can reach nearly everything.
        let between_walls = !gaps.is_empty() || outside.scenery.as_ref().is_some_and(|s| !s.openings.is_empty());
        let sunshine = outside.sun.filter(|_| between_walls).map(|(dir, _)| {
            let seen: Vec<V3> = view.surfaces(&matter, SEEN).iter().map(|s| s.0).collect();
            Sunshine::new(dir, &seen, &matter.world, &around)
        });
        let lamps = [&scene.lights[..], &clouds.lamps].concat();
        let luminous = Luminous::new(&scene.items, &matter, |i| bokeh.has_speck(i), lot);
        let lights = Lights::new(&lamps, luminous, &outside, &gaps, sunshine, |env, openings| openness(&matter, env, openings, &view));
        let Outside { sky, scenery, drift, .. } = outside;
        let (caustics, glow, spots) = (Caustics::default(), Glow::default(), Spots::default());
        let (outlook, bounced, blurred, airlight) = (Outlook::default(), Bounced::default(), Blurred::default(), Airlight::default());
        let mut r = Prepared { scene, view, matter, gaps, lights, outlook, sky, drift, room, bokeh, rush, scenery, clouds, caustics, glow, spots, bounced, blurred, shafts, airlight };
        r.outlook = Outlook::new(&r, set);
        r.caustics = Caustics::new(&r, set);
        r.glow = Glow::new(&r, set);
        r.spots = Spots::new(&r, set);
        r.bounced = Bounced::new(&r, set);
        r.airlight = Airlight::new(&r, set);
        r.blurred = Blurred::new(&r, set);
        r
    }

    /// How far haze goes on along a ray that leaves the scene. Haze that is
    /// the same at every height fills a room and ends with it.
    pub fn haze_ahead(&self, h: &Haze, o: V3, d: V3) -> f32 {
        let room = if h.half_height.is_finite() { None } else { self.room };
        room.map_or(f32::INFINITY, |r| r.span(o, d).1.max(0.0)).min(self.lights.reach(o, d))
    }

    /// Dim lines of sight to the sun by clouds, and by scenery that is only a
    /// picture.
    pub fn dim_sun(&self, machine: &mut Machine, sights: &mut [&mut Sight]) {
        if let Some(sky) = &self.sky {
            for s in sights.iter_mut() {
                s.left = s.left * sky.unclouded(s.ray.d, self.drift);
            }
        }
        if let Some(s) = &self.scenery {
            s.dim(machine, sights);
        }
    }

    /// Dim lines of sight by all there is on the way: things, scenery, haze
    /// and smoke.
    pub fn dim(&self, machine: &mut Machine, sights: &mut [&mut Sight]) {
        self.matter.dim(machine, sights);
        self.dim_sun(machine, &mut sights.iter_mut().filter(|s| s.goal == Goal::Sun).map(|s| &mut **s).collect::<Vec<_>>());
        for s in sights.iter_mut().filter(|s| !s.is_dark()) {
            if let Some(h) = &self.scene.haze {
                let len = if s.ray.tmax.is_finite() { s.ray.tmax } else { self.haze_ahead(h, s.ray.o, s.ray.d) };
                s.left = s.left * media::through_haze(h, s.ray.o, s.ray.d, len);
            }
            self.clouds.dim(s);
        }
    }
}

impl ShotCache {
    pub fn new(filter: Option<Filter>, paths: u64) -> ShotCache {
        ShotCache { filter, paths, ..ShotCache::default() }
    }

    /// For references: spares no effort.
    pub fn exact(filter: Option<Filter>) -> ShotCache {
        ShotCache { exact: true, ..ShotCache::new(filter, u64::MAX) }
    }

    /// For a picture within a picture, and how to take it.
    pub(crate) fn inner(&self, set: Settings) -> (ShotCache, Settings) {
        let ShotCache { filter, exact, paths, .. } = *self;
        (ShotCache { filter, exact, paths, ..ShotCache::default() }, Settings { exact, ..set })
    }

    pub(crate) fn environment(&mut self, env: &Env) -> Outside {
        match env {
            Env::Uniform(c) if c.max_comp() <= 0.0 => Outside::default(),
            Env::Uniform(c) => Outside { env: Some(Arc::new(EnvMap::paint(4, 2, |_| *c))), ..Outside::default() },
            Env::Sky(s) => {
                // The wind only shifts what has been painted already.
                let still = Sky { drift: V3::ZERO, ..s.clone() };
                if self.sky.as_ref().is_none_or(|(k, ..)| *k != still) {
                    let dome = Dome::new(&still);
                    let map = EnvMap::paint(512, 256, |d| dome.radiance(d, 0.012, V3::ZERO));
                    self.sky = Some((still, Arc::new(map), Arc::new(dome)));
                }
                let (_, map, dome) = self.sky.as_ref().unwrap();
                let direct = dome.direct();
                let sun = (direct.luma() > 0.0).then_some((s.sun, direct));
                Outside { env: Some(map.clone()), sun, sky: Some(dome.clone()), drift: s.drift, scenery: None }
            }
            Env::Map(m) => {
                let key = Arc::as_ptr(m) as usize;
                if self.map.as_ref().is_none_or(|(k, _)| *k != key) {
                    self.map = Some((key, Arc::new(EnvMap::new((**m).clone()))));
                }
                Outside { env: self.map.as_ref().map(|(_, e)| e.clone()), ..Outside::default() }
            }
            Env::Backdrop(b) => {
                if self.backdrop.as_ref().is_none_or(|(k, _)| !Arc::ptr_eq(k, b)) {
                    self.backdrop = Some((b.clone(), scenery::bake(b, self)));
                }
                self.backdrop.as_ref().unwrap().1.clone()
            }
        }
    }
}
