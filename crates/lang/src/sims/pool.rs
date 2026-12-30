//! Liquid in vessels: `mug with coffee 85%`, at rest until something is
//! poured or falls in.

use super::pour::{liquid, Jug};
use super::{Order, Task};
use crate::ast::Span;
use crate::build::Builder;
use crate::error::{err, Result};
use crate::group::{Group, Piece, Solid};
use crate::material::{Mat, MatRef};
use crate::place::Level;
use crate::sizes::told;
use crate::value::Val;
use em_base::{hash, v3, Aabb, Xf, V3};
use em_geo::Shape;
use em_scene::Slot;
use em_sim::liquid::Liquid;
use em_sim::pool::{Drawn, Pool};
use em_sim::vessel::Vessel;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// A vessel and the liquid at rest in it, in the coordinates of its group.
pub struct Fill {
    pub vessel: Arc<Vessel>,
    /// cm^3.
    volume: f32,
    liquid: Liquid,
    /// What it looks like until it is disturbed.
    pub body: [Piece; 1],
    /// What its bubbles are made of, if it sparkles.
    bubble: Option<Bubbly>,
    /// The line that asks for it.
    at: Span,
}

/// The air, the skin and the froth that bubbles of a liquid are made of.
pub type Bubbly = [Arc<[Mat]>; 3];

impl Fill {
    /// Height of the liquid over the floor.
    pub fn level(&self) -> f32 {
        self.vessel.level(self.volume)
    }

    /// Whether it stays as it is unless something disturbs it.
    pub fn quiet(&self) -> bool {
        self.bubble.is_none()
    }
}

/// Two vessels whose floors are closer than this are one.
const SAME: f32 = 0.5;

/// Vessels found already, with the shapes they are part of.
#[derive(Default)]
pub struct Pools {
    vessels: HashMap<u64, (Option<Arc<Vessel>>, Vec<Arc<Shape>>)>,
}

impl Pools {
    /// The vessel under the upright line through `axis`, if there is one, or
    /// the one under its lid if it was `filled` before.
    pub fn vessel(&mut self, solid: &Solid, axis: V3, filled: bool) -> Option<Arc<Vessel>> {
        let axis = v3(axis.x, solid.bounds.hi.y + 1.0, axis.z);
        let mut key = hash::combine64(axis.x.to_bits() as u64, axis.z.to_bits() as u64) ^ filled as u64;
        let mut shapes = vec![];
        for (p, xf) in solid.group.solids() {
            key = super::keyed(hash::combine64(key, Arc::as_ptr(&p.shape) as u64), &xf);
            shapes.push(p.shape.clone());
        }
        let found = || match filled {
            true => Vessel::filled(axis, |o, d| solid.touch(o, d)),
            false => Vessel::find(axis, |o, d| solid.cast(o, d)),
        };
        self.vessels.entry(key).or_insert_with(|| (found().map(Arc::new), shapes)).0.clone()
    }
}

/// A vessel of the shot at hand that something happens to.
pub(super) struct Basin {
    vessel: Vessel,
    volume: f32,
    liquid: Liquid,
    /// Tag, id and material of what was there first, or of the first pour.
    body: (u64, u64, Arc<[Mat]>),
    /// What bubbles are made of, if anything makes some.
    bubble: Option<Bubbly>,
    /// Whether two different liquids meet.
    mixes: bool,
    /// The fill this replaces.
    pub over: Option<u64>,
    pours: Vec<Pouring>,
    /// The line that asked for what was there first.
    pub at: Span,
}

/// One of the streams that go into a basin.
struct Pouring {
    tag: u64,
    id: u64,
    xf: Xf,
    jug: Rc<Jug>,
    path: Vec<V3>,
}

impl Basin {
    /// Liquid at rest, if that is what `o` stands for.
    pub fn still(o: &Order) -> Option<Basin> {
        let (xf, f) = o.fill()?;
        Some(Basin {
            vessel: f.vessel.placed(&xf),
            volume: f.volume * xf.det().abs(),
            liquid: f.liquid,
            body: (o.tag, o.id, f.body[0].mats.clone()),
            bubble: f.bubble.clone(),
            mixes: false,
            over: Some(o.id),
            pours: vec![],
            at: f.at,
        })
    }

    /// What pours into `vessel`, placed in the scene, end up in. One of all
    /// the `orders` may have filled it.
    pub fn under(o: &Order, jug: &Rc<Jug>, vessel: Vessel, orders: &[Order]) -> Basin {
        let empty = Basin {
            vessel,
            volume: 0.0,
            liquid: jug.liquid,
            body: (o.tag, o.id, jug.mats.clone()),
            bubble: None,
            mixes: false,
            over: None,
            pours: vec![],
            at: jug.at,
        };
        orders.iter().filter_map(Basin::still).find(|b| b.is(&empty.vessel)).unwrap_or(empty)
    }

