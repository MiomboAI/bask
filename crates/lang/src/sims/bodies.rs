//! Rigid bodies: `loose` and `push` on any object, `drop`, and the heap that
//! `pile` finds. The vessels they may fall into are part of their simulation.

use super::asked::{Asked, Uses};
use super::pool::Basin;
use super::pour::followed;
use super::toss::{self, Goal, Leaving, Toss};
use super::{keyed, Order, Task};
use crate::arrange::Many;
use crate::ast::{Arg, Cmd, Expr, Span};
use crate::build::{Builder, Named, Names};
use crate::error::{err, Result};
use crate::group::{Group, Piece, Solid};
use crate::limits;
use crate::sizes::{told, Measure};
use em_base::{hash, v3, Aabb, Xf, V3};
use em_geo::{shapes, Mesh, Shape};
use em_scene::sound::Stock;
use em_sim::form::Form;
use em_sim::rigid::{Rigid, Start, Touch};
use em_sim::vessel::Vessel;
use em_sim::world::World;
use em_sim::{Bake, Obstacle, GRAVITY, RATE};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// Height in cm from which things are let go if nothing is said about it.
const HIGH: f32 = 20.0;

/// A body free to move.
pub struct Loose {
    pub pieces: Vec<Piece>,
    pub free: Free,
    /// Not there before it is let go.
    pub hidden: bool,
    /// The line that asks for it.
    pub at: Span,
}

/// How a thing is let go, as its statement says it.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Free {
    /// Velocity in cm/s and spin in turns per second.
    pub push: V3,
    pub spin: V3,
    /// Scene time at which it is let go. What fell before the scene begins has
    /// come to rest by then.
    pub after: f32,
    pub bounce: Option<f32>,
}

/// The scene time `t` as one at which something begins to move: that can be
/// before the film does, but is not looked for all through a night.
pub(crate) fn begins(t: f32, at: Span) -> Result<f32> {
    if t < -limits::EARLY {
        return err(at, format!("after {}: nothing begins more than {} s before the film", told(t), limits::EARLY));
    }
    Ok(t)
}

impl Free {
    /// Hard things slide easily, and what rings gives back what it is dealt.
    fn touch(&self, stock: Stock) -> Touch {
        let friction = 0.25 + 0.3 / (1.0 + stock.speed);
        let bounce = 0.12 + 0.55 * stock.ring / (stock.ring + 8.0);
        Touch { friction, bounce: self.bounce.unwrap_or(bounce), ..Touch::default() }
    }
}

/// Forms of bodies and their finished simulations, by what went into them.
#[derive(Default)]
pub struct Bodies {
    forms: HashMap<u64, Arc<Form>>,
    /// How far they get from where they fall, and how they lie in the end.
    rests: HashMap<u64, (f32, Xf)>,
    worlds: HashMap<u64, Rc<RefCell<Bake<World>>>>,
}

impl Bodies {
    /// Form of a body made of `pieces`, given in its own frame.
    fn form(&mut self, pieces: &[Piece]) -> (u64, Arc<Form>) {
        let key = pieces.iter().fold(1, |h, p| {
            // Copies of a thing differ in the last digits of their transforms.
            let round = |v: V3| v.map(|c| (c * 1e3).round() * 1e-3);
            let m = Xf { x: round(p.xf.x), y: round(p.xf.y), z: round(p.xf.z), o: round(p.xf.o) };
            let h = p.mats.iter().fold(h, |h, m| hash::combine64(h, m.stock.speed.to_bits() as u64));
            keyed(hash::combine64(h, p.shape.key()), &m)
        });
        let form = self.forms.entry(key).or_insert_with(|| Arc::new(Form::new(&firm(pieces))));
        (key, form.clone())
    }

    /// How `body`, moved by `xf`, begins if it is let go in `wait` seconds; its
    /// pieces in its own frame, and what tells it from others.
    fn start(&mut self, body: &Loose, xf: &Xf, wait: f32) -> (u64, Vec<Piece>, Start) {
        let (frame, pieces) = framed(&body.pieces);
        let (form_key, form) = self.form(&pieces);
        let at = *xf * frame;
        let (speed, spin) = (xf.vector(body.free.push), xf.vector(body.free.spin) * std::f32::consts::TAU);
        let stock = mixed(&pieces);
        let (touch, mass) = (body.free.touch(stock), form.volume * stock.density);
        let values = [speed.x, speed.y, speed.z, spin.x, spin.y, spin.z, wait, touch.friction, touch.bounce, mass];
        let key = values.iter().fold(keyed(form_key, &at), |k, v| hash::combine64(k, v.to_bits() as u64));
        (key, pieces, Start { form, mass, at, speed, spin, wait, hidden: body.hidden, touch })
    }

