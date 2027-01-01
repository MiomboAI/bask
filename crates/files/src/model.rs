//! What goes into a file: bodies, what they are made of, and named parts that
//! say where they stand.

use crate::stuff::{material, plain, Stuff};
use em_base::{hash, par, Aabb, Xf, V3};
use em_body::{Body, Overlap};
use em_geo::{Mesh, Shape};
use em_scene::{Item, Material, Thing};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A volume that is too large by less than this share is as good as right.
pub(crate) const TOLD: f64 = 1e-3;

/// Lengths are centimetres, and y is up.
#[derive(Default)]
pub struct Model {
    /// What it is called, without spaces.
    pub name: String,
    /// Every part comes after the one it belongs to.
    pub parts: Vec<Part>,
    /// Each once, however many parts have it.
    pub bodies: Vec<Body>,
    pub stuffs: Vec<Stuff>,
}

pub struct Part {
    pub name: String,
    /// The part it belongs to or stands on. That one only holds others
    /// together: it has a place, but no body, no turn and no size.
    pub of: Option<usize>,
    /// From its own space to that of the model.
    pub xf: Xf,
    pub body: Option<usize>,
    /// What each of the runs of its body is made of.
    pub stuffs: Vec<usize>,
    /// Is it one of several pieces of the thing that it belongs to? Those go by what
    /// they are made of.
    pub piece: bool,
}

impl Model {
    /// `things` as they are `time` seconds into their shot.
    pub fn new(name: &str, things: &[Thing], time: f32) -> Model {
        let mut model = Model { name: worded(name), ..Model::default() };
        let mut made = Made::of(things, &mut model.bodies);
        let mut on: Vec<Vec<usize>> = vec![vec![]; things.len()];
        things.iter().enumerate().for_each(|(i, t)| t.on.into_iter().for_each(|k| on[k].push(i)));
        // Of what has no body only that is of use on which something stands.
        let mut seen = vec![false; things.len()];
        for i in (0..things.len()).filter(|&i| !things[i].items.is_empty()) {
            let mut up = Some(i);
            while let Some(k) = up.filter(|&k| !seen[k]) {
                seen[k] = true;
                up = things[k].on;
            }
        }
        // From the last to the first, since the last is taken up next.
        let mut next: Vec<(usize, Option<usize>)> = (0..things.len()).rev().filter(|&i| seen[i] && things[i].on.is_none()).map(|i| (i, None)).collect();
        while let Some((i, of)) = next.pop() {
            let thing = &things[i];
            let holds = thing.items.len() != 1 || on[i].iter().any(|&k| seen[k]);
            let within = if holds {
                model.parts.push(Part { name: thing.name.clone(), of, xf: Xf::translate(thing.origin), body: None, stuffs: vec![], piece: false });
                Some(model.parts.len() - 1)
            } else {
                of
            };
            // Several pieces of one thing go by what they are made of.
            let mut told = Numbered::default();
            for item in &thing.items {
                let body = made.bodies[&Arc::as_ptr(&item.shape)];
                let runs = &model.bodies[body].runs;
                let Some((slot, _)) = runs.first() else { continue };
                let name = if holds { told.number(plain(material(item, *slot))) } else { thing.name.clone() };
                let stuffs = runs.iter().map(|(slot, _)| made.stuff(item, *slot, time, &mut model.stuffs)).collect();
                model.parts.push(Part { name, of: within, xf: item.xf[0], body: Some(body), stuffs, piece: holds });
            }
            next.extend(on[i].iter().rev().filter(|&&k| seen[k]).map(|&k| (k, within)));
        }
        model
    }

    /// Parts that have a body, with it.
    pub fn placed(&self) -> impl Iterator<Item = (&Part, &Body)> {
        self.parts.iter().filter_map(|p| Some((p, &self.bodies[p.body?])))
    }

    /// Where a part is within the one it belongs to.
    pub fn local(&self, part: &Part) -> Xf {
        let from = part.of.map_or(V3::ZERO, |k| self.parts[k].xf.o);
        Xf { o: part.xf.o - from, ..part.xf }
    }

    pub fn triangles(&self) -> usize {
        self.placed().map(|(_, b)| b.tri.len()).sum()
    }

    pub fn bounds(&self) -> Aabb {
        let all: Vec<_> = self.placed().collect();
        let boxes = par::map(all.len(), |i| all[i].1.bounds(&all[i].0.xf));
        boxes.iter().fold(Aabb::EMPTY, |a, b| a.union(b))
    }

    /// Every thing by its name, with all pieces that have a body.
    pub fn things(&self) -> impl Iterator<Item = (&str, Vec<&Part>)> {
        self.parts.chunk_by(|a, b| a.piece && b.piece && a.of == b.of).filter_map(|thing| {
            let name = &thing[0].of.filter(|_| thing[0].piece).map_or(&thing[0], |k| &self.parts[k]).name;
            let pieces: Vec<&Part> = thing.iter().filter(|p| p.body.is_some()).collect();
            (!pieces.is_empty()).then_some((name.as_str(), pieces))
        })
    }