    /// Does a pour into `vessel` end up here too?
    pub fn is(&self, vessel: &Vessel) -> bool {
        (self.vessel.foot - vessel.foot).len() < SAME
    }

    pub fn add(&mut self, o: &Order, jug: &Rc<Jug>, path: Vec<V3>) {
        if let Some(both) = &jug.mixture {
            (self.body.2, self.mixes) = (both.clone(), true);
        }
        self.bubble = Some(jug.bubble.clone());
        self.pours.push(Pouring { tag: o.tag, id: o.id, xf: o.xf, jug: jug.clone(), path });
    }

    /// The room it takes up.
    pub fn bounds(&self) -> Aabb {
        let (v, side) = (&self.vessel, v3(self.vessel.reach, 0.0, self.vessel.reach));
        Aabb::new(v.foot - side, v.foot + side + V3::Y * v.deep)
    }

    /// How much it sparkles: 1 is water that was just opened.
    pub fn sparkles(&self) -> f32 {
        self.body.2[0].fizz
    }

    /// When something begins to happen here, in scene time. Bubbles that rise by
    /// themselves have long been doing so when the scene begins.
    pub fn begins(&self) -> f32 {
        const LONG: f32 = -2.5;
        let first = if self.sparkles() > 0.0 { LONG } else { 0.0 };
        self.pours.iter().map(|p| p.jug.after).fold(first, f32::min)
    }

    /// The simulation from `begin` to `end`, and a key that stands for it.
    pub fn pool(&self, begin: f32, end: f32) -> (u64, Pool) {
        let spouts: Vec<_> = self.pours.iter().map(|p| p.jug.spout(&p.xf, &p.path, begin, end)).collect();
        let mut key = hash::combine64(11 + self.mixes as u64, self.volume.to_bits() as u64);
        let mut mix = |v: f32| key = hash::combine64(key, v.to_bits() as u64);
        let v = &self.vessel;
        self.liquid.numbers().into_iter().chain([v.foot.x, v.foot.y, v.foot.z, v.deep]).for_each(&mut mix);
        (0..16).for_each(|i| mix(v.wall(v.deep * (0.06 * i as f32), i as f32)));
        spouts.iter().for_each(|s| s.numbers().for_each(&mut mix));
        let much = self.sparkles();
        mix(much);
        let pool = Pool::new(Arc::new(v.clone()), self.liquid, self.volume, spouts, self.mixes);
        (key, if much > 0.0 { pool.sparkling(much, self.body.1 as u32) } else { pool })
    }

    /// Whether nothing shows through its liquid.
    pub fn opaque(&self) -> bool {
        self.body.2[0].mat.interior.is_none()
    }

    /// The pieces its liquid consists of, each with the tag of the statement
    /// it comes from.
    pub fn pieces(&self, d: Drawn) -> Vec<(u64, Piece)> {
        let (tag, id, mats) = &self.body;
        let own = |k: u64, m, mats| (*tag, hash::combine64(*id, k), m, mats);
        // A ray keeps apart which bodies it is inside of by their pieces: what
        // may overlap has to be several.
        let mut all = vec![own(1, d.body, mats), own(3, d.drops, mats)];
        if let Some([air, skin, froth]) = &self.bubble {
            let [wide, fine] = d.domes;
            all.extend([own(2, d.bubbles, air), own(4, wide, skin), own(5, fine, froth)]);
        }
        all.extend(d.crowns.into_iter().map(|(k, m)| own(6 + k as u64, m, mats)));
        all.extend(d.strands.into_iter().zip(&self.pours).map(|(m, p)| (p.tag, p.id, m, &p.jug.mats)));
        all.retain(|m| !m.2.tri.is_empty());
        let piece = |(tag, id, m, mats): (u64, u64, _, &Arc<[Mat]>)| (tag, Piece {
            shape: Arc::new(Shape::new(m)),
            xf: Xf::ID,
            mats: mats.clone(),
            id,
            light: None,
            no_shadow: false,
            off_camera: false,
            slight: false,
        });
        all.into_iter().map(piece).collect()
    }
}

/// What a liquid does to light inside: absorption and scattering per cm.
fn substance(m: &Mat) -> (V3, f32) {
    if let Some(i) = m.mat.interior {
        return (i.absorb, 0.1);
    }
    // Known by the colour of a thick layer of it.
    let out = m.mat.program.eval(1, |_, _| 0.0);
    let at = |s: Slot| m.mat.slots.iter().position(|x| *x == s).map_or(Slot::DEFAULTS[s as usize], |i| out[i][0]);
    const SCATTER: f32 = 25.0;
    let absorb = |s: Slot| {
        let r = at(s).clamp(0.01, 0.99);
        SCATTER * (1.0 - r).powi(2) / (2.0 * r)
    };
    (v3(absorb(Slot::ColorR), absorb(Slot::ColorG), absorb(Slot::ColorB)), SCATTER)
}