    /// How far `body` gets on level ground from where it falls until it lies
    /// still, and how it is turned by then.
    fn rest(&mut self, body: &Loose) -> (f32, Xf) {
        const WATCHED: f32 = 6.0;
        let (key, _, start) = self.start(body, &Xf::ID, 0.0);
        *self.rests.entry(key).or_insert_with(|| {
            let (at, from) = (start.at, start.at.point(start.form.center));
            let room = reach(from, &start.form, start.touch, start.speed, WATCHED);
            let mut alone = Rigid::new(&[ground()], vec![start], room);
            alone.settle(WATCHED);
            let end = em_sim::Process::state(&alone)[0];
            let turned = alone.pose(0, end) * at.inverse();
            ((end.0.x - from.x).hypot(end.0.z - from.z), Xf { o: V3::ZERO, ..turned })
        })
    }
}

/// What a body leans on: all of it but parts far softer than the rest, which
/// bend aside. A berry would else stand on its leaves as on legs.
fn firm(pieces: &[Piece]) -> Mesh {
    const GIVES: f32 = 0.6;
    let least = GIVES * mixed(pieces).speed;
    let mut mesh = Mesh::default();
    for p in pieces {
        let m = &p.shape.mesh;
        let holds = |t: usize| p.mats[(m.slot_of(t) as usize).min(p.mats.len() - 1)].stock.speed >= least;
        let mut m = m.part(holds);
        m.transform(&p.xf);
        mesh.append(&m);
    }
    mesh
}

/// Turn pieces into the frame of the first one, freed of its scale.
fn framed(pieces: &[Piece]) -> (Xf, Vec<Piece>) {
    let m = pieces[0].xf;
    let x = m.x.norm();
    let z = x.cross(m.y).norm();
    let frame = Xf { x, y: z.cross(x), z, o: m.o };
    let back = frame.inverse();
    (frame, pieces.iter().map(|p| Piece { xf: back * p.xf, ..p.clone() }).collect())
}

/// What a body made of several stuffs is like as a whole, by the size of the
/// boxes around its parts.
fn mixed(pieces: &[Piece]) -> Stock {
    let room = |p: &Piece| {
        let s = p.shape.bounds().transformed(&p.xf).size();
        (s.x * s.y * s.z).max(1e-9)
    };
    let all: f32 = pieces.iter().map(room).sum();
    let mean = |f: fn(&Stock) -> f32| pieces.iter().map(|p| room(p) * f(&p.mats[0].stock)).sum::<f32>() / all;
    Stock { density: mean(|s| s.density), speed: mean(|s| s.speed), ring: mean(|s| s.ring) }
}

/// Objects stand on y = 0, whether or not something is drawn there.
fn ground() -> Obstacle {
    Obstacle::still(Arc::new(Shape::new(shapes::plane(1e4, 1e4))), Xf::ID)
}

/// All loose bodies of a shot, and the vessels in which something happens.
pub(super) struct Cast {
    pub bake: Rc<RefCell<Bake<World>>>,
    /// Scene time at which the simulation begins, never after 0.
    pub begin: f32,
    pub actors: Vec<Actor>,
    basins: Vec<Basin>,
    /// What they can run into, and what that is made of.
    pub near: Vec<(Obstacle, Stock)>,
}

pub(super) struct Actor {
    pub tag: u64,
    /// When it appears, in scene time.
    pub from: f32,
    /// In the body's frame.
    pub pieces: Vec<Piece>,
}

impl Actor {
    /// Is it part of the scene from the beginning, or is it let fall?
    pub fn is_there(&self) -> bool {
        self.from == f32::NEG_INFINITY
    }
}

impl Cast {
    /// `stocks` says what each of the `obstacles` is made of. Something is
    /// poured into each of the `basins`; those a body may fall into are found
    /// here.
    pub fn new(orders: &[Order], obstacles: &[Obstacle], stocks: &[Stock], mut basins: Vec<Basin>, end: f32, bakes: &mut Bodies) -> Result<Option<Cast>> {
        let (mut actors, mut starts) = (vec![], vec![]);
        let loose = || orders.iter().filter_map(|o| match &o.task {
            Task::Body(b) if !b.pieces.is_empty() => Some((o, b)),
            _ => None,
        });
        let begin = loose().map(|(_, b)| b.free.after).chain(basins.iter().map(Basin::begins)).fold(0.0, f32::min);
        let mut key = begin.to_bits() as u64;
        let mut room = Aabb::EMPTY;
        for (o, b) in loose() {
            let (own, mut pieces, start) = bakes.start(b, &o.xf, b.free.after - begin);
            pieces.iter_mut().for_each(|p| p.id = hash::combine64(o.id, p.id));
            key = hash::combine64(key, own);
            let way = reach(start.at.point(start.form.center), &start.form, start.touch, start.speed, end - begin);
            if way.size().max_comp() > limits::FLIGHT {
                let [far, most] = [way.size().max_comp(), limits::FLIGHT].map(|cm| told(cm / 1e5));
                return err(b.at, format!("it flies up to {far} km, and it is followed for {most}: from lower, or with less push"));
            }
            room = room.union(&way);
            starts.push(start);
            actors.push(Actor { tag: o.tag, from: if b.hidden { b.free.after } else { f32::NEG_INFINITY }, pieces });
        }
        for b in orders.iter().filter_map(Basin::still) {
            if b.bounds().meets(&room) && basins.iter().all(|o| o.over != b.over) {
                basins.push(b);
            }
        }
        if actors.is_empty() && basins.is_empty() {
            return Ok(None);
        }
        basins.iter().try_for_each(|b| followed(b.at, begin, end))?;
        let around = |o: &(&Obstacle, &Stock)| o.0.moves() || o.0.shape.bounds().transformed(&o.0.path[0]).meets(&room);
        // Nothing moves before the scene begins.
        let early = (-begin * RATE).round() as usize;
        let rested = |o: &Obstacle| {
            let still = if o.moves() { early } else { 0 };
            Obstacle { path: [o.path[0]].into_iter().cycle().take(still).chain(o.path.iter().copied()).collect(), ..o.clone() }
        };
        let near: Vec<(Obstacle, Stock)> = obstacles.iter().zip(stocks).filter(around).map(|(o, s)| (rested(o), *s)).collect();
        for (o, _) in &near {
            key = hash::combine64(key, o.shape.key());
            key = o.path.iter().fold(key, keyed);
        }
        let (keys, pools): (Vec<u64>, Vec<_>) = basins.iter().map(|b| b.pool(begin, end)).unzip();
        key = keys.into_iter().fold(key, hash::combine64);
        let bake = bakes.worlds.entry(key).or_insert_with(|| {
            let bodies = (!starts.is_empty()).then(|| {
                let all: Vec<Obstacle> = near.iter().map(|o| o.0.clone()).chain([ground()]).collect();
                Rigid::new(&all, starts, room)
            });
            Rc::new(RefCell::new(Bake::new(World::new(bodies, pools))))
        });
        Ok(Some(Cast { bake: bake.clone(), begin, actors, basins, near }))
    }

