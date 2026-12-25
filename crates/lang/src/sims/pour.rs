//! Liquid poured over things: `pour honey on pancakes`.

use super::{keyed, Order, Task};
use crate::args::{Got, Want};
use crate::ast::{Arg, Cmd, Span};
use crate::build::{Builder, Names};
use crate::error::{err, Result};
use crate::group::{Group, Piece, Solid};
use crate::material::Mat;
use em_base::{hash, v3, Aabb, Xf, V3};
use em_geo::{shapes, Mesh, Shape};
use em_sim::film::Liquid;
use em_sim::ground::Ground;
use em_sim::pour::Pour;
use em_sim::skin::{exposed, Skin};
use em_sim::stream::Spout;
use em_sim::{Bake, Obstacle, RATE};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// What a pouring statement asks for, in the coordinates of its group.
pub struct Jug {
    mats: Arc<[Mat]>,
    liquid: Liquid,
    /// Where the liquid leaves, and what it is meant to land on.
    pub from: V3,
    base: Aabb,
    /// cm^3 per second, from `after` on, for so many seconds.
    rate: f32,
    after: f32,
    lasts: f32,
}

/// Viscosity in Pa s of a material that says nothing about it: like paint.
const THICK: f32 = 2.0;

/// Liquid of a viscosity in Pa s. Thick liquids in a kitchen are sugar
/// solutions and pastes, which are heavier than water.
fn liquid(visc: f32) -> Liquid {
    let sugar = ((visc.max(1e-3) / 0.01).log10() / 3.0).clamp(0.0, 1.0);
    Liquid { density: 1.0 + 0.4 * sugar, viscosity: visc.max(1e-3) * 10.0, tension: 70.0 - 20.0 * sugar, grip: 0.6 }
}

/// Finished pours, by what went into them.
pub type Pours = HashMap<u64, Rc<RefCell<Baked>>>;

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
    baked: Rc<RefCell<Baked>>,
}

impl Poured {
    /// `path` is where the spout is at every tick from scene time 0 on.
    pub fn new(o: &Order, jug: &Jug, path: Vec<V3>, obstacles: &[Obstacle], end: f32, done: &mut Pours) -> Poured {
        // What starts before the scene does is under way when it begins.
        let begin = jug.after.min(0.0);
        let early = vec![path[0]; (-begin * RATE).round() as usize];
        let path: Vec<V3> = early.into_iter().chain(path).collect();
        let lasts = jug.lasts.min(end - jug.after).max(0.0);
        let room = room(&path, &jug.base.transformed(&o.xf), jug.rate * lasts);
        let near = obstacles.iter().map(|o| (&o.shape, o.path[0]));
        let near: Vec<(&Arc<Shape>, Xf)> = near.filter(|(s, x)| s.bounds().transformed(x).meets(&room)).collect();
        let l = jug.liquid;
        let numbers = [l.density, l.viscosity, l.tension, l.grip, jug.rate, jug.after - begin, lasts];
        let mut key = numbers.iter().fold(7, |h, v| hash::combine64(h, v.to_bits() as u64));
        for (s, x) in &near {
            key = keyed(hash::combine64(key, Arc::as_ptr(s) as u64), x);
        }
        key = path.iter().fold(key, |h, p| [p.x, p.y, p.z].iter().fold(h, |h, c| hash::combine64(h, c.to_bits() as u64)));
        let baked = done.entry(key).or_insert_with(|| {
            // Objects stand on y = 0, whether or not something is drawn there.
            let table = shapes::plane(1e4, 1e4);
            let parts: Vec<(&Mesh, Xf)> = near.iter().map(|(s, x)| (&s.mesh, *x)).chain([(&table, Xf::ID)]).collect();
            let ground = Arc::new(Ground::new(&parts, room, CELL, BRIDGED, DEEPEST));
            let from = jug.after - begin;
            let spout = Spout { path, rate: jug.rate, from, until: from + lasts };
            Rc::new(RefCell::new(Baked { bake: Bake::new(Pour::new(ground.clone(), l, spout)), skin: Skin::new(ground) }))
        });
        Poured { tag: o.tag, id: o.id, begin, mats: jug.mats.clone(), baked: baked.clone() }
    }

