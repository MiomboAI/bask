//! Liquid poured over things: `pour honey on pancakes`.

use super::asked::Uses;
use super::held::{Held, FULL};
use super::pool::Bubbly;
use super::{keyed, Order, Task};
use crate::ast::{Cmd, Span};
use crate::build::{Builder, Names};
use crate::error::{err, Result};
use crate::group::{Group, Piece, Solid};
use crate::limits;
use crate::material::{Mat, MatRef};
use crate::sizes::told;
use em_base::{hash, v3, Aabb, Xf, V3};
use em_geo::{shapes, Mesh, PlainWorld, Ray, Shape};
use em_sim::liquid::Liquid;
use em_sim::ground::Ground;
use em_sim::pour::Pour;
use em_sim::skin::{exposed, Skin};
use em_sim::stream::Spout;
use em_sim::vessel::Vessel;
use em_sim::{Bake, Obstacle, RATE};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// What a pouring statement asks for, in the coordinates of its group.
pub struct Jug {
    pub mats: Arc<[Mat]>,
    /// What bubbles in it are made of.
    pub bubble: Bubbly,
    /// What it does to a thing that soaks it up.
    stain: Arc<[Mat]>,
    pub liquid: Liquid,
    /// Where the liquid leaves, where it comes down if it is flung there, and
    /// what it is meant to land on.
    pub from: V3,
    aim: Option<V3>,
    base: Aabb,
    /// The vessel it lands in, if it is one, and whether that holds liquid.
    vessel: Option<(Vessel, bool)>,
    /// What it makes with that liquid, if that is a different one.
    pub mixture: Option<Arc<[Mat]>>,
    /// cm^3 per second, from `after` on, for so many seconds.
    rate: f32,
    pub after: f32,
    lasts: f32,
    /// What it is poured from, if that is to be seen.
    held: Option<Held>,
    /// The side it is on over what it lands on, if the liquid does not show.
    side: V3,
    /// The line that asks for it.
    pub at: Span,
}

impl Jug {
    /// Which way it is poured, on the level.
    fn toward(&self) -> V3 {
        let way = self.aim.map_or(V3::ZERO, |a| v3(a.x - self.from.x, 0.0, a.z - self.from.z));
        if way.len() > 0.1 { way.norm() } else { self.side }
    }

    /// What it is poured from at scene time `t`.
    pub fn held(&self, t: f32) -> impl Iterator<Item = Piece> + '_ {
        let off = (self.after - t).max(t - self.after - self.lasts).max(0.0);
        self.held.iter().flat_map(move |h| h.at(self.from, self.toward(), off))
    }

    /// The stream itself, where its opening is at `path` at every tick from
    /// scene time 0 on and its group is placed by `xf`. Its own time starts at
    /// `begin`, not after 0; what starts before the scene does is under way when
    /// that begins.
    pub fn spout(&self, xf: &Xf, path: &[V3], begin: f32, end: f32) -> Spout {
        let early = vec![path[0]; (-begin * RATE).round() as usize];
        let from = self.after - begin;
        let lasts = self.lasts.min(end - self.after).max(0.0);
        let path: Vec<V3> = early.into_iter().chain(path.iter().copied()).collect();
        // The aim keeps its place under the opening wherever that starts.
        let aim = self.aim.map_or(path[0], |a| path[0] + xf.vector(a - self.from));
        Spout { path, rate: self.rate, from, until: from + lasts, ..Spout::default() }.aimed(aim)
    }

    /// How much is poured before `end`, in cm^3, and for how many seconds.
    pub fn amount(&self, end: f32) -> (f32, f32) {
        let lasts = self.lasts.min(end - self.after).max(0.0);
        (self.rate * lasts, lasts)
    }

    /// Refuse more of it before `end` than can be followed.
    pub fn check(&self, end: f32) -> Result<()> {
        followed(self.at, self.after, end)?;
        let (much, lasts) = self.amount(end);
        if much > limits::POURED {
            let rate = told(self.rate);
            return err(self.at, format!("rate {rate} for {} s comes to {} cm³, and {} are the most: for {}", told(lasts), told(much), limits::POURED, told(limits::POURED / self.rate)));
        }
        Ok(())
    }

    /// The vessel, placed by `xf`, that will fill up rather than have a bit
    /// of liquid spread on its floor.
    pub fn pool(&self, xf: &Xf, end: f32) -> Option<Vessel> {
        let (v, filled) = self.vessel.as_ref()?;
        let v = v.placed(xf);
        let volume = self.amount(end).0;
        // Runny liquid covers a floor sooner than one that mounds.
        let enough = if self.liquid.viscosity > 2.0 { DEEP } else { 0.3 };
        (*filled || v.level(volume) > enough).then_some(v)
    }

    /// Where it comes down, at the height of the top of what it is meant for.
    pub fn foot(&self) -> V3 {
        let foot = self.aim.unwrap_or(self.from);
        v3(foot.x, self.base.hi.y, foot.z)
    }

    /// The column between the spout and what the liquid lands on.
    pub fn extent(&self) -> Aabb {
        let (p, foot, side) = (self.from, self.foot(), v3(1.0, 0.0, 1.0));
        let mut b = Aabb::new(foot - side, p + side);
        b.grow(p - side);
        b.grow(foot + side);
        b
    }
}