    /// The pieces of every body present at `t`, each with the tag of its order.
    pub fn at(&self, t: f32) -> Vec<(u64, Piece)> {
        if self.actors.is_empty() {
            return vec![];
        }
        let mut bake = self.bake.borrow_mut();
        let (a, b, f) = bake.at(t - self.begin);
        let mix = |i: usize| (a.bodies[i].0.mix(b.bodies[i].0, f), a.bodies[i].1.mix(b.bodies[i].1, f));
        let states: Vec<_> = (0..self.actors.len()).map(mix).collect();
        let there = self.actors.iter().zip(states).enumerate().filter(|(_, (a, _))| t >= a.from);
        there.filter_map(|(i, (a, s))| Some((a, bake.process().bodies()?.pose(i, s))))
            .flat_map(|(a, m)| a.pieces.iter().map(move |p| (a.tag, Piece { xf: m * p.xf, ..p.clone() })))
            .collect()
    }

    /// Bodies that lie still from `t` to the end of the shot, for whatever comes
    /// upon them.
    pub fn resting(&self, t: f32, end: f32) -> Vec<Obstacle> {
        let [then, later] = [t, end].map(|t| self.at(t));
        let stays = |p: &&(u64, Piece)| {
            let same = later.iter().find(|q| q.1.id == p.1.id);
            same.is_some_and(|q| (q.1.xf.o - p.1.xf.o).len() + (q.1.xf.x - p.1.xf.x).len() + (q.1.xf.y - p.1.xf.y).len() < 0.03)
        };
        then.iter().filter(stays).map(|(_, p)| Obstacle { soaks: p.mats[0].soaks, ..Obstacle::still(p.shape.clone(), p.xf) }).collect()
    }

    /// Whether the liquid at rest that has this id is stirred.
    pub fn stirs(&self, id: u64) -> bool {
        self.basins.iter().any(|b| b.over == Some(id))
    }

    /// The liquids in the vessels from `t` on, while the shutter is open.
    pub fn liquids(&self, t: f32, open: f32) -> Vec<(u64, Piece)> {
        let t = t - self.begin;
        let mut bake = self.bake.borrow_mut();
        let drawn = |(k, b): (usize, &Basin)| b.pieces(World::exposed(&mut bake, k, t, t + open, b.opaque()));
        self.basins.iter().enumerate().flat_map(drawn).collect()
    }
}

/// Where a body may get to: it falls to the ground, bounces to any side, and
/// slides or rolls on for a while.
fn reach(p: V3, form: &Form, touch: Touch, speed: V3, end: f32) -> Aabb {
    let up = speed.y.max(0.0).powi(2) / (2.0 * GRAVITY);
    let fall = (2.0 * (p.y + up).max(0.0) / GRAVITY).sqrt();
    let (level, round) = (v3(speed.x, 0.0, speed.z), form.roundness());
    let (v, drag) = (level.len(), touch.friction + (touch.roll - touch.friction) * round);
    let on = v * fall + (v * end).min(1.5 * v * v / (2.0 * GRAVITY * drag));
    let there = p + level * (on / v.max(1e-3));
    let side = 0.5 * p.y.clamp(0.0, 60.0) + 8.0 * form.radius;
    let (lo, hi) = (p.min(there) - V3::splat(side), p.max(there) + V3::splat(side));
    Aabb::new(v3(lo.x, (-2.0 * form.radius).min(p.y - form.radius), lo.z), v3(hi.x, p.y + up + 2.0 * form.radius, hi.z))
}

