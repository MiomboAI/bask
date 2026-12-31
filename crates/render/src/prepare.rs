//! Per-frame set-up: resolves a `Scene` into the tables the integrator reads.

use crate::airlight::Airlight;
use crate::blurred::Blurred;
use crate::bokeh::Bokeh;
use crate::bounced::Bounced;
use crate::caustics::Caustics;
use crate::clouds::Clouds;
use crate::env::{EnvMap, SUN_ANGLE};
use crate::frame::{Frame, Settings};
use crate::gaps::{gaps, is_open};
use crate::glow::Glow;
use crate::lights::{Lights, Luminous};
use crate::matter::{Goal, Matter, Sight};
use crate::media::{Medium, Phase, Way};
use crate::openings::Pane;
use crate::openness::openness;
use crate::outlook::Outlook;
use crate::rush::Rush;
use crate::scenery::{self, Scenery};
use crate::shafts::{side_for, Shafts, WorldKey};
use crate::sky::{DiscPass, Dome};
use crate::spots::Spots;
use crate::sunshine::Sunshine;
use crate::view::View;
use em_base::{Aabb, V3x8, V3};
use em_field::Machine;
use em_scene::{Backdrop, Env, Haze, Light, LightShape, Scene, Sky};
use std::f32::consts::PI;
use std::sync::Arc;

/// Windows that a sketch looks through one by one.
const WINDOWS: usize = 12;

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
    sky: Option<Solved>,
    shafts: [Option<(WorldKey, Arc<Shafts>)>; 2],
    map: Option<(usize, Arc<EnvMap>)>,
    backdrop: Option<(Arc<Backdrop>, Outside)>,
}

/// A sky, and the maps that have been made of it: a full one and a rough one.
struct Solved {
    of: Sky,
    rough: bool,
    dome: Arc<Dome>,
    maps: [Option<Arc<EnvMap>>; 2],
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
/// Height of haze that has no end, in cm.
const ENDLESS: f32 = 1e9;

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
    /// Cached transmittance of clouds across the sun or moon disc for this frame.
    sun_pass: Option<Arc<DiscPass>>,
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
    pub shafts: Option<Arc<Shafts>>,
    pub airlight: Airlight,
    /// `Haze::blunt`.
    blunt: Option<Haze>,
}