impl Builder<'_> {
    /// What two liquids make together, unless they are the same or both let
    /// light through.
    pub(super) fn mixture(&mut self, a: &Mat, b: &Mat, at: Span) -> Result<Option<Mat>> {
        if a.key == b.key || (a.mat.interior.is_some() && b.mat.interior.is_some()) {
            return Ok(None);
        }
        let ((absorbs, scatters), (absorbs2, scatters2)) = (substance(a), substance(b));
        let sets = [
            ("absorbs", Val::color(absorbs)),
            ("scatters", Val::k(scatters)),
            ("absorbs2", Val::color(absorbs2)),
            ("scatters2", Val::k(scatters2)),
        ];
        let sets = sets.into_iter().map(|(n, v)| (n.to_string(), v)).collect();
        self.material(&MatRef { sets, ..MatRef::named("stirred") }, at).map(Some)
    }

    /// What bubbles of a liquid are made of. Those too fine to look through are
    /// froth, all together.
    pub(super) fn bubbles(&mut self, liquid: &Mat, at: Span) -> Result<Bubbly> {
        let sets = vec![("absorbs".to_string(), Val::color(substance(liquid).0))];
        let kinds = [("air", vec![]), ("bubble", vec![]), ("froth", sets)];
        let [air, skin, froth] = kinds.map(|(name, sets)| self.material(&MatRef { sets, ..MatRef::named(name) }, at));
        Ok([[air?].into(), [skin?].into(), [froth?].into()])
    }

    /// What a liquid does to something porous that has drunk it: what light
    /// comes back out has been on its way through that for `WANDERS` cm, and
    /// has got out of pores that are full.
    pub(super) fn stain(&mut self, liquid: &Mat, at: Span) -> Result<Mat> {
        const WANDERS: f32 = 0.45;
        const FULL: f32 = 0.65;
        let light = substance(liquid).0.map(|a| (FULL * (-a * WANDERS).exp()).sqrt());
        let sets = vec![("stain".to_string(), Val::color(light))];
        self.material(&MatRef { sets, ..MatRef::named("soaked") }, at)
    }

    /// Pour a liquid into whatever `vessel` is, up to a `level`.
    pub(crate) fn fill(&mut self, vessel: &mut Group, mat: &MatRef, level: Level, at: Span) -> Result<()> {
        let flows = self.material(&self.flowing(mat), at)?;
        let solid = Solid::new(vessel.clone());
        let Some(inside) = self.cache.bakes.pools.vessel(&solid, V3::ZERO, true) else {
            return err(at, "nothing here can hold a liquid");
        };
        let share = match level {
            Level::Share(k) => k,
            Level::Deep(d) if d <= inside.deep => d / inside.deep,
            Level::Deep(d) => return err(at, format!("it is {} cm deep inside, so there is no room for {} cm of {}", told(inside.deep), told(d), mat.name)),
        };
        let y = inside.deep * share.clamp(0.02, 0.99);
        let key = [y, inside.foot.x, inside.foot.z].iter().fold(Arc::as_ptr(&inside) as u64, |k, v| hash::combine64(k, v.to_bits() as u64));
        let bubble = if flows.fizz > 0.0 { Some(self.bubbles(&flows, at)?) } else { None };
        let mats = [flows];
        let still = inside.clone();
        let shape = self.shape(key, &mats, move || Ok(still.body(y, still.rings(y, 0.8), |_, _| (0.0, 0.0, 0.0)))).or_else(|e| err(at, e))?;
        let id = hash::combine64(self.env.seed, 0x6c6971);
        let fill = Fill {
            volume: inside.volume(y),
            liquid: liquid(&mats[0]),
            vessel: inside,
            body: [Piece { id, ..self.piece(shape, mats.into()).pieces.remove(0) }],
            bubble,
            at: self.line(at),
        };
        vessel.sims.push(Order { tag: id, id, xf: Xf::ID, task: Task::Still(Rc::new(fill)) });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_scene::Item;

    fn made_of(s: &mut crate::Stage, frame: usize, mat: &str) -> Vec<Item> {
        s.scene(frame).unwrap().items.iter().filter(|i| i.materials[0].name == mat).cloned().collect()
    }

    #[test]
    fn milk_rises_and_mixes_in_the_cup_it_is_poured_into_and_in_no_other() {
        let src = "table\n  a = mug with coffee 60%\n  b = mug with coffee 60% right\npour milk in a rate 20\nshot 1s";
        let film = Film::compile(src).unwrap();
        let mut s = film.stage(0, Cache::default()).unwrap();
        let mixed = made_of(&mut s, 23, "stirred");
        assert_eq!((mixed.len(), made_of(&mut s, 23, "coffee").len(), made_of(&mut s, 23, "milk").len()), (1, 1, 1));
        let level = |i: &Item| i.shape.bounds().hi.y + i.xf[0].o.y;
        let still = level(&made_of(&mut s, 23, "coffee")[0]);
        assert!(level(&mixed[0]) > still + 0.2, "{} over {still}", level(&mixed[0]));
        assert!(mixed[0].shape.mesh.uv.iter().any(|u| u[0] > 0.2));
    }

    #[test]
    fn a_stream_finds_the_middle_of_a_mug_however_that_is_turned() {
        for turn in [0, 70, -130] {
            let film = Film::compile(&format!("mug turn {turn} at 0,0\npour coffee in mug from 4,8,-1 after -1\nshot 1s")).unwrap();
            let mut s = film.stage(0, Cache::default()).unwrap();
            let all = made_of(&mut s, 5, "coffee");
            let thread = all.iter().max_by(|a, b| a.shape.bounds().hi.y.total_cmp(&b.shape.bounds().hi.y)).unwrap();
            let foot = thread.shape.mesh.p.iter().min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
            assert!(foot.x.hypot(foot.z) < 1.5, "at {foot:?}, turned by {turn}");
        }
    }

    #[test]
    fn berries_float_whether_they_fall_in_or_the_milk_comes_to_them() {
        let top = |s: &mut crate::Stage, frame: usize, mat: &str| {
            // Point by point: the box around a ball that has turned is larger.
            let high = |i: &Item| i.shape.mesh.p.iter().map(|p| i.xf[0].point(*p).y).fold(f32::NEG_INFINITY, f32::max);
            made_of(s, frame, mat).iter().map(high).fold(f32::NEG_INFINITY, f32::max)
        };
        let fall = "table\n  b = bowl with milk 60%\n  drop ball .8 plastic stock .5,1,1 on b from 20 after -4\nshot 1s";
        let come = "table\n  b = bowl\n  drop ball .8 plastic stock .5,1,1 on b from 5 after -6\npour milk in b from 3,14,0 rate 120 after -5 for 2.5\nshot 1s";
        for src in [fall, come] {
            let film = Film::compile(src).unwrap();
            let mut s = film.stage(0, Cache::default()).unwrap();
            // Half of it is over the milk from the first frame on.
            let (ball, milk) = (top(&mut s, 0, "plastic"), top(&mut s, 0, "milk"));
            assert!((ball - milk - 0.7).abs() < 0.15, "{ball} over {milk}: {src}");
            assert!((top(&mut s, 20, "plastic") - ball).abs() < 0.05);
        }
    }

    #[test]
    fn soda_sparkles_and_water_does_not() {
        let highest = |s: &mut crate::Stage, frame: usize| made_of(s, frame, "air").iter().map(|i| i.shape.bounds().hi.y).fold(0.0, f32::max);
        let [soda, water] = ["soda", "water"].map(|d| Film::compile(&format!("tumbler with {d} 70%\nshot 1s")).unwrap());
        let (mut soda, mut water) = (soda.stage(0, Cache::default()).unwrap(), water.stage(0, Cache::default()).unwrap());
        assert!(highest(&mut soda, 0) > 5.0 && highest(&mut soda, 0) != highest(&mut soda, 9));
        assert_eq!(highest(&mut water, 0), 0.0);
    }

    #[test]
    fn a_jar_is_filled_under_its_lid() {
        let film = Film::compile("jar with honey 80%\nshot 1s").unwrap();
        let mut s = film.stage(0, Cache::default()).unwrap();
        let honey = made_of(&mut s, 0, "honey")[0].shape.bounds().size();
        assert!(honey.y > 8.0 && honey.x > 7.0, "{honey:?}");
    }

    #[test]
    fn an_empty_bowl_fills_and_a_drop_on_a_plate_stays_a_puddle() {
        let body = |src: &str| {
            let film = Film::compile(src).unwrap();
            let mut s = film.stage(0, Cache::default()).unwrap();
            made_of(&mut s, 20, "cream").iter().map(|i| i.shape.bounds().size().x).fold(0.0, f32::max)
        };
        assert!(body("bowl\npour cream in bowl rate 90\nshot 1s") > 7.5);
        assert!(body("plate\npour cream visc 1 on plate rate 4\nshot 1s") < 7.0);
    }
}
