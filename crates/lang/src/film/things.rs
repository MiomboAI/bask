//! What stands there at one moment, thing by thing, for whoever takes it out of
//! the film instead of filming it.

use super::{checked, is_sky, lay_out, Fallible, Stage};
use crate::build::GROUP;
use crate::group::{Group, Piece, Solid};
use crate::listed::{gathered, numbered, Listed};
use crate::scenery::Surroundings;
use crate::traces;
use crate::vista::{stir, Conditions, Wish};
use em_base::{Aabb, Xf, V3};
use em_field::Graph;
use em_geo::Shape;
use em_scene::{Env, Item, Light, Material, Scene, Slot, Thing};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// Land and water have no end: they reach farther than this, cm.
const ENDLESS: f32 = 1e6;

pub struct There {
    /// What the film makes. Copies made by one line are things of their own,
    /// after all others.
    things: Vec<Thing>,
    /// How the first of these are called.
    known: Vec<Known>,
    /// What has no name, that nearest to the camera first: what was sown, and
    /// what falls through the air.
    others: Vec<Item>,
    /// The place around it.
    pub place: Option<Thing>,
    /// What there is besides that has no body or no end.
    pub besides: Vec<&'static str>,
}

struct Known {
    listed: Listed,
    /// Where its axis is, or else its middle.
    middle: V3,
}

impl Known {
    /// Is it nothing but what is in it?
    fn is_group(&self) -> bool {
        *self.listed.it.kind == *GROUP
    }
}

impl There {
    /// Everything but the place. Of what has no name only so much that all of
    /// it has no more than `most` triangles, and how many pieces are left out.
    pub fn all(self, most: usize) -> (Vec<Thing>, usize) {
        let mut things = self.things;
        let mut count: usize = things.iter().flat_map(|t| &t.items).map(|i| i.shape.mesh.tri.len()).sum();
        let fits = |i: &&Item| {
            count += i.shape.mesh.tri.len();
            count <= most
        };
        let near = self.others.iter().take_while(fits).count();
        let left = self.others.len() - near;
        // It goes by what it is made of.
        let mut made: Vec<Thing> = vec![];
        for item in self.others.into_iter().take(near) {
            let name = item.materials[0].name.trim_start_matches('_');
            let k = made.iter().position(|t| t.name == name).unwrap_or_else(|| {
                made.push(Thing { name: name.into(), on: None, origin: V3::ZERO, items: vec![] });
                made.len() - 1
            });
            made[k].items.push(item);
        }
        things.extend(made);
        (things, left)
    }

    /// What is called `name` by itself, one thing or all copies of one, without
    /// what stands on it; and where its axis is, or else its middle.
    pub fn only(&self, name: &str) -> Option<(Vec<Thing>, V3)> {
        let one = self.known.iter().position(|k| k.listed.name == name);
        let heap = || (0..self.known.len()).filter(|&k| name.strip_prefix(&*self.known[k].listed.it.name).is_some_and(|n| n.starts_with(" x")));
        let own: Vec<usize> = one.map_or_else(|| heap().collect(), |k| vec![k]);
        if own.is_empty() {
            return self.place.clone().filter(|p| p.name == name).map(|p| (vec![p], V3::ZERO));
        }
        // A copy is where the thing is that it is one of. All that is in a group
        // is part of it.
        let belongs = |k: &usize| {
            let mut k = if *k < self.known.len() { Some(*k) } else { self.things[*k].on };
            let first = k;
            while let Some(at) = k {
                if own.contains(&at) && (k == first || self.known[at].is_group()) {
                    return true;
                }
                k = self.things[at].on;
            }
            false
        };
        let all: Vec<usize> = (0..self.things.len()).filter(belongs).collect();
        let things = all.iter().map(|&k| Thing { on: self.things[k].on.and_then(|o| all.binary_search(&o).ok()), ..self.things[k].clone() });
        let middles = own.iter().fold(Aabb::EMPTY, |mut b, &k| {
            b.grow(self.known[k].middle);
            b
        });
        Some((things.collect(), middles.center()))
    }