/// Viscosity in Pa s of a material that says nothing about it: like paint.
const THICK: f32 = 2.0;
/// How far over what it lands on it leaves: out of sight if nobody says from
/// what, and close if one is to see that.
const HIGH: f32 = 14.0;
const NEAR: f32 = 6.0;
/// Below this, g/(cm s), a liquid keeps the speed it had at the lip; thicker
/// ones creep over it and fall straight.
const RUNNY: f32 = 3.0;

/// A liquid that begins to flow at `begin`, or with the scene, is worked out
/// moment by moment to the `end` of the shot, also where it lies still again.
/// Refuse one for which that is too long.
pub(super) fn followed(at: Span, begin: f32, end: f32) -> Result<()> {
    let long = end - begin.min(0.0);
    if long > limits::FLOWS {
        return err(at, format!("a liquid is followed for {} s at most, and here that would be {}: a shorter shot", limits::FLOWS, told(long)));
    }
    Ok(())
}

/// How a material flows.
pub fn liquid(m: &Mat) -> Liquid {
    Liquid { foam: m.foam, ..Liquid::kitchen(m.visc.unwrap_or(THICK)) }
}

/// Pours by what went into them, each worked out when first looked at.
pub type Pours = HashMap<u64, Rc<OnceCell<RefCell<Baked>>>>;

pub struct Baked {
    bake: Bake<Pour>,
    skin: Skin,
}

/// A pour of the shot at hand.
pub(super) struct Poured {
    pub tag: u64,
    id: u64,
    /// Scene time at which the bake begins.
    begin: f32,
    mats: Arc<[Mat]>,
    /// What bubbles in it are made of, and what it does to what soaks it up.
    air: Arc<[Mat]>,
    stain: Arc<[Mat]>,
    liquid: Liquid,
    spout: Spout,
    room: Aabb,
    /// What is in its way, and how much of it that takes in.
    near: Vec<(Arc<Shape>, Xf, f32)>,
    baked: Rc<OnceCell<RefCell<Baked>>>,
}

