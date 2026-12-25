//! Liquid in vessels: `mug with coffee 85%`, at rest until something is
//! poured in.

use super::pour::{liquid, Jug};
use super::{Order, Task};
use crate::ast::Span;
use crate::build::Builder;
use crate::error::{err, Result};
use crate::group::{Group, Piece, Solid};
use crate::material::{Mat, MatRef};
use crate::value::Val;
use em_base::{hash, v3, Xf, V3};
use em_geo::Shape;
use em_scene::Slot;
use em_sim::liquid::Liquid;
use em_sim::pool::{exposed, Drawn, Pool};
use em_sim::stream::Spout;
use em_sim::vessel::Vessel;
use em_sim::Bake;
use std::cell::{OnceCell, RefCell};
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
}

impl Fill {
    /// Height of the liquid over the floor.
    pub fn level(&self) -> f32 {
        self.vessel.level(self.volume)
    }
}

/// Two vessels whose floors are closer than this are one.
const SAME: f32 = 0.5;

/// Pools by what went into them, each worked out when first looked at.
#[derive(Default)]
pub struct Pools {
    /// Vessels found already, with the shapes they are part of.
    vessels: HashMap<u64, (Option<Arc<Vessel>>, Vec<Arc<Shape>>)>,
    baked: HashMap<u64, Rc<OnceCell<RefCell<Bake<Pool>>>>>,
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

/// A vessel of the shot at hand that something is poured into.
pub(super) struct Basin {
    vessel: Vessel,
    volume: f32,
    liquid: Liquid,
    /// Tag, id and material of what was there first, or of the first pour.
    body: (u64, u64, Arc<[Mat]>),
    bubble: Arc<[Mat]>,
    /// Whether two different liquids meet.
    mixes: bool,
    /// The fill this replaces.
    pub over: Option<u64>,
    pours: Vec<Pouring>,
    begin: f32,
    spouts: Vec<Spout>,
    baked: Rc<OnceCell<RefCell<Bake<Pool>>>>,
}

/// One of the streams that go into a basin.
struct Pouring {
    tag: u64,
    id: u64,
    jug: Rc<Jug>,
    path: Vec<V3>,
}

impl Basin {
    /// A basin for a pour that ends up in `vessel`, given in the scene. One
    /// of all the `orders` may have filled it.
    pub fn new(o: &Order, jug: &Rc<Jug>, vessel: Vessel, orders: &[Order]) -> Basin {
        let here = |o: &&Order| o.fill().is_some_and(|(xf, f)| (xf.point(f.vessel.foot) - vessel.foot).len() < SAME);
        let first = orders.iter().find(here);
        let (volume, liquid, body) = match first.and_then(|o| Some((o, o.fill()?))) {
            Some((o, (xf, f))) => {
                let mats = jug.mixture.as_ref().unwrap_or(&f.body[0].mats);
                (f.volume * xf.det().abs(), f.liquid, (o.tag, o.id, mats.clone()))
            }
            None => (0.0, jug.liquid, (o.tag, o.id, jug.mats.clone())),
        };
        Basin {
            vessel,
            volume,
            liquid,
            body,
            bubble: jug.bubble.clone(),
            mixes: jug.mixture.is_some(),
            over: first.map(|o| o.id),
            pours: vec![],
            begin: 0.0,
            spouts: vec![],
            baked: Default::default(),
        }
    }

    /// Does a pour into `vessel` end up here too?
    pub fn is(&self, vessel: &Vessel) -> bool {
        (self.vessel.foot - vessel.foot).len() < SAME
    }

    pub fn add(&mut self, o: &Order, jug: &Rc<Jug>, path: Vec<V3>) {
        self.pours.push(Pouring { tag: o.tag, id: o.id, jug: jug.clone(), path });
    }

    /// All streams are known: find or prepare the simulation.
    pub fn close(&mut self, end: f32, done: &mut Pools) {
        self.begin = self.pours.iter().map(|p| p.jug.after).fold(0.0, f32::min);
        self.spouts = self.pours.iter().map(|p| p.jug.spout(&p.path, self.begin, end)).collect();
        let mut key = hash::combine64(11 + self.mixes as u64, self.volume.to_bits() as u64);
        let mut mix = |v: f32| key = hash::combine64(key, v.to_bits() as u64);
        let v = &self.vessel;
        self.liquid.numbers().into_iter().chain([v.foot.x, v.foot.y, v.foot.z, v.deep]).for_each(&mut mix);
        (0..16).for_each(|i| mix(v.wall(v.deep * (0.06 * i as f32), i as f32)));
        self.spouts.iter().for_each(|s| s.numbers().for_each(&mut mix));
        self.baked = done.baked.entry(key).or_default().clone();
    }

    /// Its liquid from scene time `t` on, while the shutter is open, each
    /// piece with the tag of the statement it comes from.
    pub fn at(&self, t: f32, open: f32) -> Vec<(u64, Piece)> {
        let bake = self.baked.get_or_init(|| {
            let pool = Pool::new(Arc::new(self.vessel.clone()), self.liquid, self.volume, self.spouts.clone(), self.mixes);
            RefCell::new(Bake::new(pool))
        });
        let t = t - self.begin;
        let Drawn { body, strands, bubbles } = exposed(&mut bake.borrow_mut(), t, t + open, self.body.2[0].mat.interior.is_none());
        let (tag, id, mats) = &self.body;
        let own = [(body, mats, 1u64), (bubbles, &self.bubble, 2)].into_iter().map(|(m, mats, k)| (*tag, hash::combine64(*id, k), m, mats));
        let falling = strands.into_iter().zip(&self.pours).map(|(m, p)| (p.tag, p.id, m, &p.jug.mats));
        let there = own.chain(falling).filter(|m| !m.2.tri.is_empty());
        there.map(|(tag, id, m, mats)| (tag, Piece {
            shape: Arc::new(Shape::new(m)),
            xf: Xf::ID,
            mats: mats.clone(),
            id,
            light: None,
            no_shadow: false,
            off_camera: false,
        })).collect()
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
        self.material(&MatRef { name: "stirred".into(), sets, mods: vec![] }, at).map(Some)
    }

    /// Pour a liquid into whatever `vessel` is, up to `level` of its depth.
    pub(crate) fn fill(&mut self, vessel: &mut Group, mat: &MatRef, level: f32, at: Span) -> Result<()> {
        let mat = self.material(&self.flowing(mat), at)?;
        let solid = Solid::new(vessel.clone());
        let Some(inside) = self.cache.bakes.pools.vessel(&solid, V3::ZERO, true) else {
            return err(at, "nothing here can hold a liquid");
        };
        let y = inside.deep * level.clamp(0.02, 0.99);
        let key = [y, inside.foot.x, inside.foot.z].iter().fold(Arc::as_ptr(&inside) as u64, |k, v| hash::combine64(k, v.to_bits() as u64));
        let mats = [mat];
        let still = inside.clone();
        let shape = self.shape(key, &mats, move || Ok(still.body(y, still.rings(y, 0.8), |_, _| (0.0, 0.0, 0.0)))).or_else(|e| err(at, e))?;
        let id = hash::combine64(self.env.seed, 0x6c6971);
        let fill = Fill {
            volume: inside.volume(y),
            liquid: liquid(&mats[0]),
            vessel: inside,
            body: [Piece { id, ..self.piece(shape, mats.into()).pieces.remove(0) }],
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