    /// The names that `only` knows, as the author is told them.
    pub fn names(&self) -> Vec<String> {
        let has = |k: usize| self.only(&self.known[k].listed.name).is_some_and(|(all, _)| all.iter().any(|t| !t.items.is_empty()));
        let there: Vec<Listed> = (0..self.known.len()).filter(|&k| has(k) && *self.known[k].listed.it.name != *GROUP).map(|k| self.known[k].listed.clone()).collect();
        gathered(&there).into_iter().map(|l| l.name).chain(self.place.iter().map(|p| p.name.clone())).collect()
    }
}

impl Stage<'_> {
    /// Everything as it is `t` seconds into the shot.
    pub fn things(&mut self, t: f32) -> Fallible<There> {
        let now = self.film.shots[self.shot].start + t;
        let (mut b, mut m) = lay_out(self.film, self.shot, &mut self.cache, now);
        // Liquids are only there while the shutter is open, be it for no time
        // at all.
        self.physics.perform(now, Some(0.0), &mut m.all, &mut m.names);
        traces::wiped(&mut m.all);
        let made = m.all.pieces.len();
        let any = |wish: fn(&Wish) -> bool| m.all.vistas.iter().any(|v| wish(&v.wish));
        let (land, sea) = (any(|w| matches!(w, Wish::Land(_))), any(|w| matches!(w, Wish::Sea(_))));
        let grown = b.wind(&m.air).and_then(|wind| b.grow(&mut m.all, &Conditions { view: &self.viewpoint, wind, exposure: Some(0.0), names: &m.names }));
        grown.unwrap_or_else(|e| b.errors.push(e));
        checked(&mut b)?;

        let flames = m.all.volumes.iter().any(|v| v.emit != V3::ZERO);
        let vapour = m.all.volumes.iter().any(|v| v.emit == V3::ZERO) || m.air.iter().any(|a| a.0.head == "haze");
        let sky = self.place.is_none() && m.air.iter().any(|a| is_sky(&a.0));
        let besides = [(land, "the ground"), (sea, "the sea"), (!m.lights.is_empty(), "the lights"), (flames, "flames"), (vapour, "vapour"), (sky, "the sky")];

        let mut items = bodies(m.all);
        // The wind makes other shapes of them, by which nobody knows them.
        let still = items[..made].to_vec();
        if let Some(wind) = &self.breeze {
            stir(&mut items, wind, &self.viewpoint, [now; 2]);
        }
        let mut others = items.split_off(made);
        others.retain(|i| i.shape.bounds().size().max_comp() < ENDLESS);

        let listed = numbered(&m.names);
        let solids: Vec<Rc<Solid>> = listed.iter().map(|l| self.solid(l, now)).collect();
        let (mut things, owners) = tree(&listed, &solids);
        for (known, item) in still.iter().zip(items) {
            match owners.find(&known.shape, &known.xf[0]) {
                Some(k) => things[k].items.push(item),
                None => others.push(item),
            }
        }
        for (i, (l, s)) in listed.iter().zip(&solids).enumerate() {
            let copies = copies(&mut things[i].items, s.group.copies);
            things.extend(copies.into_iter().enumerate().map(|(k, items)| {
                let name = if k == 0 { l.it.kind.to_string() } else { format!("{} {}", l.it.kind, k + 1) };
                Thing { name, on: Some(i), origin: items[0].xf[0].o, items }
            }));
        }
        // A place that is no number, as 1/0, is nowhere.
        others.retain(|i| !i.off_camera && i.xf[0].is_finite());
        things.iter_mut().for_each(|t| t.items.retain(|i| !i.off_camera));
        let far = |i: &Item| self.viewpoint.distance(i.xf[0].o);
        others.sort_by(|a, b| far(a).total_cmp(&far(b)));

        Ok(There {
            known: listed.into_iter().zip(solids).map(|(listed, s)| Known { listed, middle: s.middle() }).collect(),
            things,
            others,
            place: self.place.as_ref().map(|p| Thing { name: p.name.clone(), on: None, origin: V3::ZERO, items: all_of(p) }).filter(|p| !p.items.is_empty()),
            besides: besides.into_iter().filter(|b| b.0).map(|b| b.1).collect(),
        })
    }

    /// A thing where it is at scene time `now`. The name of what falls stands
    /// for the place where it lands.
    fn solid(&self, l: &Listed, now: f32) -> Rc<Solid> {
        let falls = self.acts().iter().find(|a| l.it.solid.group.set && a.falls() && a.thing.name == l.name);
        falls.map_or_else(|| l.it.solid.clone(), |a| self.physics.fallen(a, now))
    }
}