impl Poured {
    /// `path` is where the spout is at every tick from scene time 0 on.
    pub fn new(o: &Order, jug: &Jug, path: Vec<V3>, obstacles: &[Obstacle], end: f32, done: &mut Pours) -> Poured {
        let begin = jug.after.min(0.0);
        let spout = jug.spout(&o.xf, &path, begin, end);
        let base = jug.base.transformed(&o.xf);
        let room = room(&spout.path, &base, obstacles, spout.rate * (spout.until - spout.from));
        let near = obstacles.iter().map(|o| (o.shape.clone(), o.path[0], o.soaks));
        let near: Vec<(Arc<Shape>, Xf, f32)> = near.filter(|(s, x, _)| s.bounds().transformed(x).meets(&room)).collect();
        let mut key = 7;
        let mix = |v: f32| key = hash::combine64(key, v.to_bits() as u64);
        jug.liquid.numbers().into_iter().chain(spout.numbers()).for_each(mix);
        for (s, x, soaks) in &near {
            key = keyed(hash::combine64(key ^ soaks.to_bits() as u64, Arc::as_ptr(s) as u64), x);
        }
        let baked = done.entry(key).or_default().clone();
        let (mats, air, stain) = (jug.mats.clone(), jug.bubble[0].clone(), jug.stain.clone());
        Poured { tag: o.tag, id: o.id, begin, mats, air, stain, liquid: jug.liquid, spout, room, near, baked }
    }

    /// Radius of the ball that finds no way into the gaps the liquid passes
    /// over: tension spans a few millimetres, and a sheet does not dive into
    /// a hollow narrower than it is deep.
    fn bridged(&self) -> f32 {
        self.liquid.sheet(self.spout.rate / WIDE).clamp(0.25, 0.8)
    }

    fn bake(&self) -> RefCell<Baked> {
        // Objects stand on y = 0, whether or not something is drawn there.
        let table = shapes::plane(1e4, 1e4);
        let soaking = self.near.iter().map(|(s, x, soaks)| (&s.mesh, *x, *soaks)).chain([(&table, Xf::ID, 0.0)]);
        let soaking: Vec<(&Mesh, Xf, f32)> = soaking.collect();
        let parts: Vec<(&Mesh, Xf)> = soaking.iter().map(|p| (p.0, p.1)).collect();
        let mut under = Aabb::EMPTY;
        self.spout.path.iter().for_each(|&p| under.grow(p));
        let mound = |p: V3| {
            let away = (p - p.max(under.lo).min(under.hi)).map(f32::abs);
            if away.x.max(away.z) < 3.0 { DEEPEST } else { DEEP }
        };
        let ground = Ground::new(&parts, self.room, cell(&self.liquid), self.bridged(), DEEPEST, mound);
        let ground = Arc::new(ground.soaking(&soaking));
        let pour = Pour::new(ground.clone(), self.liquid, self.spout.clone());
        RefCell::new(Baked { bake: Bake::new(pour), skin: Skin::new(ground) })
    }

    /// The liquid from scene time `t` on, for as long as the shutter is open.
    pub fn at(&self, t: f32, open: f32) -> Vec<Piece> {
        let Baked { bake, skin } = &mut *self.baked.get_or_init(|| self.bake()).borrow_mut();
        let t = t - self.begin;
        let [body, thread, bubbles, stain] = exposed(skin, bake, t, t + open);
        let clear = self.mats[0].mat.interior.is_some();
        let bubbles = if clear { bubbles } else { Mesh::default() };
        let all = [(body, &self.mats), (thread, &self.mats), (bubbles, &self.air), (stain, &self.stain)];
        let there = all.into_iter().enumerate().filter(|(_, m)| !m.0.tri.is_empty());
        there.map(|(i, (m, mats))| Piece {
            shape: Arc::new(Shape::new(m)),
            xf: Xf::ID,
            mats: mats.clone(),
            id: hash::combine64(self.id, i as u64),
            light: None,
            no_shadow: false,
            off_camera: false,
            slight: false,
        }).collect()
    }
}

/// Width, in cm, over which a pour comes down a side.
const WIDE: f32 = 5.0;
/// The greatest depths expected under the stream and elsewhere, in cm.
const DEEPEST: f32 = 1.8;
const DEEP: f32 = 0.9;

/// Distance in cm between the points a film is computed on: a millimetre for
/// what is thick, up to two for what is runny and spreads far.
fn cell(l: &Liquid) -> f32 {
    0.1 * (2.0 / l.viscosity).powf(0.25).clamp(1.0, 2.0)
}