impl<'a> Prepared<'a> {
    pub fn new(scene: &'a Scene, cache: &mut ShotCache, set: &Settings) -> Prepared<'a> {
        let outside = cache.environment(&scene.env);
        let bokeh = Bokeh::new(scene, outside.sunlight(), set.w);
        let bokeh = if set.aged { bokeh.without_specks() } else { bokeh };
        let rush = Rush::new(scene, &bokeh, set);
        let matter = Matter::new(scene.items.iter(), scene.time, scene.exposure, &scene.waters, |i| bokeh.has_speck(i));
        let around = outside.scenery.as_ref().map_or(vec![], |s| s.worlds());
        let open = outside.sky.is_some() || outside.scenery.is_some();
        let room = open.then(|| around.iter().fold(matter.world.bounds(), |b, w| b.union(&w.bounds())));
        let view = View::new(scene, &bokeh, &rush, set);
        let lot = if set.exact { set.seed } else { 0 };
        let shafts = outside.sun.filter(|_| scene.haze.is_some()).map(|sun| {
            let side = side_for(set.w, set.exact);
            let slot = usize::from(side > 128);
            let prev = cache.shafts[slot].as_ref().map(|(k, s)| (k, s));
            let built = Shafts::from_previous(sun, &scene.camera, &matter.world, lot, side, prev);
            cache.shafts[slot] = Some((WorldKey::of(&matter.world), built.clone()));
            built
        });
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
        let sun_pass = sky.as_ref().and_then(|s| s.sun_pass(drift));
        let (caustics, glow, spots) = (Caustics::default(), Glow::default(), Spots::default());
        let (outlook, bounced, blurred, airlight) = (Outlook::default(), Bounced::default(), Blurred::default(), Airlight::default());
        let mut r = Prepared { scene, view, matter, gaps, lights, outlook, sky, sun_pass, drift, room, bokeh, rush, scenery, clouds, caustics, glow, spots, bounced, blurred, shafts, airlight, blunt: scene.haze.map(|h| h.blunt()) };
        r.outlook = Outlook::new(&r, set);
        r.caustics = Caustics::new(&r, set);
        r.glow = Glow::new(&r, set);
        r.spots = Spots::new(&r, set);
        r.bounced = Bounced::new(&r, set);
        r.airlight = Airlight::new(&r, set);
        r.blurred = Blurred::new(&r, set);
        r
    }

    /// The same for a sketch: what guides the search for light and what is worked
    /// out beforehand for the sake of many paths is left out.
    pub fn for_sketch(scene: &'a Scene, cache: &mut ShotCache, set: &Settings) -> Prepared<'a> {
        let outside = cache.surroundings(&scene.env, true);
        let bokeh = Bokeh::lamps(scene, outside.sunlight(), set.w);
        let rush = Rush::default();
        let matter = Matter::plain(scene.items.iter(), scene.time, scene.exposure, &scene.waters);
        let view = View::new(scene, &bokeh, &rush, set);
        let clouds = Clouds::new(&scene.volumes, scene.lights.len(), scene.time, &view, set);
        let lamps = [&scene.lights[..], &clouds.lamps].concat();
        let mut gaps = if outside.env.is_some() && !is_open(&matter, view.eye()) { gaps(&matter, &view) } else { vec![] };
        gaps.truncate(WINDOWS);
        for g in &mut gaps {
            // Outwards.
            if g.normal().dot(g.c - view.eye()) < 0.0 {
                std::mem::swap(&mut g.u, &mut g.v);
            }
        }
        let lights = Lights::new(&lamps, Luminous::default(), &outside, &gaps, None, |_, _| 1.0);
        let Outside { sky, scenery, drift, .. } = outside;
        let sun_pass = sky.as_ref().and_then(|s| s.sun_pass(drift));
        let (caustics, glow, spots) = (Caustics::default(), Glow::default(), Spots::default());
        let (outlook, bounced, blurred, airlight) = (Outlook::default(), Bounced::default(), Blurred::default(), Airlight::default());
        Prepared { scene, view, matter, gaps, lights, outlook, sky, sun_pass, drift, room: None, bokeh, rush, scenery, clouds, caustics, glow, spots, bounced, blurred, shafts: None, airlight, blunt: scene.haze.map(|h| h.blunt()) }
    }

    /// The haze as the lens sees it, or as something does that is lit by it.
    pub fn haze(&self, sharp: bool) -> Option<&Haze> {
        if sharp { self.scene.haze.as_ref() } else { self.blunt.as_ref() }
    }

    /// How far haze goes on along a ray that leaves the scene. Haze that is
    /// the same at every height fills a room and ends with it.
    pub fn haze_ahead(&self, h: &Haze, o: V3, d: V3) -> f32 {
        let room = if h.half_height.is_finite() { None } else { self.room };
        room.map_or(f32::INFINITY, |r| r.span(o, d).1.max(0.0)).min(self.lights.reach(o, d))
    }

    /// How deep the haze would be, from top to bottom, if it were as dense
    /// everywhere as at the bottom, or `ENDLESS`. A room lets go of light at all
    /// sides, where open land goes on, so it holds as little as a layer of a ninth
    /// of the way across it.
    pub fn haze_high(&self) -> f32 {
        let half = self.scene.haze.map_or(0.0, |h| h.half_height);
        if half.is_finite() {
            return half / std::f32::consts::LN_2;
        }
        let across = |r: Aabb| {
            let s = r.size();
            2.0 * s.x * s.y * s.z / (s.x * s.y + s.y * s.z + s.z * s.x).max(1e-6)
        };
        self.room.map_or(ENDLESS, |r| 0.11 * across(r))
    }

    /// Dim lines of sight to the sun by clouds, and by scenery that is only a
    /// picture.
    pub fn dim_sun(&self, machine: &mut Machine, sights: &mut [&mut Sight]) {
        if let Some(disc) = &self.sun_pass {
            if !disc.is_clear() {
                for s in sights.iter_mut() {
                    let pass = disc.at(s.ray.d).unwrap_or_else(|| self.sky.as_ref().map_or(1.0, |sky| sky.unclouded(s.ray.d, self.drift)));
                    s.left = s.left * pass;
                }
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
            // Anything but the lens is lit from all sides.
            let sharp = s.lens || s.goal == Goal::Place || s.turned.is_some_and(|t| t.0.of == Medium::Haze);
            if let Some(h) = self.haze(sharp).filter(|_| !s.aired) {
                let len = if s.ray.tmax.is_finite() { s.ray.tmax } else { self.haze_ahead(h, s.ray.o, s.ray.d) };
                let way = Way::new(h, s.ray.o, s.ray.d, len);
                let mut passes = way.passes();
                if let Some((from, cos)) = s.turned.filter(|t| !matches!(t.0.of, Medium::Cloud(_))) {
                    let more = way.detours(Phase::rounds, from, cos)
                        + match s.goal {
                            // Asked for apart.
                            Goal::Sun if self.shafts.is_some() => V3::ZERO,
                            _ if s.ray.tmax.is_finite() => way.detours(Phase::around_lamp, from, cos),
                            _ => way.detours(Phase::wandered, from, cos),
                        };
                    passes += more / way.phase.of(cos);
                }
                s.left = s.left * passes;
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
        self.surroundings(env, false)
    }

    /// The same; if `roughly`, no more is known of a sky than how bright it is where.
    fn surroundings(&mut self, env: &Env, roughly: bool) -> Outside {
        match env {
            Env::Uniform(c) if c.max_comp() <= 0.0 => Outside::default(),
            Env::Uniform(c) if roughly => Outside { env: Some(Arc::new(EnvMap::uniform(*c))), ..Outside::default() },
            Env::Uniform(c) => Outside { env: Some(Arc::new(EnvMap::paint(4, 2, |_| V3x8::splat(*c)))), ..Outside::default() },
            Env::Sky(s) => {
                // The wind only shifts what has been painted already.
                let still = Sky { drift: V3::ZERO, ..s.clone() };
                let prev = self.sky.take();
                let solved = match prev {
                    Some(k) if k.of == still && (roughly || !k.rough) => k,
                    prev => {
                        let dome = Arc::new(if roughly {
                            Dome::rough(&still)
                        } else {
                            Dome::from_previous(&still, prev.as_ref().filter(|k| !k.rough).map(|k| &*k.dome))
                        });
                        Solved { dome, of: still, rough: roughly, maps: [None, None] }
                    }
                };
                let Solved { dome, maps, .. } = self.sky.insert(solved);
                let map = maps[roughly as usize].get_or_insert_with(|| Arc::new(if roughly { dome.rough_map() } else { dome.map() }));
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

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    #[test]
    fn rough_sky_upgrades_when_full_is_asked() {
        let env = Env::Sky(Sky { sun: v3(0.5, 0.5, -0.7).norm(), ..Sky::default() });
        let mut cache = ShotCache::default();
        let rough = cache.surroundings(&env, true);
        assert!(cache.sky.as_ref().is_some_and(|s| s.rough));
        let full = cache.environment(&env);
        assert!(cache.sky.as_ref().is_some_and(|s| !s.rough));
        assert!(!Arc::ptr_eq(rough.sky.as_ref().unwrap(), full.sky.as_ref().unwrap()));
        // A later rough request reuses the full dome without rebuilding.
        let again = cache.surroundings(&env, true);
        assert!(Arc::ptr_eq(full.sky.as_ref().unwrap(), again.sky.as_ref().unwrap()));
    }
}