/// The things of these names, still without their items, each on what it stands
/// on or is in; and whose the pieces of their `solids` are.
fn tree(listed: &[Listed], solids: &[Rc<Solid>]) -> (Vec<Thing>, Places) {
    let mut owners = Places::default();
    let mut things: Vec<Thing> = vec![];
    // Those that stand on nothing as yet, and a piece of each. What a thing holds
    // was made before it, and what it is in after it.
    let mut free: Vec<(usize, &Piece)> = vec![];
    for (i, (l, solid)) in listed.iter().zip(solids).enumerate() {
        if *l.it.kind == *GROUP || !Rc::ptr_eq(&l.it.solid, &l.it.whole) {
            let mut held = Places::default();
            l.it.whole.group.pieces.iter().for_each(|p| held.enter(p, i));
            while let Some((k, _)) = free.pop_if(|(_, p)| held.find(&p.shape, &p.xf).is_some()) {
                things[k].on = Some(i);
            }
        }
        solid.group.pieces.iter().for_each(|p| owners.enter(p, i));
        free.extend(solid.group.pieces.first().map(|p| (i, p)));
        things.push(Thing { name: l.name.clone(), on: None, origin: solid.origin, items: vec![] });
    }
    (things, owners)
}

/// Pieces by their shapes and where they are, to the centimetre, and whose they
/// are. The same piece may have been moved in one step here and in two there: its
/// last digits differ.
#[derive(Default)]
struct Places(HashMap<(*const Shape, [i32; 3]), Vec<(Xf, usize)>>);

impl Places {
    /// Let `p` be one of thing `i`, unless it is another's or nowhere.
    fn enter(&mut self, p: &Piece, i: usize) {
        if p.xf.is_finite() && self.find(&p.shape, &p.xf).is_none() {
            self.0.entry((Arc::as_ptr(&p.shape), p.xf.o.map(f32::floor).to_array().map(|c| c as i32))).or_default().push((p.xf, i));
        }
    }

    fn find(&self, shape: &Arc<Shape>, xf: &Xf) -> Option<usize> {
        if !xf.is_finite() {
            return None;
        }
        let slack = 1e-4 + 1e-6 * xf.o.len();
        let cell = |k: usize, by: f32| (xf.o[k] + by).floor() as i32;
        let along = |k: usize| cell(k, -slack)..=cell(k, slack);
        let near = |a: &Xf| (a.o - xf.o).len() <= slack && [(a.x, xf.x), (a.y, xf.y), (a.z, xf.z)].iter().all(|(a, b)| (*a - *b).len() <= 1e-3 * b.len());
        let look = |x, y, z| self.0.get(&(Arc::as_ptr(shape), [x, y, z]))?.iter().find(|p| near(&p.0)).map(|p| p.1);
        along(0).flat_map(|x| along(1).flat_map(move |y| along(2).map(move |z| (x, y, z)))).find_map(|(x, y, z)| look(x, y, z))
    }
}