/// How fast one would pour, in cm^3 per second: so that it takes some seconds
/// to cover the thing or to fill the vessel, but only a little into a drink.
fn plenty(base: &Aabb, vessel: Option<&(Vessel, bool)>, l: &Liquid) -> f32 {
    let s = base.size();
    match vessel {
        Some((_, true)) => 8.0,
        Some((v, _)) if l.viscosity < RUNNY => (v.volume(v.deep) / 10.0).clamp(8.0, 40.0),
        _ => (0.8 * (s.x * s.z + 2.0 * s.y * (s.x + s.z)).sqrt()).clamp(5.0, 25.0),
    }
}

/// Where `volume` leaving from `path` can get to: on `base`, and from there
/// down to the lowest of what lies around it.
fn room(path: &[V3], base: &Aabb, obstacles: &[Obstacle], volume: f32) -> Aabb {
    /// How far down it is followed.
    const FALLS: f32 = 40.0;
    let mut b = Aabb::EMPTY;
    path.iter().for_each(|&p| b.grow(p));
    let wide = 1.3 * (volume / (0.25 * std::f32::consts::PI)).sqrt() + 3.0;
    let side = v3(wide, 0.0, wide);
    let low = lowest(&Aabb::new(b.lo - side, b.hi + side), base.hi.y, obstacles).min(base.lo.y);
    let high = (base.hi.y + 6.0).min(b.lo.y - 0.5).max(base.hi.y + 0.5);
    Aabb::new(v3(b.lo.x, low.max(base.hi.y - FALLS) - 2.0, b.lo.z) - side, v3(b.hi.x, high, b.hi.z) + side)
}

/// The lowest place one gets to on the way down from height `from`, wherever
/// over `area` one starts. The ground at height 0 is always there.
fn lowest(area: &Aabb, from: f32, obstacles: &[Obstacle]) -> f32 {
    let things = PlainWorld::new(obstacles.iter().map(|o| (o.shape.clone(), o.path[0])));
    const N: usize = 5;
    let down = |k: usize| {
        let at = |i: usize, lo: f32, hi: f32| lo + (hi - lo) * (i as f32 + 0.5) / N as f32;
        let o = v3(at(k % N, area.lo.x, area.hi.x), from, at(k / N, area.lo.z, area.hi.z));
        let far = things.far(Ray { o, d: -V3::Y, tmin: 0.0, tmax: f32::INFINITY });
        if far.is_finite() { from - far } else { 0.0 }
    };
    (0..N * N).map(down).fold(from, f32::min)
}

