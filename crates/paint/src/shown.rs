//! What of a scene is in a picture, and how it looks.

use crate::cut::cut;
use crate::tones::{down, look, places, Look, Place};
use crate::view::{Plate, View};
use em_base::{v3, Aabb, LANES, V3};
use em_geo::{Few, Mesh};
use em_scene::{Env, Item, Scene};
use std::cell::LazyCell;
use std::collections::HashMap;
use std::sync::Arc;

/// How deep things that one sees through can lie in one another so that each of them shows: a glass, the water in it, and ice in
/// that.
const DEEP: usize = 3;
/// Whether something lies in another one is only asked of so many of the largest.
const LARGEST: usize = 16;

/// Something in the picture.
pub struct Shown<'a> {
    pub item: &'a Item,
    /// How each of its materials looks.
    pub looks: Vec<Look>,
    /// Whether one can see both sides of its surface.
    pub both: bool,
    /// If a part of it was taken away: what is left of its surface, and what fills it there if it is the surface of a body.
    pub cut: Option<(Mesh, Mesh)>,
    /// In how many others that one sees through it lies.
    deep: usize,
}

impl Shown<'_> {
    pub fn surface(&self) -> &Mesh {
        self.cut.as_ref().map_or(&self.item.shape.mesh, |c| &c.0)
    }

    /// Which of its materials a triangle of `mesh` has.
    pub fn slot(&self, mesh: &Mesh, t: usize) -> usize {
        (mesh.slot_of(t) as usize).min(self.looks.len() - 1)
    }

    /// The layer in which each of its materials is painted, if at all: what hides all that lies behind it is in the first one, and
    /// the others are laid over that from the last to the second.
    pub fn layer(&self, slot: usize) -> Option<usize> {
        let hides = self.looks[slot].hides;
        if hides >= 1.0 { Some(0) } else { (hides > 0.0).then_some(self.deep + 1) }
    }

    /// All layers that it is in.
    pub fn layers(&self) -> impl Iterator<Item = usize> + use<'_> {
        [0, self.deep + 1].into_iter().filter(|l| (0..self.looks.len()).any(|s| self.layer(s) == Some(*l)))
    }
}

/// Everything of `scene`, and of the bodies that its `clouds` have, that is in a picture `w` by `h` pixels large from `view`, what
/// comes nearest first. If there is a plane, given by a direction and how far from the origin it lies in that, whatever is on the
/// same side of it as who looks is taken away.
pub fn shown<'a>(scene: &'a Scene, clouds: &'a [Item], view: &View, plane: Option<(V3, f32)>, w: usize, h: usize) -> Vec<Shown<'a>> {
    let plate = Plate::new(*view, w, h);
    let plane = plane.map(|(way, at)| if view.is_before(way, at) { (way, at) } else { (-way, -at) });
    // What a film only has as a picture around it is there like everything else.
    let around = match &scene.env {
        Env::Backdrop(b) => &b.scene.items[..],
        _ => &[],
    };
    let there = scene.items.iter().chain(around).chain(clouds).filter(|i| !i.off_camera && !i.shape.mesh.p.is_empty());
    let few = LazyCell::new(|| Few::new(scene.items.iter().filter(|i| !i.shape.mesh.p.is_empty()).map(|i| (i.shape.clone(), i.xf[0]))));
    // Copies of a thing have their materials at the same places.
    let mut asked = HashMap::new();
    let mut seen: Vec<(f32, Shown)> = there.filter_map(|item| {
        let (place, bounds) = (&item.xf[0], item.shape.bounds());
        let near = plate.sees(&bounds.transformed(place))?;
        // The plane as the thing itself has it, and what lies beyond it.
        let own = plane.map(|(way, at)| (v3(way.dot(place.x), way.dot(place.y), way.dot(place.z)), at - way.dot(place.o)));
        let beyond = own.map(|(way, at)| bounds.corners().iter().filter(|c| way.dot(**c) > at).count());
        if beyond == Some(8) {
            return None;
        }
        let whole = item.shape.is_whole();
        let cut = own.filter(|_| beyond > Some(0)).map(|(way, at)| {
            let (rest, face) = cut(&item.shape.mesh, way, at);
            (rest, if whole { face } else { Mesh::default() })
        });
        let through = |there: &[Place; LANES]| {
            if !whole {
                return down(there, place, &few, bounds.size().len() * place.mean_scale());
            }
            // One looks through both walls of what is hollow, and through a ball on ways of every length: that comes to the same.
            let (volume, area) = item.shape.mesh.measure(place);
            4.0 * volume / area.max(1e-9)
        };
        let count = item.materials.len();
        let places = asked.entry((Arc::as_ptr(&item.shape), count)).or_insert_with(|| places(&item.shape.mesh, count));
        let looks = places.iter().enumerate().map(|(slot, there)| look(item, slot, there, scene.time, through)).collect();
        // Whoever is outside of a body does not see it from within.
        Some((near, Shown { item, looks, both: !whole || plate.is_in(&bounds, place), cut, deep: 0 }))
    }).collect();
    // What is added last is painted first, and hides the rest before that costs anything.
    seen.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut seen: Vec<Shown> = seen.into_iter().map(|s| s.1).collect();
    nest(&mut seen);
    seen
}

/// Find out what lies in what.
fn nest(seen: &mut [Shown]) {
    let mut clear: Vec<(usize, Aabb)> = (0..seen.len()).filter(|&k| seen[k].layers().any(|l| l > 0)).map(|k| (k, seen[k].item.shape.bounds().transformed(&seen[k].item.xf[0]))).collect();
    let large = |b: &Aabb| b.size().len();
    clear.sort_by(|a, b| large(&b.1).total_cmp(&large(&a.1)));
    for k in 1..clear.len() {
        let (own, b) = clear[k];
        let holds = |a: &(usize, Aabb)| a.1.holds(b.lo) && a.1.holds(b.hi);
        seen[own].deep = clear[..k.min(LARGEST)].iter().filter(|a| holds(a)).count().min(DEEP - 1);
    }
}