impl Builder<'_> {
    /// Hand a finished object over to physics.
    pub(crate) fn let_go(&self, g: Group, free: Free, hidden: bool, at: Span) -> Group {
        let pieces = solid(&g);
        let mut sims = g.sims;
        sims.retain(|o| o.fill().is_none());
        let id = self.env.seed;
        sims.push(Order { tag: id, id, xf: Xf::ID, task: Task::Body(Rc::new(Loose { pieces, free, hidden, at: self.line(at) })) });
        Group { pieces: vec![], sims, ..g }
    }

    /// `drop 12 blueberry on bowl from 20`: things let go by hand over the
    /// place where they would be put, one straight down and several as they
    /// leave a hand.
    pub(crate) fn dropped(&mut self, c: &Cmd, at: Span, support: Option<&Rc<Solid>>, names: &Names) -> Result<Group> {
        const WORDS: &[&str] = &["count", "from", "over", "radius", "after", "push", "spin", "bounce"];
        let many = self.many(c, &[&WORDS[1..], &["gap"]].concat(), at, names)?;
        let mut asked = self.asked(&c.head, &Uses { settings: WORDS, posture: &["gap"], beside: true, high: true }, &many.own, at, support, names)?;
        single(&asked, &many)?;
        if self.is_authors() {
            asked.got.check("count", Measure::Share, None)?;
        }
        let n = self.counted(&c.head, asked.num("count")?.unwrap_or(1.0), limits::LOOSE, at)?;
        let (after, bounce) = (asked.num("after")?.unwrap_or(0.0), asked.num("bounce")?);
        // `drop red ball`: what is said before the thing goes for each.
        let parts = self.dressed(&c.head, &asked.got, |b| b.copies(&many, c, n, true, at))?;
        if parts.iter().any(|g| solid(g).is_empty()) {
            return match many.item {
                None if !self.errors.is_empty() => Ok(Group::default()),
                _ => err(at, many.nothing("fall")),
            };
        }
        self.aim(&mut asked, &parts, names, at)?;
        let free = Free { push: asked.vector("push")?, spin: asked.vector("spin")?, after, bounce };
        let leave = self.toss(&asked, free, &parts, names)?;
        let mut out = Group::default();
        for (i, (mut g, l)) in parts.into_iter().zip(leave).enumerate() {
            g.transform(&(l.pose * Xf::translate(-g.bounds().center())));
            out.repeat(&self.let_go(g, Free { push: l.speed, spin: l.spin, after: l.after, ..free }, true, at), i);
        }
        Ok(Group { set: true, ..out })
    }

    /// Find the place that `parts` are let go for: where the statement says, in
    /// the middle of a vessel, or else where there is room for them.
    fn aim(&mut self, asked: &mut Asked, parts: &[Group], names: &Names, at: Span) -> Result<()> {
        let mut place = asked.place();
        if parts.is_empty() || place.is_open() && (asked.is_from_a_place() || self.mouth(asked, parts).is_some()) {
            return Ok(());
        }
        let heap = laid_out(parts, asked.num("radius")?);
        place.put_down(&heap, 0);
        let heap = Solid::new(heap);
        let spot = self.settle(&heap, &place, asked.base.as_ref(), names, at)?;
        if self.depth == 1 {
            self.standing.push(Aabb::new(heap.bounds.lo + spot, heap.bounds.hi + spot));
        }
        asked.move_to(&heap.bounds, spot);
        Ok(())
    }

    /// What has a rim around the place where things are let go.
    fn vessel(&mut self, asked: &Asked) -> Option<Arc<Vessel>> {
        asked.base.as_ref().and_then(|b| self.cache.bakes.pools.vessel(b, asked.over(0.0), false))
    }

    /// Radius of the vessel that `parts` are let go over, if they are.
    fn mouth(&mut self, asked: &Asked, parts: &[Group]) -> Option<f32> {
        // What is held in by less than half of a thing is no vessel for it.
        let tall = parts.iter().map(|g| g.bounds().size().max_comp()).fold(0.0, f32::max);
        self.vessel(asked).filter(|v| v.deep > 0.5 * tall).map(|v| v.reach)
    }

    /// How each of `parts` leaves the hand. What the author says goes for all
    /// of them; the rest is what one would do with such things there.
    fn toss(&mut self, asked: &Asked, free: Free, parts: &[Group], names: &Names) -> Result<Vec<Leaving>> {
        let (radius, over) = (asked.num("radius")?, asked.num("over")?);
        let Free { push, spin, after, .. } = free;
        let mouth = self.mouth(asked, parts);
        // As high over a vessel as that is wide, or half of it would go beside.
        let high = mouth.map_or(HIGH, |r| (2.0 * r).min(HIGH));
        if parts.len() < 2 {
            let from = asked.from(asked.over(0.0))?.unwrap_or(asked.over(high));
            // Who throws it, or drops it where a rim holds it, does not mind.
            let stays = self.vessel(asked).is_none() && push == V3::ZERO && spin == V3::ZERO && !asked.is_from_a_place();
            let held = |g| if stays { self.held(g, free, from.y - asked.over(0.0).y, asked.at) } else { Xf::ID };
            return Ok(parts.iter().map(held).map(|h| Leaving { after, pose: Xf::translate(from) * h, speed: push, spin }).collect());
        }
        let forms: Vec<Arc<Form>> = parts.iter().map(|g| self.cache.bakes.bodies.form(&framed(&solid(g)).1).1).collect();
        let sizes: Vec<f32> = forms.iter().map(|f| 2.0 * f.radius).collect();
        let largest = sizes.iter().copied().fold(0.0, f32::max);
        let round = forms.iter().map(|f| f.roundness()).sum::<f32>() / forms.len() as f32;
        let hands = toss::handfuls(parts.len(), forms.iter().map(|f| f.volume).sum(), over);
        let wide = radius.unwrap_or(toss::opening(largest, parts.len().div_ceil(hands)));
        let goal = Goal { at: asked.over(0.0), mouth, room: asked.room() };
        let from = asked.from(goal.at)?.unwrap_or(goal.at + V3::Y * high);
        let fall = (2.0 * (from.y - goal.at.y).max(0.1) / GRAVITY).sqrt();
        let (fast, run) = goal.speed(largest, round, fall);
        let aside = v3(goal.at.x - from.x, 0.0, goal.at.z - from.z);
        let (lip, speed) = if push != V3::ZERO {
            (from, push)
        } else if aside.len() > 0.1 {
            // From a place of the author's own towards the goal.
            (from, aside / fall.max(0.1) * (aside.len() - run).max(0.3 * aside.len()) / aside.len())
        } else {
            let beside = names.values().filter(|n| !n.timed && !n.blends && asked.base.as_ref().is_none_or(|b| !Rc::ptr_eq(&n.solid, b)));
            let about: Vec<Aabb> = beside.map(|n| n.bounds()).filter(|b| b.lo.y < from.y && b.hi.y > goal.at.y + 0.5).collect();
            let (lip, way) = goal.lip(from.y - goal.at.y, fast, run, wide, &about);
            (lip, way * fast)
        };
        let toss = Toss { lip, wide, speed, spin, after, over };
        Ok(toss.leave(&sizes, hands, || self.env.draw()))
    }

    /// How to turn `g` before it is let go so `high` over where it is to stay.
    /// An apple dropped upright tips over and rolls on for a hand's breadth or
    /// two; as it lies then, it can be dropped and hardly moves.
    fn held(&mut self, g: &Group, free: Free, high: f32, at: Span) -> Xf {
        if self.cache.proof {
            return Xf::ID;
        }
        const TRIES: usize = 3;
        let (middle, size) = (g.bounds().center(), g.bounds().size());
        let near = (0.25 * size.x.max(size.z)).max(2.0);
        let (mut turned, mut best) = (Xf::ID, (f32::INFINITY, Xf::ID));
        for _ in 0..TRIES {
            let mut there = g.clone();
            there.transform(&(Xf::translate(V3::Y * high) * turned * Xf::translate(-middle)));
            let (far, rests) = self.cache.bakes.bodies.rest(&Loose { pieces: solid(&there), free, hidden: false, at });
            if far < best.0 {
                best = (far, turned);
            }
            if far < near {
                break;
            }
            turned = rests * turned;
        }
        best.1
    }

    /// Let `parts` fall into a heap on `base`, `spot` away from its middle and
    /// against whatever stands there already; what rolls off is left out.
    /// Without a base they fall on level ground around the origin.
    pub(crate) fn heap(&mut self, parts: &[Rc<Solid>], base: Option<&Rc<Solid>>, radius: Option<f32>, spot: (f32, f32), names: &Names) -> Vec<Option<Xf>> {
        if self.cache.proof {
            return vec![Some(Xf::ID); parts.len()];
        }
        let Some(size) = parts.iter().map(|p| p.bounds.size().max_comp()).reduce(f32::max) else { return vec![] };
        let b = base.map_or(Aabb::new(V3::ZERO, V3::ZERO), |b| b.bounds);
        let heaped = size * (parts.len() as f32).cbrt() * 0.5;
        let spread = radius.unwrap_or(base.map_or(heaped, |b| heaped.min(b.bounds.size().x.min(b.bounds.size().z) * 0.3)));
        let layer = (0.6 * ((spread + 0.5 * size) / (0.5 * size)).powi(2)).max(1.0) as usize;
        let middle = base.map_or(V3::ZERO, |b| b.middle() + v3(spot.0, 0.0, spot.1));
        // What stands around, as far as anything of the heap could roll.
        let wide = V3::splat(spread + 4.0 * size);
        let around = Aabb::new(middle - wide, middle + wide);
        let beside: Vec<&Named> = match base {
            Some(b) => names.values().filter(|n| !n.timed && !n.blends && !Rc::ptr_eq(&n.solid, b) && n.solid.bounds.meets(&around)).collect(),
            None => vec![],
        };
        let column = v3(spread, f32::INFINITY, spread);
        let column = Aabb::new(middle - column, middle + column);
        let high = beside.iter().map(|n| n.solid.bounds).filter(|o| o.meets(&column)).map(|o| o.hi.y).fold(b.hi.y, f32::max);
        let top = v3(middle.x, high + 0.6 * size, middle.z);
        // On level ground nothing holds a heap of fruit together, and yet nobody asks for
        // fruit that has rolled away.
        let touch = match base {
            Some(_) => Touch { bounce: 0.05, roll: 0.05, ..Touch::default() },
            None => Touch { bounce: 0.0, roll: 0.5, friction: 0.9 },
        };
        let mut starts = vec![];
        let mut frames = vec![];
        for (i, p) in parts.iter().enumerate() {
            // Loose layers above the spot, each turned against the last.
            let (k, l) = (i % layer, i / layer);
            let (d, a) = (spread * ((k as f32 + 0.5) / layer as f32).sqrt(), i as f32 * 2.399_963);
            let jitter = v3(self.env.draw() - 0.5, 0.0, self.env.draw() - 0.5) * (0.2 * size);
            let axis = v3(self.env.draw() - 0.5, self.env.draw() - 0.5, self.env.draw() - 0.5).norm();
            let at = Xf::translate(top + v3(d * a.cos(), 1.1 * size * l as f32, d * a.sin()) + jitter)
                * Xf::rotate(axis, self.env.draw() * 1.2)
                * Xf::translate(-p.bounds.center());
            let (frame, pieces) = framed(&solid(&p.group));
            let form = self.cache.bakes.bodies.form(&pieces).1;
            starts.push(Start { mass: form.volume * mixed(&pieces).density, form, at: at * frame, speed: V3::ZERO, spin: V3::ZERO, wait: 0.0, hidden: false, touch });
            frames.push(frame.inverse());
        }
        if self.busy.foreseen {
            // Where they would be let go.
            return starts.iter().zip(frames).map(|(s, frame)| Some(s.at * frame)).collect();
        }
        let margin = v3(wide.x, 0.0, wide.z);
        let high = top.y + size * (2.0 + 1.1 * (parts.len() / layer) as f32);
        let room = Aabb::new(v3(top.x, b.lo.y - size, top.z) - margin, v3(top.x, high, top.z) + margin);
        let obstacles: Vec<Obstacle> = match base {
            Some(b) => {
                let all = [&**b].into_iter().chain(beside.iter().map(|n| &*n.solid));
                all.flat_map(|s| s.group.solids()).map(|(p, xf)| Obstacle::still(p.shape.clone(), xf)).collect()
            }
            None => vec![ground()],
        };
        let mut heap = Rigid::new(&obstacles, starts, room);
        heap.settle(6.0);
        let end = em_sim::Process::state(&heap);
        let lowest = b.lo.y - 0.5 * size;
        end.into_iter()
            .enumerate()
            .map(|(i, s)| (s.0.y > lowest).then(|| heap.pose(i, s) * frames[i]))
            .collect()
    }
}