    /// The bodies of the pieces of each, and how large each of these is there. Another of
    /// the same is no news.
    fn made(&self) -> impl Iterator<Item = (&str, Vec<(usize, f64)>)> {
        let mut seen = HashSet::new();
        self.things().filter_map(move |(name, pieces)| {
            let all: Vec<(usize, f64)> = pieces.iter().filter_map(|p| Some((p.body?, p.xf.det().abs() as f64))).collect();
            seen.insert(all.iter().map(|b| b.0).collect::<Vec<_>>()).then_some((name, all))
        })
    }

    /// The things that are not closed, by name: they have no inside.
    pub fn open(&self) -> Vec<&str> {
        self.made().filter(|(_, bodies)| bodies.iter().any(|(k, _)| !self.bodies[*k].is_solid())).map(|t| t.0).collect()
    }

    /// The things whose volumes come out too large, by name and the worst first: they
    /// have solids that stand in each other, or that go through themselves.
    pub fn overlaps(&self) -> Vec<(&str, Overlap)> {
        let found = par::map(self.bodies.len(), |k| Overlap::of(&self.bodies[k]).unwrap_or_default());
        let sum = |bodies: Vec<(usize, f64)>| {
            bodies.into_iter().fold(Overlap::default(), |sum, (k, size)| Overlap { solids: sum.solids + found[k].solids, filled: sum.filled + size * found[k].filled, more: sum.more + size * found[k].more })
        };
        let mut all: Vec<(&str, Overlap)> = self.made().map(|(name, bodies)| (name, sum(bodies))).filter(|(_, o)| o.more > TOLD * o.filled).collect();
        all.sort_by(|a, b| (b.1.more / b.1.filled).total_cmp(&(a.1.more / a.1.filled)));
        all
    }

    /// The same somewhere else.
    pub fn moved(mut self, by: V3) -> Model {
        self.parts.iter_mut().for_each(|p| p.xf.o += by);
        self
    }
}

/// Which bodies and stuffs have been made, by what they were made from.
struct Made {
    bodies: HashMap<*const Shape, usize>,
    stuffs: HashMap<*const Material, usize>,
    names: Numbered,
}

impl Made {
    /// Make the bodies of all `things`, one of each.
    fn of(things: &[Thing], bodies: &mut Vec<Body>) -> Made {
        let mut known: HashMap<u64, Vec<usize>> = HashMap::new();
        let mut shapes: Vec<&Arc<Shape>> = vec![];
        let mut at = HashMap::new();
        for shape in things.iter().flat_map(|t| &t.items).map(|i| &i.shape) {
            at.entry(Arc::as_ptr(shape)).or_insert_with(|| {
                // The same may have been made twice.
                let alike = known.entry(key(&shape.mesh)).or_default();
                let k = alike.iter().copied().find(|&k| same(&shapes[k].mesh, &shape.mesh)).unwrap_or(shapes.len());
                if k == shapes.len() {
                    shapes.push(shape);
                    alike.push(k);
                }
                k
            });
        }
        *bodies = par::map(shapes.len(), |k| Body::new(&shapes[k].mesh));
        Made { bodies: at, stuffs: HashMap::new(), names: Numbered::default() }
    }

    fn stuff(&mut self, item: &Item, slot: usize, time: f32, all: &mut Vec<Stuff>) -> usize {
        *self.stuffs.entry(Arc::as_ptr(material(item, slot))).or_insert_with(|| {
            let new = Stuff::of(item, slot, time);
            let like = |s: &Stuff| Stuff { name: new.name.clone(), ..s.clone() } == new;
            let known = |s: &Stuff| s.name == new.name || s.name.strip_prefix(&new.name).is_some_and(|r| r.starts_with(' '));
            all.iter().position(|s| known(s) && like(s)).unwrap_or_else(|| {
                all.push(Stuff { name: self.names.number(&new.name), ..new });
                all.len() - 1
            })
        })
    }
}

/// Names that have been given: the second `glass` is `glass 2`.
#[derive(Default)]
struct Numbered(HashMap<String, usize>);

impl Numbered {
    fn number(&mut self, name: &str) -> String {
        let count = self.0.entry(name.into()).or_default();
        *count += 1;
        if *count == 1 { name.into() } else { format!("{name} {count}") }
    }
}

/// What a mesh is told by.
fn key(m: &Mesh) -> u64 {
    let corners = m.p.iter().flat_map(|p| [p.x, p.y, p.z]).fold(m.p.len() as u64, |k, c| (k.rotate_left(5) ^ c.to_bits() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    hash::combine64(corners, m.tri.len() as u64)
}

fn same(a: &Mesh, b: &Mesh) -> bool {
    a.p == b.p && a.tri == b.tri && a.n == b.n && a.slot == b.slot
}

/// A name as one word of plain letters, which every program can take.
fn worded(name: &str) -> String {
    let plain: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    if plain.is_empty() { "model".into() } else { plain }
}
