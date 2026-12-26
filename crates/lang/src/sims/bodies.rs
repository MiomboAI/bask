//! Rigid bodies: `loose` and `push` on any object, `drop`, and the heap that
//! `pile` finds. The vessels they may fall into are part of their simulation.

use super::pool::Basin;
use super::{keyed, Order, Task};
use crate::ast::{Cmd, Span};
use crate::build::{Builder, Named, Names};
use crate::error::Result;
use crate::group::{Group, Piece, Solid};
use em_base::{hash, v3, Aabb, Xf, V3};
use em_geo::{shapes, Mesh, Shape};
use em_scene::sound::Stock;
use em_sim::form::Form;
use em_sim::rigid::{Rigid, Start, Touch};
use em_sim::world::World;
use em_sim::{Bake, Obstacle, GRAVITY, RATE};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// A body free to move.
pub struct Loose {
    pub pieces: Vec<Piece>,
    pub free: Free,
    /// Not there before it is let go.
    pub hidden: bool,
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

impl Free {
    /// Hard things slide easily, and what rings gives back what it is dealt.
    fn touch(&self, stock: Stock) -> Touch {
        let friction = 0.2 + 0.3 / (1.0 + stock.speed);
        let bounce = 0.2 + 0.3 * stock.ring / (stock.ring + 25.0);
        Touch { friction, bounce: self.bounce.unwrap_or(bounce), ..Touch::default() }
    }
}

/// Forms of bodies and their finished simulations, by what went into them.
#[derive(Default)]
pub struct Bodies {
    forms: HashMap<u64, Arc<Form>>,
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
            keyed(hash::combine64(h, Arc::as_ptr(&p.shape) as u64), &m)
        });
        let form = self.forms.entry(key).or_insert_with(|| Arc::new(Form::new(&firm(pieces))));
        (key, form.clone())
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
    from: f32,
    /// In the body's frame.
    pub pieces: Vec<Piece>,
}