    /// The liquid from scene time `t` on, for as long as the shutter is open.
    pub fn at(&self, t: f32, open: f32) -> Vec<Piece> {
        let Baked { bake, skin } = &mut *self.baked.borrow_mut();
        let t = t - self.begin;
        let meshes = exposed(skin, bake, t, t + open);
        let there = meshes.into_iter().enumerate().filter(|(_, m)| !m.tri.is_empty());
        there.map(|(i, m)| Piece {
            shape: Arc::new(Shape::new(m)),
            xf: Xf::ID,
            mats: self.mats.clone(),
            id: hash::combine64(self.id, i as u64),
            light: None,
            no_shadow: false,
            off_camera: false,
        }).collect()
    }

    pub fn bounds(&self, t: f32) -> Aabb {
        let bake = &mut self.baked.borrow_mut().bake;
        let (state, ..) = bake.at(t - self.begin);
        let (n, mut b) = (state.depth.len(), Aabb::EMPTY);
        state.thread.iter().for_each(|k| b.grow(k.p));
        let film = &bake.process().film;
        film.reached[..n].iter().for_each(|&i| b.grow(film.ground.p[i as usize]));
        b
    }
}

/// Distance between the points a film is computed on, the width of gaps it
/// bridges, and the greatest depth expected, all in cm.
const CELL: f32 = 0.1;
const BRIDGED: f32 = 0.25;
const DEEPEST: f32 = 1.8;

/// Where `volume` leaving from `path` can get to on `base`.
fn room(path: &[V3], base: &Aabb, volume: f32) -> Aabb {
    let mut b = Aabb::EMPTY;
    path.iter().for_each(|&p| b.grow(p));
    let wide = 1.3 * (volume / (0.25 * std::f32::consts::PI)).sqrt() + 3.0;
    let low = (base.lo.y - 2.0).max(base.hi.y - 15.0);
    let high = (base.hi.y + 6.0).min(b.lo.y - 0.5).max(base.hi.y + 0.5);
    Aabb::new(v3(b.lo.x - wide, low, b.lo.z - wide), v3(b.hi.x + wide, high, b.hi.z + wide))
}

impl Builder<'_> {
    /// `pour honey on pancakes from 0,20,0 rate 8 after 1 for 4`: a stream
    /// that begins `from` above the middle of the top of what it lands on.
    pub(crate) fn poured(&mut self, c: &Cmd, at: Span, support: Option<&Rc<Solid>>, names: &Names) -> Result<Group> {
        const WORDS: &[&str] = &["from", "rate", "after", "for"];
        let want: Vec<_> = WORDS.iter().map(|n| (n.to_string(), Want::Value)).collect();
        // `pour cream` names the liquid; the rest are arguments like any.
        let args: &[Arg] = &c.args;
        let Got { vals, place, mat, edits, .. } = self.arguments(&c.head, &want, false, args, names)?;
        let Some(mat) = mat else { return err(at, "pour takes a liquid, as in: pour honey on pancakes") };
        let mat = self.material(&mat.edited(&edits), at)?;
        let num = |n: &str, d: f32| -> Result<f32> {
            match vals.get(n) {
                None => Ok(d),
                Some(v) => v.num().map_or_else(|| err(at, format!("{n} takes a number")), Ok),
            }
        };
        let base = match &place.relation {
            Some((_, Some(t))) => Some(names[t].solid.clone()),
            _ => support.cloned(),
        };
        let base = base.map_or(Aabb::new(V3::ZERO, V3::ZERO), |b| b.bounds);
        let shift = place.at.clone().unwrap_or_default();
        let shift = v3(shift.first().copied().unwrap_or(0.0), 0.0, shift.last().copied().unwrap_or(0.0));
        let up = match vals.get("from").map(|v| v.nums()) {
            None => v3(0.0, 14.0, 0.0),
            Some(Some(v)) if v.len() == 1 => v3(0.0, v[0], 0.0),
            Some(Some(v)) if v.len() == 3 => v3(v[0], v[1], v[2]),
            _ => return err(at, "from takes a height or x,y,z"),
        };
        let jug = Jug {
            liquid: liquid(mat.visc.unwrap_or(THICK)),
            mats: [mat].into(),
            from: v3(base.center().x, base.hi.y, base.center().z) + shift + up,
            base,
            rate: num("rate", 8.0)?.max(0.05),
            after: num("after", 0.0)?,
            lasts: num("for", f32::INFINITY)?.max(0.0),
        };
        let id = self.env.seed;
        let order = Order { tag: id, id, xf: Xf::ID, task: Task::Pour(Rc::new(jug)) };
        Ok(Group { sims: vec![order], set: true, ..Group::default() })
    }
}