impl Builder<'_> {
    /// A thing of that kind to pour from, full if it can be.
    fn full(&mut self, kind: &str, at: Span, names: &Names) -> Result<Group> {
        let mut c = Cmd { head: kind.into(), args: vec![], body: vec![], bind: None };
        if self.asks(kind, FULL) {
            c.set(FULL, 1.0, at);
        }
        Ok((*self.make(&c.head, &c.args, at, names)?.0).clone())
    }

    /// A material as long as it flows: paint in the pot is not the dry coat
    /// that goes by the same name. The library calls it `wet_paint`.
    pub(super) fn flowing(&self, m: &MatRef) -> MatRef {
        let wet = format!("wet_{}", m.name);
        let name = if self.lib.mats.contains_key(&wet) { wet } else { m.name.clone() };
        MatRef { name, ..m.clone() }
    }

    /// `pour honey on pancakes from 0,20,0 rate 8 after 1 for 4`: a stream
    /// that begins `from` above the middle of the top of what it lands on, or
    /// leaves what stands there: `pour wine in glass from bottle`.
    pub(crate) fn poured(&mut self, c: &Cmd, at: Span, support: Option<&Rc<Solid>>, names: &Names) -> Result<Group> {
        const USES: Uses = Uses { settings: &["from", "rate", "after", "for"], posture: &["turn"], beside: false, high: false };
        let asked = self.asked(&c.head, &USES, &c.args, at, support, names)?;
        // `pour cream` names the liquid; the rest are arguments like any.
        let Some(mat) = &asked.got.mat else { return err(at, "pour takes a liquid, as in: pour honey on pancakes") };
        let mat = self.material(&self.flowing(mat).edited(&asked.got.edits), at)?;
        let solid = &asked.base;
        let fill = solid.as_ref().and_then(|s| s.group.sims.iter().find_map(Order::fill));
        let mixture = match fill {
            Some((_, f)) => self.mixture(&f.body[0].mats[0], &mat, at)?,
            None => None,
        };
        let (stain, bubble) = (self.stain(&mat, at)?, self.bubbles(&mat, at)?);
        let vessel = match (fill, solid) {
            (Some((xf, f)), _) => Some((f.vessel.placed(&xf), true)),
            (None, Some(s)) => self.cache.bakes.pools.vessel(s, s.middle(), false).map(|v| ((*v).clone(), false)),
            _ => None,
        };
        let liquid = liquid(&mat);
        // What is runny leaves in an arc, from beside a vessel to its middle.
        let into = vessel.as_ref().map(|v| &v.0).filter(|_| liquid.viscosity < RUNNY);
        let aim = into.map(|v| v.foot + V3::Y * (0.5 * v.deep));
        // `turn` goes around it with that.
        let turned = Xf::rotate(V3::Y, -asked.got.place.turn.unwrap_or(0.0).to_radians());
        let beside = into.map_or(V3::ZERO, |v| turned.vector(v3(0.7 * v.reach + 2.0, 0.0, -0.4 * v.reach)));
        // A dent in the top of a pancake does not make it a vessel.
        let hollow = vessel.as_ref().filter(|(v, filled)| *filled || v.deep > DEEP);
        let place = if hollow.is_some() { asked.over(0.0) } else { asked.crest() };
        let (source, from) = match asked.source() {
            Some(kind) => (Some(self.full(kind, at, names)?), place + V3::Y * NEAR + beside),
            None => (None, asked.from(place)?.unwrap_or(place + V3::Y * HIGH + beside)),
        };
        let rate = asked.num("rate")?.unwrap_or(plenty(&asked.bounds(), hollow, &liquid)).max(0.05);
        if asked.got.place.turn.is_some() && source.is_none() && beside == V3::ZERO {
            return err(at, "turn says from which side it is poured, and this comes from straight above");
        }
        let mut jug = Jug {
            at: self.line(at),
            held: None,
            side: turned.vector(-V3::X),
            aim,
            vessel,
            mixture: mixture.map(|m| [m].into()),
            bubble,
            stain: [stain].into(),
            liquid,
            mats: [mat].into(),
            from,
            base: asked.bounds(),
            rate,
            after: asked.num("after")?.unwrap_or(0.0),
            lasts: asked.num("for")?.unwrap_or(f32::INFINITY).max(0.0),
        };
        jug.held = source.map(|g| Held::new(g, jug.toward()));
        let id = self.env.seed;
        let order = Order { tag: id, id, xf: Xf::ID, task: Task::Pour(Rc::new(jug)) };
        Ok(Group { sims: vec![order], set: true, ..Group::default() })
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_base::Aabb;

    #[test]
    fn honey_lands_on_the_block_whichever_frame_is_asked_first() {
        let film = Film::compile("box 7,3,7 round .5\npour honey on box from 8 rate 12 after -1\nshot 1s").unwrap();
        let mut a = film.stage(0, Cache::default()).unwrap();
        let mut b = film.stage(0, Cache::default()).unwrap();
        let wet = |s: &mut crate::Stage, frame: usize| {
            let scene = s.scene(frame).unwrap();
            let honey: Vec<_> = scene.items.iter().filter(|i| i.materials[0].name == "honey").cloned().collect();
            assert_eq!(honey.len(), 2, "a body and a thread");
            assert_eq!(scene.items.iter().filter(|i| i.materials[0].name == "air").count(), 1, "a few bubbles");
            honey
        };
        let late = wet(&mut a, 20);
        wet(&mut b, 3);
        let same = wet(&mut b, 20);
        for (x, y) in late.iter().zip(&same) {
            assert!(x.id == y.id && x.shape.mesh.p == y.shape.mesh.p && x.shape.mesh.motion == y.shape.mesh.motion);
        }
        let over = |b: &Aabb| b.hi.y > 3.2 && b.hi.y < 6.0 && b.hi.x < 5.5 && b.lo.x > -5.5;
        assert!(over(&late[0].shape.bounds()), "{:?}", late[0].shape.bounds());
    }

    #[test]
    fn a_pour_without_a_place_comes_down_on_something_and_not_in_a_gap() {
        // Where the thread is, half a second after it began.
        let thread = |on: &str| {
            let film = Film::compile(&format!("a = {on}\npour honey on a after -.5\nshot .5s")).unwrap();
            let scene = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
            let honey = scene.items.iter().filter(|i| i.materials[0].name == "honey").map(|i| i.shape.bounds());
            honey.max_by(|a, b| a.hi.y.total_cmp(&b.hi.y)).unwrap().center()
        };
        let slab = thread("box 12,2,12");
        assert!(slab.x.abs() < 1.2 && slab.z > 1.0 && slab.z < 2.8, "{slab:?} over a slab");
        let balls = thread("row 2 gap 1 ball 2");
        assert!((balls.x.abs() - 2.5).abs() < 1.4, "{balls:?} over two balls");
    }

    #[test]
    fn honey_covers_what_was_dropped_before() {
        let top = |src: &str| {
            let film = Film::compile(&format!("box 9,2,9 round .3\n{src}\npour honey on box from 8 rate 8 after .9\nshot 2.4s")).unwrap();
            let scene = film.stage(0, Cache::default()).unwrap().scene(56).unwrap();
            let honey = scene.items.iter().filter(|i| i.materials[0].name == "honey" && i.shape.bounds().size().x > 3.0);
            honey.map(|i| i.shape.bounds().hi.y).fold(0.0, f32::max)
        };
        let (bare, ball) = (top(""), top("drop box 3,1.6,3 plastic on box from 4 bounce 0"));
        assert!(ball > bare + 1.2, "{ball} over the box, {bare} without");
    }

    #[test]
    fn paint_is_wet_as_long_as_it_flows() {
        let film = Film::compile("box 6,2,6 paint
pour paint on box rate 4 after -.3
mug with paint at 12
shot 1s").unwrap();
        let mut stage = film.stage(0, Cache::default()).unwrap();
        let scene = stage.scene(1).unwrap();
        let named = |name: &str| scene.items.iter().filter(|i| i.materials.iter().any(|m| m.name == name)).count();
        // A body, a thread and what is in the mug; and the box.
        assert_eq!((named("wet_paint"), named("paint")), (3, 1));
    }

    #[test]
    fn turn_says_from_which_side_it_is_poured() {
        // Where the bottle is, half a second after it began.
        let bottle = |words: &str| {
            let film = Film::compile(&format!("a = tumbler\npour wine in a from bottle after -.5 {words}\nshot .5s")).unwrap();
            let scene = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
            let glass = scene.items.iter().map(|i| i.shape.bounds().transformed(&i.xf[0])).filter(|b| b.hi.y > 15.0);
            glass.fold(Aabb::EMPTY, |b, o| b.union(&o)).center()
        };
        let [usual, back] = ["", "turn 180"].map(bottle);
        assert!(usual.x.hypot(usual.z) > 4.0 && usual.x * back.x < 0.0, "{usual:?} {back:?}");
        let told = Film::compile("box 9,2,9\npour honey on box turn 40").unwrap().proofread();
        assert!(told.len() == 1 && told[0].msg.contains("straight above"), "{told:?}");
    }
}