/// Take `items` apart into so many copies of one thing, if that is what they are.
fn copies(items: &mut Vec<Item>, count: usize) -> Vec<Vec<Item>> {
    let each = items.len() / count.max(1);
    let alike = |i: usize| items[i].materials[0].name == items[i - each].materials[0].name;
    if count < 2 || each == 0 || each * count != items.len() || !(each..items.len()).all(alike) {
        return vec![];
    }
    let mut all = std::mem::take(items).into_iter();
    (0..count).map(|_| all.by_ref().take(each).collect()).collect()
}

/// All of a place, also what has become a picture and the walls that are taken
/// out for the camera. Lamps that nobody is meant to see are none of it.
fn all_of(place: &Surroundings) -> Vec<Item> {
    let mut near = place.near.clone();
    near.pieces.iter_mut().for_each(|p| p.off_camera &= p.light.is_some());
    let far = match &place.env {
        Env::Backdrop(b) => shining(b.scene.items.clone(), &b.scene.lights),
        _ => vec![],
    };
    let mut all = bodies(near);
    all.extend(far);
    all.retain(|i| !i.off_camera && i.shape.bounds().size().max_comp() < ENDLESS);
    all
}

fn bodies(g: Group) -> Vec<Item> {
    let Scene { items, lights, .. } = g.into_scene(Scene::default());
    shining(items, &lights)
}