impl Cast {
    /// `stocks` says what each of the `obstacles` is made of. Something is
    /// poured into each of the `basins`; those a body may fall into are found
    /// here.
    pub fn new(orders: &[Order], obstacles: &[Obstacle], stocks: &[Stock], mut basins: Vec<Basin>, end: f32, bakes: &mut Bodies) -> Option<Cast> {
        let (mut actors, mut starts) = (vec![], vec![]);
        let loose = || orders.iter().filter_map(|o| match &o.task {
            Task::Body(b) if !b.pieces.is_empty() => Some((o, b)),
            _ => None,
        });
        let begin = loose().map(|(_, b)| b.free.after).chain(basins.iter().map(Basin::begins)).fold(0.0, f32::min);
        let mut key = begin.to_bits() as u64;
        let mut room = Aabb::EMPTY;
        for (o, b) in loose() {
            let (frame, mut pieces) = framed(&b.pieces);
            let (form_key, form) = bakes.form(&pieces);
            pieces.iter_mut().for_each(|p| p.id = hash::combine64(o.id, p.id));
            let at = o.xf * frame;
            let speed = o.xf.vector(b.free.push);
            let spin = o.xf.vector(b.free.spin) * std::f32::consts::TAU;
            let wait = b.free.after - begin;
            let stock = mixed(&pieces);
            let (touch, mass) = (b.free.touch(stock), form.volume * stock.density);
            key = keyed(hash::combine64(key, form_key), &at);
            for v in [speed.x, speed.y, speed.z, spin.x, spin.y, spin.z, wait, touch.friction, touch.bounce, mass] {
                key = hash::combine64(key, v.to_bits() as u64);
            }
            room = room.union(&reach(at.point(form.center), form.radius, speed, end - begin));
            starts.push(Start { form, mass, at, speed, spin, wait, hidden: b.hidden, touch });
            actors.push(Actor { tag: o.tag, from: if b.hidden { b.free.after } else { f32::NEG_INFINITY }, pieces });
        }
        for b in orders.iter().filter_map(Basin::still) {
            if b.bounds().meets(&room) && basins.iter().all(|o| o.over != b.over) {
                basins.push(b);
            }
        }
        if actors.is_empty() && basins.is_empty() {
            return None;
        }
        let around = |o: &(&Obstacle, &Stock)| o.0.moves() || o.0.shape.bounds().transformed(&o.0.path[0]).meets(&room);
        // Nothing moves before the scene begins.
        let early = (-begin * RATE).round() as usize;
        let rested = |o: &Obstacle| {
            let still = if o.moves() { early } else { 0 };
            Obstacle { path: [o.path[0]].into_iter().cycle().take(still).chain(o.path.iter().copied()).collect(), ..o.clone() }
        };
        let near: Vec<(Obstacle, Stock)> = obstacles.iter().zip(stocks).filter(around).map(|(o, s)| (rested(o), *s)).collect();
        for (o, _) in &near {
            key = hash::combine64(key, Arc::as_ptr(&o.shape) as u64);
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
        Some(Cast { bake: bake.clone(), begin, actors, basins, near })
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

/// Where a body may get to: it falls to the ground, and slides or rolls on
/// for a while.
fn reach(p: V3, r: f32, speed: V3, end: f32) -> Aabb {
    let fall = (2.0 * (p.y + speed.y.max(0.0).powi(2) / (2.0 * GRAVITY)).max(0.0) / GRAVITY).sqrt();
    let v = speed.x.hypot(speed.z);
    let away = v * fall + (v * end).min(v * v / 30.0) + 0.5 * p.y.max(0.0).min(60.0) + 8.0 * r;
    let up = speed.y.max(0.0).powi(2) / (2.0 * GRAVITY);
    let (lo, hi) = (v3(p.x - away, (-2.0 * r).min(p.y - r), p.z - away), v3(p.x + away, p.y + up + 2.0 * r, p.z + away));
    Aabb::new(lo, hi)
}

impl Builder<'_> {
    /// Hand a finished object over to physics.
    pub(crate) fn let_go(&self, g: Group, free: Free, hidden: bool) -> Group {
        let Group { mut pieces, mut sims, .. } = g;
        // What it holds goes along as if it were frozen.
        pieces.extend(sims.iter().filter_map(Order::still));
        sims.retain(|o| o.fill().is_none());
        let id = self.env.seed;
        sims.push(Order { tag: id, id, xf: Xf::ID, task: Task::Body(Rc::new(Loose { pieces, free, hidden })) });
        Group { pieces: vec![], sims, ..g }
    }

    /// `drop 12 blueberry on bowl from 20`: things that fall one after the
    /// other from a height above the middle of what they are dropped on.
    pub(crate) fn dropped(&mut self, c: &Cmd, at: Span, support: Option<&Rc<Solid>>, names: &Names) -> Result<Group> {
        const WORDS: &[&str] = &["from", "over", "radius", "after", "push", "spin", "bounce"];
        let many = self.many(c, WORDS, names);
        let words = [&["count"], WORDS].concat();
        let asked = self.asked(&c.head, &words, &many.own, at, support, names)?;
        let source = asked.from(asked.over(0.0))?.unwrap_or(asked.over(20.0));
        let n = asked.num("count")?.unwrap_or(1.0).clamp(0.0, 5000.0) as usize;
        let (radius, over) = (asked.num("radius")?, asked.num("over")?);
        let free = Free {
            push: asked.vector("push")?,
            spin: asked.vector("spin")?,
            after: asked.num("after")?.unwrap_or(0.0),
            bounce: asked.num("bounce")?,
        };
        let mut out = Group::default();
        let mut clock = free.after;
        for i in 0..n {
            let mut g = self.copy(&many, c, i, true, at)?;
            let size = g.bounds().size();
            let wide = radius.unwrap_or(if n > 1 { size.max_comp() * 0.8 } else { 0.0 });
            // Everyone tumbles a little; nobody lets go of things squarely.
            let mut draw = || self.env.draw();
            let (d, a) = (wide * draw().sqrt(), draw() * std::f32::consts::TAU);
            let axis = v3(draw() - 0.5, draw() - 0.5, draw() - 0.5).norm();
            let (turn, wobble) = (draw() * std::f32::consts::TAU, draw());
            let to = Xf::translate(source + v3(d * a.cos(), 0.0, d * a.sin()));
            let own = if n > 1 { Xf::rotate(axis, turn) } else { Xf::ID };
            g.transform(&(to * own * Xf::translate(-g.bounds().center())));
            let spin = free.spin + if n > 1 { axis * (wobble * 1.5) } else { V3::ZERO };
            let g = self.let_go(g, Free { after: clock, spin, ..free }, true);
            out.append(&g, i as u64);
            // The next one comes when this one is out of its way.
            let clear = (2.0 * size.max_comp() / GRAVITY).sqrt() * 0.7;
            clock += over.map_or(clear, |o| o / n as f32) * (0.5 + self.env.draw());
        }
        Ok(Group { set: true, ..out })
    }

    /// Let `parts` fall into a heap on `base`, `spot` away from its middle and
    /// against whatever stands there already; what rolls off is left out.
    /// Without a base they fall on level ground around the origin.
    pub(crate) fn heap(&mut self, parts: &[Rc<Solid>], base: Option<&Rc<Solid>>, radius: Option<f32>, spot: (f32, f32), names: &Names) -> Vec<Option<Xf>> {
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
            let (frame, pieces) = framed(&p.group.pieces);
            let form = self.cache.bakes.bodies.form(&pieces).1;
            let touch = Touch { bounce: 0.05, roll: 0.05, ..Touch::default() };
            starts.push(Start { mass: form.volume * mixed(&pieces).density, form, at: at * frame, speed: V3::ZERO, spin: V3::ZERO, wait: 0.0, hidden: false, touch });
            frames.push(frame.inverse());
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

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_base::V3;

    /// Where things are that carry the material `plastic`, at a frame.
    fn plastic(stage: &mut crate::Stage, frame: usize) -> Vec<V3> {
        let s = stage.scene(frame).unwrap();
        let ours = s.items.iter().filter(|i| i.materials[0].name == "plastic");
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
        assert!(plastic(&mut a, 0).len() == 1);
        assert!(end.iter().all(|p| p.x.hypot(p.z) < 6.0 && p.y > 74.5 && p.y < 79.0), "{end:?}");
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
            let src = format!("mat limp\n  stock = .8,.1,1\n{toy} {legs}\ntable\n  drop toy from 1");
            let film = Film::compile(&src).unwrap();
            plastic(&mut film.stage(0, Cache::default()).unwrap(), 60)[0].y - 74.0
        };
        let (firm, limp) = (rests("steel"), rests("limp"));
        assert!((limp - 0.7).abs() < 0.05 && (firm - 1.3).abs() < 0.05, "{limp} and {firm}");
    }
}