/// The pieces of `g`, with what it holds as if that were frozen.
pub(crate) fn solid(g: &Group) -> Vec<Piece> {
    g.pieces.iter().cloned().chain(g.sims.iter().filter_map(Order::still)).collect()
}

/// Refuse what can only be said of several things where one is dropped.
fn single(asked: &Asked, many: &Many) -> Result<()> {
    let said = |w: &str| asked.got.vals.contains_key(w);
    match many.own.iter().find(|a| matches!(&a.e, Expr::Name(w) if ["over", "radius"].contains(&w.as_str()) && said(w))) {
        Some(Arg { e, span }) if !said("count") => {
            let thing = many.item.as_ref().map_or("things", |i| &i.head);
            err(*span, format!("{e} spreads out several things, and this drops one: leave it out, or say how many, as in: drop 5 {thing}"))
        }
        _ => Ok(()),
    }
}

/// `parts` about as they will lie on level ground around the origin: side by
/// side, or all over the `radius` that they are dropped in.
fn laid_out(parts: &[Group], radius: Option<f32>) -> Group {
    // So many show how much room any number of them needs.
    const FEW: usize = 16;
    let some = &parts[..parts.len().min(FEW)];
    let largest = some.iter().map(|g| g.bounds().size()).map(|s| s.x.max(s.z)).fold(0.0, f32::max);
    let wide = match parts.len() {
        0 | 1 => 0.0,
        n => radius.unwrap_or(0.5 * largest * (n as f32 - 1.0).sqrt()),
    };
    let mut all = Group::default();
    for (i, g) in some.iter().enumerate() {
        let (foot, c) = (g.bounds().lo.y, g.bounds().center());
        let (r, a) = (wide * ((i as f32 + 0.5) / some.len() as f32).sqrt(), i as f32 * 2.399_963);
        let mut g = g.clone();
        g.transform(&Xf::translate(v3(r * a.cos() - c.x, -foot, r * a.sin() - c.z)));
        all.append(&g, i as u64);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::{Mat, MatRef};
    use crate::{Cache, Film};

    /// Where things are that carry the material `plastic`, at a frame.
    fn plastic(stage: &mut crate::Stage, frame: usize) -> Vec<V3> {
        made_of("plastic", stage, frame)
    }

    fn made_of(material: &str, stage: &mut crate::Stage, frame: usize) -> Vec<V3> {
        let s = stage.scene(frame).unwrap();
        let ours = s.items.iter().filter(|i| i.materials[0].name == material);
        ours.map(|i| i.shape.bounds().transformed(&i.xf[0]).center()).collect()
    }

    #[test]
    fn dropped_things_end_up_in_the_bowl_whichever_frame_is_asked_first() {
        let film = Film::compile("table\n  bowl\n  drop 9 ball .7 plastic on bowl from 14").unwrap();
        let mut a = film.stage(0, Cache::default()).unwrap();
        let mut b = film.stage(0, Cache::default()).unwrap();
        let end = plastic(&mut a, 60);
        assert_eq!(plastic(&mut b, 5), plastic(&mut a, 5));
        assert_eq!(plastic(&mut b, 60), end);
        assert_eq!(end.len(), 9);
        // A hand opens in its own time: at first few of them are out of it.
        assert!(plastic(&mut a, 1).len() < 5);
        assert!(end.iter().all(|p| p.x.hypot(p.z) < 6.0 && p.y > 74.5 && p.y < 79.0), "{end:?}");
    }

    #[test]
    fn a_shape_is_not_taken_for_one_that_lay_there_before_it() {
        let film = Film::compile("").unwrap();
        let mut cache = Cache::default();
        let mut b = Builder::new(film.library(), &mut cache);
        let mats: Arc<[Mat]> = [b.material(&MatRef::named("plastic"), Span::default()).unwrap()].into();
        // Each ball is let go before the next one is put into memory.
        let volumes: Vec<f32> = (1..20).map(|r| {
            let ball = shapes::sphere(r as f32, 16);
            let pieces = b.piece(Arc::new(Shape::new(ball)), mats.clone()).pieces;
            b.cache.bakes.bodies.form(&pieces).1.volume
        }).collect();
        assert!(volumes.is_sorted_by(|a, b| a < b), "{volumes:?}");
    }

    #[test]
    fn loose_things_wait_to_be_hit_and_piles_lie_still() {
        let src = "table\n  box 1,5,3 plastic at 0,0 loose\n  ball 1.5 steel at -12,0 push 90,0,0";
        let film = Film::compile(src).unwrap();
        let mut s = film.stage(0, Cache::default()).unwrap();
        assert!((plastic(&mut s, 1)[0] - V3::new(0.0, 76.5, 0.0)).len() < 0.05);
        assert!(plastic(&mut s, 40)[0].y < 75.0, "should have been knocked over");

        let film = Film::compile("table\n  plate\n    pile 12 ball .7 plastic").unwrap();
        let mut s = film.stage(0, Cache::default()).unwrap();
        let heap = plastic(&mut s, 0);
        assert!(heap.len() >= 9 && heap == plastic(&mut s, 30));
        for (i, a) in heap.iter().enumerate() {
            assert!(heap[..i].iter().all(|b| (*a - *b).len() > 1.36));
        }
    }

    #[test]
    fn a_thing_comes_to_rest_on_what_is_firm_of_it() {
        // A ball held half a centimetre up by three legs, with its middle
        // 1.3 cm over the table, or 0.7 if they give way.
        let toy = "def toy : plastic\n  ball 1 at 0,.5,0\n  for i 3\n    tube 0,1,0 1.4*cos(i*2.1),0,1.4*sin(i*2.1) radius .1";
        let rests = |legs: &str| {
            let src = format!("mat limp\n  stock = .8,.1,1\n{toy} {legs}\ntable\n  drop toy from 1 bounce .1");
            let film = Film::compile(&src).unwrap();
            plastic(&mut film.stage(0, Cache::default()).unwrap(), 60)[0].y - 74.0
        };
        let (firm, limp) = (rests("steel"), rests("limp"));
        assert!((limp - 0.7).abs() < 0.05 && (firm - 1.3).abs() < 0.05, "{limp} and {firm}");
    }

    /// Where a small box comes to rest that is let go by `line` near a large
    /// one in the middle of the table, from the top of the table.
    fn rest(line: &str) -> V3 {
        let film = Film::compile(&format!("table\n  b = box 8 steel at 0,0\n  drop box 2 plastic {line}")).unwrap();
        assert_eq!(film.proofread(), [], "{line}");
        plastic(&mut film.stage(0, Cache::default()).unwrap(), 72)[0] - V3::new(0.0, 74.0, 0.0)
    }

    #[test]
    fn a_dropped_thing_comes_to_rest_where_the_line_says() {
        let [left, right] = ["left b from 9", "right of b"].map(rest);
        assert!(left.x < -4.5 && left.z.abs() < 4.0 && left.y < 2.0, "{left:?}");
        assert!(right.x > 4.5 && right.z.abs() < 4.0 && right.y < 2.0, "{right:?}");
        let [behind, front] = ["behind b from 9", "in front of b from 9"].map(rest);
        assert!(behind.z < -4.5 && behind.x.abs() < 4.0 && behind.y < 2.0, "{behind:?}");
        assert!(front.z > 4.5 && front.x.abs() < 4.0 && front.y < 2.0, "{front:?}");
        let [on, at] = ["on b from 5", "at 12,9 from 5"].map(rest);
        assert!(on.x.abs().max(on.z.abs()) < 4.0 && on.y > 8.5, "{on:?}");
        assert!((at - V3::new(12.0, at.y, 9.0)).len() < 1.5 && at.y < 2.0, "{at:?}");
        // Beside it, and where nothing is said, wherever there is room.
        for p in ["beside b from 9", "from 9"].map(rest) {
            assert!(p.x.abs().max(p.z.abs()) > 4.5 && p.y < 2.0, "{p:?}");
        }
        let [first, second] = ["from 9", "from 9\n  drop box 2 steel from 9"].map(rest);
        assert!((first - second).len() < 0.1, "{first:?} and {second:?}");
    }

    #[test]
    fn what_rolls_easily_stays_where_it_is_dropped_too() {
        let lies = |thing: &str, skin: &str, other: &str| {
            let film = Film::compile(&format!("table\n  plate at 0,0\n{other}  drop {thing} beside plate from 20")).unwrap();
            made_of(skin, &mut film.stage(0, Cache::default()).unwrap(), 95)[0]
        };
        // Let go upright, these get 8 to 30 cm away.
        for (thing, skin) in [("apple #b22", "apple_skin"), ("tomato", "tomato_skin"), ("pear", "pear_skin")] {
            let p = lies(thing, skin, "");
            assert!(p.x > 14.0 && p.x < 24.0 && p.z.abs() < 4.0, "{thing} lies at {p:?}");
        }
        // Not on what stands there.
        let p = lies("apple", "apple_skin", "  mug right plate\n");
        assert!(p.x < -14.0 && p.y < 79.0, "{p:?}");
    }

    #[test]
    fn a_handful_goes_beside_things_and_into_the_middle_of_vessels() {
        let ends = |src: &str| plastic(&mut Film::compile(src).unwrap().stage(0, Cache::default()).unwrap(), 95);
        let beside = ends("table\n  plate at 0,0\n  drop 5 box 1.6 plastic beside plate from 12");
        assert!(beside.iter().filter(|p| p.x > 13.0).count() >= 4, "{beside:?}");
        // What is in there already is no reason to go to the side.
        let into = ends("table\n  bowl\n    ball 2 steel\n  drop 5 ball .7 plastic on bowl from 12");
        assert!(into.iter().all(|p| p.x.hypot(p.z) < 7.0 && p.y < 81.0), "{into:?}");
    }

    #[test]
    fn what_is_dropped_in_one_shot_moves_nothing_in_the_others() {
        let src = "table\n  mug\n  plate\n  book\n%shot 1s\nshot 1s\n  drop apple from 20\nshot 1s";
        let stands = |src: &str, shot: usize| -> Vec<(String, V3)> {
            let film = Film::compile(src).unwrap();
            let s = film.stage(shot, Cache::default()).unwrap().scene(0).unwrap();
            let kept = s.items.iter().filter(|i| !["apple_skin", "stalk"].contains(&i.materials[0].name.as_str()));
            kept.map(|i| (i.materials[0].name.clone(), i.xf[0].point(V3::ZERO))).collect()
        };
        let alone = stands(&src.replace('%', ""), 0);
        assert!(alone.len() > 3);
        for shot in [1, 2] {
            assert_eq!(stands(&src.replace('%', ""), shot), alone, "shot {shot}");
        }
        // Said for all shots it takes a place that is left, as anything new.
        assert_eq!(stands(&src.replace('%', "  drop apple from 20\n"), 0), alone);
    }

    #[test]
    fn what_a_drop_cannot_use_is_refused_and_what_is_said_before_the_thing_holds() {
        let told = |line: &str| {
            let faults = Film::compile(&format!("table\n  m = mug\n  {line}")).map_or_else(|e| e, |f| f.proofread());
            faults.first().map(|e| e.to_string()).unwrap_or_default()
        };
        assert!(told("drop turn 40 apple").contains("3:3 drop has no use for turn; it takes count from"), "{}", told("drop turn 40 apple"));
        assert!(told("drop apple under m").contains("not under it"));
        assert!(told("drop apple beside m from 20 over 1").contains("3:31 over spreads out several things, and this drops one"));
        assert!(told("drop apple radius 3").contains("as in: drop 5 apple"));
        assert!(told("drop apple at 3,90,0 from 20").contains("both say how high"));
        assert!(told("drop 3 steam").contains("nothing of steam that could fall"));
        assert!(told("drape cloth behind m").contains("not behind it"), "{}", told("drape cloth behind m"));
        assert!(told("steam gold on m").contains("takes a colour"), "{}", told("steam gold on m"));
        assert_eq!(told("drop plastic ball 1 from 9"), "");
        let film = Film::compile("table\n  drop 3 plastic ball 1 from 9").unwrap();
        assert_eq!(plastic(&mut film.stage(0, Cache::default()).unwrap(), 72).len(), 3);
        // A radius that the thing knows itself is its own.
        let film = Film::compile("table\n  drop ball plastic radius 2 from 9").unwrap();
        assert!((plastic(&mut film.stage(0, Cache::default()).unwrap(), 72)[0].y - 76.0).abs() < 0.1);
    }
}