/// Make the bodies of lamps out of something that shines as they do. What they
/// were made of does not show.
fn shining(mut items: Vec<Item>, lights: &[Light]) -> Vec<Item> {
    for i in &mut items {
        let Some(l) = i.light.take() else { continue };
        let mut g = Graph::default();
        let glow = lights[l as usize].emit.to_array().map(|c| g.k(c));
        let made = Material { name: "light".into(), program: g.compile(&glow), slots: vec![Slot::EmitR, Slot::EmitG, Slot::EmitB], ..Material::default() };
        i.materials = vec![Arc::new(made)];
    }
    items
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_scene::Thing;

    use super::There;

    fn there(film: &str, t: f32) -> There {
        let film = Film::compile(film).unwrap_or_else(|e| panic!("{film}: {e:?}"));
        let mut stage = film.stage(0, Cache::default()).unwrap();
        stage.things(t).unwrap_or_else(|e| panic!("{e:?}"))
    }

    /// `name < what it is on: how many items`.
    fn told(things: &[Thing]) -> Vec<String> {
        things.iter().map(|t| format!("{}{}: {}", t.name, t.on.map_or(String::new(), |k| format!(" < {}", things[k].name)), t.items.len())).collect()
    }

    fn height(t: &Thing) -> f32 {
        t.items.iter().map(|i| i.xf[0].o.y).fold(f32::INFINITY, f32::min)
    }

    #[test]
    fn everything_has_its_name_and_what_it_stands_on() {
        let film = "void\ntable walnut clean\n  mug with coffee\n  plate\n    row 2 blueberry\nball 3 at 90,0\nshot 1s";
        let (things, left) = there(film, 0.5).all(usize::MAX);
        assert_eq!(told(&things), ["mug < table: 2", "row of blueberry < plate: 0", "plate < table: 1", "table: 1", "ball: 1", "blueberry < row of blueberry: 1", "blueberry 2 < row of blueberry: 1"]);
        assert_eq!(left, 0);
        assert!((things[0].origin.y - 74.0).abs() < 0.01 && (height(&things[0]) - 74.0).abs() < 0.01, "{:?} and {}", things[0].origin, height(&things[0]));
    }

    #[test]
    fn one_thing_is_had_by_the_name_that_the_check_has_for_it() {
        let film = "void\ntable walnut clean\n  mug at 20,5\n  mug at -20,5\nfor i 6\n  ball 2 at i*9+90,0\nshot 1s";
        let there = there(film, 0.0);
        assert_eq!(there.names(), ["mug", "mug 2", "table", "ball x6"]);
        let only = |name: &str| there.only(name).map(|(things, middle)| (told(&things), middle.map(f32::round).to_array()));
        assert_eq!(only("mug 2"), Some((vec!["mug 2: 1".into()], [-20.0, 74.0, 5.0])));
        assert_eq!(only("table").unwrap().0, ["table: 1"], "without what stands on it");
        assert_eq!(only("ball x6").unwrap().0.len(), 6);
        assert_eq!(only("ball 3").unwrap().0, ["ball 3: 1"]);
        assert_eq!((only("cup"), only("void")), (None, None));
    }

    /// Of a group all that is in it, but of a thing only itself.
    #[test]
    fn a_group_is_had_with_all_that_is_in_it() {
        let film = "void\npair = group\n  mug at 0,0\n  row 2 nut at 20,0\nshot 1s";
        let there = there(film, 0.0);
        let (things, _) = there.only("mug").unwrap();
        assert_eq!(told(&things).len(), 1);
        assert_eq!(told(&there.only("row of nut").unwrap().0), ["row of nut: 0", "nut < row of nut: 1", "nut 2 < row of nut: 1"]);
    }

    #[test]
    fn what_has_no_body_is_told_and_the_place_is_kept_apart() {
        let there = there("kitchen\nmug\nsteam on mug\ncandle\nshot 1s", 0.0);
        assert_eq!(there.besides, ["flames", "vapour"]);
        assert!(there.place.as_ref().is_some_and(|p| p.name == "kitchen" && p.items.len() > 20));
        assert!(there.names().ends_with(&["kitchen".into()]));
        assert_eq!(told(&there.all(usize::MAX).0).iter().filter(|t| !t.ends_with(": 0")).count(), 2);
    }

    #[test]
    fn what_falls_is_where_it_is_then() {
        let film = "void\ntable oak clean\n  drop 2 lemon over .1 from 30\nshot 2s";
        let at = |t: f32| there(film, t).all(usize::MAX).0.iter().filter(|t| t.name.starts_with("lemon")).map(height).collect::<Vec<_>>();
        let (falling, lying) = (at(0.15), at(1.9));
        assert!(falling.len() == 2 && falling.iter().any(|y| *y > 85.0), "{falling:?}");
        assert!(lying.iter().all(|y| (74.0..82.0).contains(y)), "{lying:?}");
    }

    /// The camera does not see it either.
    #[test]
    fn what_stands_nowhere_is_not_there() {
        let film = "void\nball 2\nball 3 at 0/0\ncyl 1,9 at 1/0\nbox 2 turn 0/0\nfor i 3\n  ball 1 at 9/i\nshot 1s";
        let (things, _) = there(film, 0.0).all(usize::MAX);
        assert_eq!(things.iter().map(|t| t.items.len()).sum::<usize>(), 3, "{:?}", told(&things));
    }

    /// Blades are as far as there is room, the nearest first.
    #[test]
    fn what_is_sown_ends_at_a_limit() {
        let film = "ground grass\nball 3\nshot 1s";
        let (few, left) = there(film, 0.0).all(300_000);
        let count: usize = few.iter().flat_map(|t| &t.items).map(|i| i.shape.mesh.tri.len()).sum();
        assert!(left > 100 && count <= 300_000 && few.len() > 1, "{left} are left out of {count}");
        assert_eq!(there(film, 0.0).besides, ["the ground", "the sky"]);
    }

    #[test]
    fn lamps_shine_and_what_the_camera_does_not_see_is_not_there() {
        let (things, _) = there("void\nbulb 3 lumens 800\nlight left\nshot 1s", 0.0).all(usize::MAX);
        assert_eq!(told(&things), ["bulb: 1"]);
        let m = &things[0].items[0].materials[0];
        assert!(m.name == "light" && m.emits());
    }
}
