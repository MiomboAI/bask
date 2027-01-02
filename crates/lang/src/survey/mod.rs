//! What the camera sees, in words: where each named object sits in the
//! picture, how large it is, what it is made of, how much of it is hidden and
//! how sharp. Most mistakes of layout and framing show here, without rendering
//! a picture. What lights the shot has a module of its own.

mod footing;
mod grid;
mod light;
mod stuff;

use crate::group::{box_span, Solid};
use crate::listed::{gathered, shown, shows_named, Listed};
use crate::names::{Named, Names};
use em_base::hash::Rng;
use em_base::{v3, Aabb, Fx8, Mx8, Xf, LANES, V3};
use em_geo::{Hit, PlainWorld, Ray, Rays};
use em_scene::{Camera, Item, Material, Scene, Slot};
use grid::crosses;
use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

pub use footing::{Adrift, Off};
pub use light::{Lamp, Lighting, Room, Sun};
pub(crate) use footing::{above, adrift, is_judged_named, lift, touch, Ground, SWARM};
pub(crate) use grid::Grid;
pub(crate) use light::lighting;
pub(crate) use stuff::{hue, matters};

/// Which objects belong to the shot at hand: every one in a single-shot film,
/// or a named set in a multi-shot one.
pub(crate) enum Own {
    All,
    Some(HashSet<String>),
}

impl Own {
    pub fn has(&self, l: &Listed) -> bool {
        match self {
            Own::All => true,
            Own::Some(set) => l.all.iter().any(|n| set.contains(n)),
        }
    }
}

/// Rays across the picture; enough to tell a tenth from a fifth.
const COLUMNS: usize = 128;
/// Glass and clear liquids do not hide what is behind them, if at least this
/// much light comes through a centimetre; but not through any number of walls.
const CLEAR: f32 = 0.2;
const WALLS: usize = 32;
/// Pairs of objects looked at closely.
const MOST_TESTS: usize = 400;
/// What fills this share of all directions from the camera is the place where
/// it stands: a wall of a room as high as its distance does.
const AROUND: f32 = 0.06;
/// Directions in which one looks for that.
const LOOKS: usize = 500;

/// One object as it appears.
#[derive(Clone, Debug)]
pub struct Sight {
    pub name: String,
    /// What it is, whatever it is called, and how many of these: 3 of `apple`
    /// for `fruit = row 3 apple`.
    pub kind: String,
    pub count: usize,
    /// Colour and material of what shows most of it: `brown walnut`.
    pub stuff: String,
    /// The middle of it in the world, and its width, height and depth, cm.
    pub at: V3,
    pub size: V3,
    /// Picture area it covers, and the share of it hidden by other things.
    pub area: f32,
    pub hidden: f32,
    /// Extent in the picture, 0 to 1 from the top left.
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// Diameter of the blur where it is sharpest, in thousandths of the width.
    pub blur: f32,
    /// Share of it that is beyond the edges of the picture. What would not fit
    /// into that at all has none.
    pub outside: f32,
}

impl Sight {
    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }
    /// Where in the frame, in one or two words.
    pub fn place(&self) -> String {
        let third = |v: f32, w: [&'static str; 3]| w[if v < 0.38 { 0 } else if v > 0.62 { 2 } else { 1 }];
        let x = third((self.left + self.right) * 0.5, ["left", "", "right"]);
        let y = third((self.top + self.bottom) * 0.5, ["top", "", "bottom"]);
        match (x, y) {
            ("", "") => "centre".into(),
            _ => format!("{y} {x}").trim().into(),
        }
    }
    /// Is more of it to be seen than a sliver between other things?
    pub fn shows(&self) -> bool {
        self.hidden < 0.995
    }
    /// Edges of the picture it runs into.
    pub fn cut(&self) -> Vec<&'static str> {
        let e = 1.2 / COLUMNS as f32;
        let sides = [(self.left < e, "left"), (self.right > 1.0 - e, "right"), (self.top < e, "top"), (self.bottom > 1.0 - e, "bottom")];
        sides.into_iter().filter(|s| s.0).map(|s| s.1).collect()
    }
}

/// Key matching a placed solid piece to its item in `Scene::items`.
type ItemKey = (usize, [u32; 12]);

fn item_key(shape: &Arc<em_geo::Shape>, xf: &Xf) -> ItemKey {
    let mut bits = [0u32; 12];
    for (i, v) in [xf.x, xf.y, xf.z, xf.o].iter().enumerate() {
        bits[i * 3] = if v.x == 0.0 { 0 } else { v.x.to_bits() };
        bits[i * 3 + 1] = if v.y == 0.0 { 0 } else { v.y.to_bits() };
        bits[i * 3 + 2] = if v.z == 0.0 { 0 } else { v.z.to_bits() };
    }
    (Arc::as_ptr(shape) as usize, bits)
}

/// Items of `Scene::items` that belong to one listed object.
enum Owned {
    All,
    One(u32),
    Many(Vec<bool>),
}

impl Owned {
    #[inline(always)]
    fn has(&self, item: u32) -> bool {
        match self {
            Owned::All => true,
            Owned::One(only) => item == *only,
            Owned::Many(set) => set.get(item as usize).copied().unwrap_or(false),
        }
    }
}

/// What a bundle of eight rays met: one hit per lane for opaque surfaces, or
/// a list of hits when rays continue through clear glass or hidden lamps.
enum Bundle {
    One([Hit; LANES]),
    Many(Vec<(usize, Hit)>),
}

/// Hits along one ray, without allocating for the common single-hit case.
enum RayHits {
    One(Hit),
    Many(Vec<Hit>),
}

impl RayHits {
    fn as_slice(&self) -> &[Hit] {
        match self {
            RayHits::One(h) => std::slice::from_ref(h),
            RayHits::Many(v) => v.as_slice(),
        }
    }
}

/// A coarse picture of a scene. No ray is sent before somebody asks what it meets.
pub(crate) struct Picture<'a> {
    pub scene: &'a Scene,
    camera: Camera,
    grid: Grid,
    world: Rc<OnceCell<PlainWorld>>,
    /// Index from `(shape, xf)` to the unique item number in `scene.items` (`u32::MAX` if shared).
    items: OnceCell<HashMap<ItemKey, u32>>,
    /// Slot in `bundles` for each ray bundle (`u32::MAX` while unasked), allocated on first ray.
    met: OnceCell<RefCell<Vec<u32>>>,
    /// Results of the bundles that have been traced so far.
    bundles: RefCell<Vec<Bundle>>,
}

impl Picture<'_> {
    pub fn new(scene: &Scene, aspect: f32) -> Picture<'_> {
        Picture::sharing(scene, aspect, Rc::new(OnceCell::new()))
    }

    /// A picture of another instant that has the same geometry, sharing its ray index.
    pub fn sharing(scene: &Scene, aspect: f32, world: Rc<OnceCell<PlainWorld>>) -> Picture<'_> {
        Picture::from_camera(scene, scene.camera.clone(), aspect, world)
    }

    /// The same with a different camera pose on the same scene items.
    pub fn from_camera(scene: &Scene, camera: Camera, aspect: f32, world: Rc<OnceCell<PlainWorld>>) -> Picture<'_> {
        let grid = Grid::new(&camera, COLUMNS, aspect);
        Picture { scene, camera, grid, world, items: OnceCell::new(), met: OnceCell::new(), bundles: RefCell::new(vec![]) }
    }

    pub fn shared_world(&self) -> Rc<OnceCell<PlainWorld>> {
        self.world.clone()
    }

    fn world(&self) -> &PlainWorld {
        self.world.get_or_init(|| PlainWorld::new(self.scene.items.iter().map(|i| (i.shape.clone(), i.xf[0]))))
    }

    fn items(&self) -> &HashMap<ItemKey, u32> {
        self.items.get_or_init(|| {
            let mut map = HashMap::with_capacity(self.scene.items.len());
            for (i, item) in self.scene.items.iter().enumerate() {
                let key = item_key(&item.shape, &item.xf[0]);
                map.entry(key).and_modify(|v| *v = u32::MAX).or_insert(i as u32);
            }
            map
        })
    }

    /// Which items in `scene.items` make up `solid`, if all of its pieces appear there uniquely.
    fn owned(&self, solid: &Solid) -> Option<Owned> {
        if !solid.group.sims.is_empty() || solid.group.pieces.is_empty() {
            return None;
        }
        if solid.group.pieces.iter().any(|p| p.off_camera || p.slight) {
            return None;
        }
        // Single-object and single-heap scenes match `scene.items` in order without a map.
        if solid.group.pieces.len() == self.scene.items.len()
            && solid
                .group
                .pieces
                .iter()
                .zip(&self.scene.items)
                .all(|(p, i)| Arc::ptr_eq(&p.shape, &i.shape) && p.xf == i.xf[0])
        {
            return Some(Owned::All);
        }
        let map = self.items();
        if solid.group.pieces.len() == 1 {
            let p = &solid.group.pieces[0];
            let idx = *map.get(&item_key(&p.shape, &p.xf))?;
            if idx == u32::MAX {
                return None;
            }
            return Some(if self.scene.items.len() == 1 { Owned::All } else { Owned::One(idx) });
        }
        if solid.group.pieces.len() == self.scene.items.len()
            && solid.group.pieces.iter().all(|p| map.get(&item_key(&p.shape, &p.xf)).is_some_and(|&i| i != u32::MAX))
        {
            return Some(Owned::All);
        }
        let mut set = vec![false; self.scene.items.len()];
        for p in &solid.group.pieces {
            let idx = *map.get(&item_key(&p.shape, &p.xf))?;
            if idx == u32::MAX {
                return None;
            }
            set[idx as usize] = true;
        }
        Some(Owned::Many(set))
    }

    /// What ray `k` meets on its way up to the first thing that one cannot look
    /// through, or a miss where there is none.
    fn look(&self, k: usize) -> RayHits {
        let (b, lane) = (k / LANES, k % LANES);
        let slots = self.met.get_or_init(|| RefCell::new(vec![u32::MAX; self.grid.bundles()]));
        let mut slot = slots.borrow()[b];
        if slot == u32::MAX {
            let traced = self.follow(self.grid.bundle(b));
            let mut bundles = self.bundles.borrow_mut();
            slot = bundles.len() as u32;
            bundles.push(traced);
            slots.borrow_mut()[b] = slot;
        }
        match &self.bundles.borrow()[slot as usize] {
            Bundle::One(hits) => RayHits::One(hits[lane]),
            Bundle::Many(all) => RayHits::Many(all.iter().filter(|h| h.0 == lane).map(|h| h.1).collect()),
        }
    }

    fn follow(&self, mut rays: Rays) -> Bundle {
        let hits = self.world().hit_together(rays);
        let plain = rays.lanes().each().all(|l| {
            self.scene.items.get(hits[l].item as usize).is_none_or(|i| !i.off_camera && !is_clear(material(i, &hits[l])))
        });
        if plain {
            return Bundle::One(hits);
        }
        let (mut met, mut walls) = (vec![], [0; LANES]);
        let mut first = Some(hits);
        while rays.lanes().any() {
            let hits = first.take().unwrap_or_else(|| self.world().hit_together(rays));
            let mut goes_on = |l: usize| {
                let item = self.scene.items.get(hits[l].item as usize);
                // Lights standing in the picture do not hide anything.
                if item.is_some_and(|i| i.off_camera) {
                    return true;
                }
                met.push((l, hits[l]));
                walls[l] += 1;
                walls[l] < WALLS && item.is_some_and(|i| is_clear(material(i, &hits[l])))
            };
            let on = rays.lanes().each().filter(|&l| goes_on(l)).fold(0, |on, l| on | 1 << l);
            rays = Rays { tmin: Fx8::from_array(hits.map(|h| h.t + 1e-3)), ..rays.only(Mx8::from_bits(on)) };
        }
        Bundle::Many(met)
    }

    /// What a ray through the scene meets first: how far away and what of.
    pub fn met(&self, o: V3, d: V3) -> Option<(f32, &Material)> {
        let hit = self.world().same(Ray { o, d, tmin: 0.0, tmax: f32::INFINITY });
        let item = self.scene.items.get(hit.item as usize)?;
        Some((hit.t, material(item, &hit)))
    }

    /// Those of the `things` that are within the frame, largest first.
    pub fn sights(&self, things: &[Listed]) -> Vec<Sight> {
        self.sights_with(things, |_| true)
    }

    /// The same, evaluating material colours only where `need_stuff` asks for them.
    pub fn sights_with(&self, things: &[Listed], need_stuff: impl Fn(&Listed) -> bool) -> Vec<Sight> {
        let mut out: Vec<Sight> = things.iter().filter_map(|l| self.sight(l, need_stuff(l))).collect();
        out.sort_by(|a, b| b.area.total_cmp(&a.area).then(a.name.cmp(&b.name)));
        out
    }

    /// The same over selected objects, without evaluating material colours.
    pub fn sights_of<'l>(&self, things: impl IntoIterator<Item = &'l Listed>) -> Vec<Sight> {
        let mut out: Vec<Sight> = things.into_iter().filter_map(|l| self.sight(l, false)).collect();
        out.sort_by(|a, b| b.area.total_cmp(&a.area).then(a.name.cmp(&b.name)));
        out
    }

    /// Whether the camera stands before a thing so large that it is a part of the
    /// place, as the wall behind it is.
    fn surrounds(&self, l: &Listed) -> bool {
        let (eye, solid) = (self.grid.eye, &l.it.solid);
        // Evenly over the sphere, each a golden angle on from the last.
        let look = |k: usize| {
            let (up, turn) = (1.0 - (2 * k + 1) as f32 / LOOKS as f32, 2.399_963 * k as f32);
            let flat = (1.0 - up * up).sqrt();
            v3(flat * turn.cos(), up, flat * turn.sin())
        };
        let meets = (0..LOOKS).map(look).filter(|d| crosses(&solid.bounds, eye, *d) && solid.cast(eye, *d).is_some()).count();
        meets as f32 >= AROUND * LOOKS as f32
    }

    /// The one of the `things` that most of the looks at `l` end on.
    fn hiding(&self, l: &Listed, things: &[Listed]) -> Option<String> {
        let eye = self.grid.eye;
        let meets = |o: &Listed, d: V3| if crosses(&o.it.solid.bounds, eye, d) { o.it.solid.cast(eye, d) } else { None };
        let ends = self.grid.meet(&l.it.solid).filter_map(|(k, _)| Some((self.grid.way(k), self.look(k).as_slice().last()?.t)));
        let mut votes: HashMap<&str, usize> = HashMap::new();
        // Some of the looks tell as much as all of them.
        for (d, t) in ends.step_by(3).take(60) {
            let first = things.iter().filter(|o| o.name != l.name).find(|o| meets(o, d).is_some_and(|s| (s - t).abs() < 1e-3 * t + 1e-2));
            first.map(|o| *votes.entry(&o.name).or_default() += 1);
        }
        votes.into_iter().max_by_key(|v| (v.1, std::cmp::Reverse(v.0))).map(|v| v.0.to_string())
    }

    fn sight(&self, l: &Listed, need_stuff: bool) -> Option<Sight> {
        let (w, h, cam, solid) = (self.grid.w, self.grid.h, &self.camera, &l.it.solid);
        // A hidden lamp only lights the picture.
        if solid.group.solids().all(|(p, _)| p.off_camera) {
            return None;
        }
        let mut all = 0;
        let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
        let mut blur = f32::INFINITY;
        let mut seen = vec![];
        if let Some(owned) = self.owned(solid) {
            if let Some((xs, ys)) = self.grid.span(&solid.bounds) {
                for y in ys {
                    for x in xs.clone() {
                        let k = y * w + x;
                        let d = self.grid.way(k);
                        let Some((_, t_far)) = box_span(&solid.bounds, self.grid.eye, d) else { continue };
                        let looked = self.look(k);
                        let hits = looked.as_slice();
                        let own_hit = hits.iter().copied().find(|h| h.item != Hit::NONE && owned.has(h.item));
                        if let Some(h) = own_hit {
                            let t = h.t;
                            all += 1;
                            (left, right) = (left.min(x), right.max(x + 1));
                            (top, bottom) = (top.min(y), bottom.max(y + 1));
                            let hit = hits.iter().copied().find(|h| t < h.t * 1.0005 + 1e-3).unwrap_or(h);
                            blur = blur.min(spread(cam, t * -cam.xf[0].z.dot(d)));
                            seen.push((hit, d));
                            continue;
                        }
                        // If the ray passed all the way past the box without hitting it, it missed.
                        if hits.len() < WALLS && hits.last().is_none_or(|h| h.item == Hit::NONE || h.t > t_far * 1.0005 + 1e-3) {
                            continue;
                        }
                        if let Some(t) = solid.cast(self.grid.eye, d) {
                            all += 1;
                            (left, right) = (left.min(x), right.max(x + 1));
                            (top, bottom) = (top.min(y), bottom.max(y + 1));
                            if let Some(hit) = hits.iter().copied().find(|h| t < h.t * 1.0005 + 1e-3) {
                                blur = blur.min(spread(cam, t * -cam.xf[0].z.dot(d)));
                                seen.push((hit, d));
                            }
                        }
                    }
                }
            }
        } else {
            for (k, t) in self.grid.meet(solid) {
                all += 1;
                (left, right) = (left.min(k % w), right.max(k % w + 1));
                (top, bottom) = (top.min(k / w), bottom.max(k / w + 1));
                let looked = self.look(k);
                if let Some(hit) = looked.as_slice().iter().copied().find(|h| t < h.t * 1.0005 + 1e-3) {
                    let d = self.grid.way(k);
                    blur = blur.min(spread(cam, t * -cam.xf[0].z.dot(d)));
                    seen.push((hit, d));
                }
            }
        }
        (all > 0).then(|| Sight {
            name: l.name.clone(),
            kind: l.it.kind.to_string(),
            count: l.it.count(),
            stuff: if need_stuff { stuff::stuff(self.scene, &seen) } else { String::new() },
            at: solid.bounds.center(),
            size: solid.bounds.size(),
            area: all as f32 / (w * h) as f32,
            hidden: 1.0 - seen.len() as f32 / all as f32,
            left: left as f32 / w as f32,
            right: right as f32 / w as f32,
            top: top as f32 / h as f32,
            bottom: bottom as f32 / h as f32,
            blur: if seen.is_empty() { 0.0 } else { blur * 1000.0 },
            outside: outside(cam, w as f32 / h as f32, solid.outline()),
        })
    }
}

fn material<'a>(item: &'a Item, hit: &Hit) -> &'a Material {
    let slot = item.shape.mesh.slot_of(hit.tri as usize) as usize;
    &item.materials[slot.min(item.materials.len() - 1)]
}

/// Can one see through it?
pub(crate) fn is_clear(m: &Material) -> bool {
    m.drives(Slot::Clear) && m.interior.is_none_or(|i| (-i.absorb.x.min(i.absorb.y).min(i.absorb.z)).exp() > CLEAR)
}

/// Two objects in the same place.
#[derive(Clone, Debug, PartialEq)]
pub struct Clash {
    pub a: String,
    pub b: String,
    /// How far one would have to move to come free, cm, and along which axis.
    pub deep: f32,
    pub along: &'static str,
}

/// An object that never shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Missed {
    pub name: String,
    /// It is within the frame, but behind other things.
    pub hidden: bool,
    /// What hides most of it when the shot begins, if that has a name.
    pub by: Option<String>,
    /// The shot itself speaks of it.
    pub own: bool,
}

/// Those of the `things` of which none of the `seen` shows anything. What
/// carries or holds a thing that shows is not missed, nor is a lamp whose
/// light does, nor what is around the camera while something else shows. `own`
/// are the names of what the shot itself speaks of.
pub(crate) fn missed(things: &[Listed], seen: &[&Sight], own: &Own, view: &Picture) -> Vec<Missed> {
    let any = |l: &Listed, f: fn(&Sight) -> bool| seen.iter().any(|s| s.name == l.name && f(s));
    let (shown, lost): (Vec<&Listed>, Vec<&Listed>) = things.iter().partition(|l| any(l, Sight::shows));
    let below = |b: &Aabb, c: V3| (b.lo.x..=b.hi.x).contains(&c.x) && (b.lo.z..=b.hi.z).contains(&c.z);
    let carries = |b: &Aabb| shown.iter().any(|l| below(b, l.it.solid.bounds.center()));
    let place = |l: &Listed| !shown.is_empty() && !any(l, |_| true) && view.surrounds(l);
    let lost = lost.into_iter().filter(|l| !l.is_absent() && !carries(&l.it.solid.bounds) && l.it.solid.group.shining().is_empty() && !place(l));
    let told = |l: &Listed| {
        let hidden = any(l, |_| true);
        let by = if hidden { view.hiding(l, things) } else { None };
        Missed { name: l.name.clone(), hidden, by, own: own.has(l) }
    };
    lost.map(told).collect()
}

/// What shines among the objects.
pub(crate) fn shining(names: &Names) -> Vec<String> {
    if !names.values().any(|n| shows_named(n) && !n.solid.group.shining().is_empty()) {
        return vec![];
    }
    gathered(&shown(names)).into_iter().filter(|l| !l.it.solid.group.shining().is_empty()).map(|l| l.name).collect()
}

/// Points of what the shot is about: the objects it speaks of, or all there
/// are.
pub(crate) fn points(names: &Names, spoken: &[&Named]) -> Vec<V3> {
    if !spoken.is_empty() {
        return spoken.iter().flat_map(|n| n.whole.outline()).copied().collect();
    }
    let faces = |b: Aabb| [V3::Y, V3::X, -V3::X, V3::Z, -V3::Z].map(|d| b.center() + d * (b.size() * 0.5));
    names.values().filter(|n| shows_named(n)).flat_map(|n| faces(n.bounds())).collect()
}

/// Pairs of objects that occupy the same space.
pub fn collisions(names: &Names) -> Vec<Clash> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    let mut all: Vec<(Aabb, &Named, usize)> = vec![];
    for n in names.values() {
        let k = count.entry(&n.name).or_default();
        *k += 1;
        if shows_named(n) && !n.blends {
            all.push((n.solid.bounds, n, *k));
        }
    }
    all.sort_by(|a, b| a.0.lo.x.total_cmp(&b.0.lo.x));
    const BLOCK: usize = 8;
    let blocks: Vec<Aabb> = all.chunks(BLOCK).map(|c| c.iter().fold(Aabb::EMPTY, |b, (a, _, _)| b.union(a))).collect();
    let named = |n: &Named, k: usize| if k == 1 { n.name.to_string() } else { format!("{} {k}", n.name) };
    let mut out = vec![];
    let mut tests = 0;
    for (i, (xb, xn, xk)) in all.iter().enumerate() {
        let x = &xn.solid;
        let mut j = i + 1;
        while j < all.len() {
            if all[j].0.lo.x >= xb.hi.x {
                break;
            }
            if j % BLOCK == 0 {
                let bb = &blocks[j / BLOCK];
                if bb.hi.y < xb.lo.y || bb.lo.y > xb.hi.y || bb.hi.z < xb.lo.z || bb.lo.z > xb.hi.z {
                    j += BLOCK;
                    continue;
                }
            }
            let (yb, yn, yk) = &all[j];
            j += 1;
            let both = Aabb::new(xb.lo.max(yb.lo), xb.hi.min(yb.hi));
            let size = both.size();
            // Objects that merely touch are resting on each other.
            let touch = 0.02 * xb.size().max_comp().min(yb.size().max_comp());
            if size.x.min(size.y).min(size.z) < touch.min(0.25) || tests == MOST_TESTS {
                continue;
            }
            tests += 1;
            let y = &yn.solid;
            // What lies below a thing's own ground is let into its support.
            let ground = x.origin.y.max(y.origin.y);
            if both.hi.y <= ground {
                continue;
            }
            let obbs = |s: &Solid| -> Vec<(Xf, Aabb)> { s.group.solids().map(|(p, xf)| (xf.inverse(), p.shape.bounds())).collect() };
            let in_any = |boxes: &[(Xf, Aabb)], p: V3| {
                boxes.iter().any(|(inv, b)| {
                    let q = inv.point(p);
                    q.x >= b.lo.x - 1e-3 && q.x <= b.hi.x + 1e-3 && q.y >= b.lo.y - 1e-3 && q.y <= b.hi.y + 1e-3 && q.z >= b.lo.z - 1e-3 && q.z <= b.hi.z + 1e-3
                })
            };
            let (xb_pieces, yb_pieces) = (obbs(x), obbs(y));
            let mut rng = Rng::new(7);
            let any = (0..400).map(|_| both.lo + v3(rng.f() * size.x, rng.f() * size.y, rng.f() * size.z));
            let hits: Vec<V3> = any.filter(|p| p.y > ground && in_any(&xb_pieces, *p) && in_any(&yb_pieces, *p) && within(x, *p) && within(y, *p)).collect();
            if hits.len() > 4 {
                let mut shared = Aabb::EMPTY;
                hits.iter().for_each(|p| shared.grow(*p));
                let s = shared.size();
                let (deep, along) = [(s.x, "x"), (s.y, "y"), (s.z, "z")].into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).expect("three axes");
                out.push(Clash { a: named(xn, *xk), b: named(yn, *yk), deep, along });
            }
        }
    }
    out
}

/// Objects the camera is inside of or beneath: above it, their outside is
/// turned away.
pub fn buries(names: &Names, eye: V3) -> Vec<String> {
    let mut v: Vec<String> = names
        .values()
        .filter(|n| !n.blends && n.solid.touch(eye, V3::Y).is_some_and(|(_, up)| up.y > 0.0))
        .map(|n| n.name.to_string())
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Is `p` inside the closed surface of `s`? What is open below, such as land,
/// has no inside.
pub(crate) fn within(s: &Solid, p: V3) -> bool {
    let d = v3(0.271, 0.913, 0.305).norm();
    // Surfaces left minus surfaces entered on the way out.
    let left = |d: V3| {
        let (mut o, mut n) = (p, 0);
        for _ in 0..64 {
            let Some((q, up)) = s.touch(o, d) else { break };
            n += if up.dot(d) > 0.0 { 1 } else { -1 };
            o = q + d * 1e-3;
        }
        n
    };
    left(d) > 0 && left(-d) > 0
}

/// How far a point at this depth is spread, as a share of the picture's width.
pub(crate) fn spread(cam: &Camera, depth: f32) -> f32 {
    cam.pupil() * (1.0 / depth - 1.0 / cam.focus[0]).abs() / cam.half_width()
}

/// How much of what these points enclose is outside the frame, by its extent
/// to the side and upwards.
fn outside(cam: &Camera, aspect: f32, points: &[V3]) -> f32 {
    let (m, half) = (&cam.xf[0], cam.half_width());
    let mut all = Aabb::EMPTY;
    for p in points {
        let d = *p - m.o;
        let far = -d.dot(m.z);
        if far < 1e-3 {
            return 0.0;
        }
        all.grow(v3(d.dot(m.x) / half, d.dot(m.y) / half * aspect, 0.0) / far);
    }
    let size = all.size();
    if points.is_empty() || size.x.max(size.y) > 2.0 {
        return 0.0;
    }
    let within = |lo: f32, hi: f32| ((hi.min(1.0) - lo.max(-1.0)) / (hi - lo).max(1e-6)).clamp(0.0, 1.0);
    1.0 - within(all.lo.x, all.hi.x) * within(all.lo.y, all.hi.y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cache, Film};
    use em_geo::{Placed, World};

    fn survey(src: &str) -> crate::film::Survey {
        let f = Film::compile(src).unwrap();
        let mut s = f.stage(0, Cache::default()).unwrap();
        s.survey().unwrap()
    }

    #[test]
    fn framing_is_reported_as_asked_for() {
        let s = survey("a = box 10 at 0,0\nshot 2s\n  camera 50mm still level on a fill 50% shift 0");
        let a = &s.sights[0];
        assert_eq!((a.name.as_str(), a.place().as_str()), ("a", "centre"));
        assert!((0.4..0.6).contains(&a.height()), "{a:?}");
        assert!(a.hidden < 0.05 && a.cut().is_empty() && a.blur < 1.0, "{a:?}");
    }

    #[test]
    fn hidden_and_overlapping_objects_are_noticed() {
        let s = survey("a = box 10 at 0,0\nb = box 4 at 0,-20\nc = ball 4 at 6,0\nshot 2s\n  camera 85mm still level front on a fill 40%");
        let get = |n: &str| s.sights.iter().find(|s| s.name == n).unwrap().hidden;
        assert!(get("b") > 0.9 && get("a") < 0.6);
        let [c] = &s.collisions[..] else { panic!("{:?}", s.collisions) };
        assert_eq!((c.a.as_str(), c.b.as_str(), c.along), ("a", "c", "x"));
        assert!((1.5..3.5).contains(&c.deep), "{c:?}");
    }

    /// Rays go side by side, each of them as far as it would by itself, and none before
    /// somebody asks.
    #[test]
    fn a_picture_looks_only_where_it_is_asked_to() {
        let film = Film::compile("t = tumbler with water 70%\nbox 4 at 3,-9\nshot 2s on t").unwrap();
        let scene = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
        let view = Picture::new(&scene, 1.5);
        let looked = || view.bundles.borrow().len();
        assert_eq!(looked(), 0);
        let _ = view.look(100);
        assert_eq!(looked(), 1);
        let world = World::new(scene.items.iter().map(|i| Placed::new(i.shape.clone(), i.xf[0], i.xf[0])).collect());
        let mut clear = 0;
        for k in (0..view.grid.w * view.grid.h).step_by(3) {
            let (mut from, mut met) = (0.0, vec![]);
            loop {
                let hit = world.hit(Ray { o: view.grid.eye, d: view.grid.way(k), tmin: from, tmax: f32::INFINITY }, 0.0);
                let item = scene.items.get(hit.item as usize);
                from = hit.t + 1e-3;
                if item.is_some_and(|i| i.off_camera) {
                    continue;
                }
                met.push(hit.t);
                if met.len() == WALLS || !item.is_some_and(|i| is_clear(material(i, &hit))) {
                    break;
                }
            }
            clear += (met.len() > 2) as u32;
            assert_eq!(view.look(k).as_slice().iter().map(|h| h.t).collect::<Vec<_>>(), met, "ray {k}");
        }
        assert!(clear > 50, "through the glass: {clear}");
    }

    #[test]
    fn glass_hides_nothing() {
        let hidden = |front: &str| {
            let s = survey(&format!("a = box 4 at 0,-20\nb = box 14,14,.4 {front}\nshot 2s 85mm level front on a"));
            s.sights.iter().find(|s| s.name == "a").unwrap().hidden
        };
        assert_eq!([hidden("window"), hidden("glass"), hidden("oak")], [0.0, 0.0, 1.0]);
        let s = survey("t = tumbler with water 70%\n  drop 3 ice_cube after -3\nshot 2s on t");
        let ice = s.sights.iter().find(|s| s.kind == "ice_cube").unwrap();
        assert!(ice.hidden < 0.5 && ice.count == 3, "{ice:?}");
    }

    /// Where two things have a side in the very same place, or a ray runs right along the edge of
    /// one, it is a matter of rounding which of them it meets. The survey goes by the picture.
    #[test]
    fn sides_in_the_same_place_are_told_as_a_picture_shows_them() {
        let s = survey("void\nslab = box 8,1,8 round 0 matte blue clean\ninlay = box 2,1,2 round 0 matte red clean\nshot 1s 50mm still from 0,20,20 to 0,0,0");
        let stuff: Vec<_> = s.sights.iter().map(|s| (&*s.name, &*s.stuff)).collect();
        assert_eq!(stuff, [("slab", "blue matte"), ("inlay", "red matte")]);
        // The eye is just as high as the one in front, and sees over it.
        let s = survey("film 1280x536\nlow = box 9,1,9 round 0\nhigh = box 4,7,3 round 0 at 0,0,-12\nshot 1s 24mm still from 0,1,60 to 0,1,0");
        let high = s.sights.iter().find(|s| s.name == "high").unwrap();
        assert!((0.05..0.15).contains(&high.hidden), "{high:?}");
        // One stands on the lower step of the other, and in the upper one.
        let s = survey("def steps\n  box 5,1,3 round 0 at -1,0,-1\n  box 2,1,3 round 0 at -1,1,-1\na = steps turn 37\nb = steps at 0,1,0");
        let [c] = &s.collisions[..] else { panic!("{:?}", s.collisions) };
        assert!((0.5..0.7).contains(&c.deep), "{c:?}");
    }

    fn names(s: &crate::film::Survey) -> Vec<&str> {
        s.missed.iter().map(|m| m.name.as_str()).collect()
    }

    #[test]
    fn what_never_gets_into_the_picture_is_missed() {
        let s = survey("a = box 10 at 0,0\nb = box 4 at 0,-20\nc = box 4 at 90,0\nd = ball 3 at -60+t*30,20\nshot 4s\n  camera 85mm still level front on a fill 40%");
        assert_eq!(names(&s), ["b", "c"]);
        assert_eq!(s.missed.iter().map(|m| m.hidden).collect::<Vec<_>>(), [true, false]);
        let s = survey("table oak\n  bowl\n    a = ball 3\n  b = ball 3 at 30,0\ncamera close on a");
        assert_eq!(names(&s), ["b"]);
    }

    #[test]
    fn the_room_around_the_camera_is_not_missed() {
        // Four walls and a ceiling, of which one is to be seen.
        let walls = "floor = box 400,10,600 at 0,-10,0\nfar = box 400,260,10 at 0,0,-305\nnear = box 400,260,10 at 0,0,305\nleft = box 10,260,600 at -205,0,0\nright = box 10,260,600 at 205,0,0\nroof = box 400,10,600 at 0,260,0\n";
        let things = "a = box 30 at 0,0,-100\nb = box 30 at 60,0,250\n";
        let to = |z: i32| survey(&format!("{walls}{things}shot 1s 85mm still from 0,130,200 to 0,15,{z}"));
        assert_eq!(names(&to(-100)), ["b"]);
        // If nothing at all is in the picture it is missed like the rest.
        assert_eq!(names(&survey("a = box 300 at 0,0\nshot 1s 85mm still from 0,150,400 to 0,150,900")), ["a"]);
    }

    #[test]
    fn a_shot_among_others_is_asked_only_for_what_it_speaks_of() {
        let src = "a = box 10\nb = box 4 at 90,0\nshot 2s 85mm close on a focus b\n  c = box 4 at -90,0\nshot 2s 35mm on b";
        let s = survey(src);
        let own = |s: &crate::film::Survey| s.missed.iter().map(|m| (m.name.clone(), m.own)).collect::<Vec<_>>();
        assert_eq!(own(&s), [("b".to_string(), true), ("c".to_string(), true)]);
        let s = survey(&src.replace(" focus b", ""));
        assert_eq!(own(&s), [("b".to_string(), false), ("c".to_string(), true)]);
        // The only shot of a film speaks of everything in it.
        assert_eq!(own(&survey("a = box 10\nb = box 4 at 90,0\nshot 2s 85mm close on a")), [("b".to_string(), true)]);
    }

    #[test]
    fn things_without_a_place_find_room_in_a_place_that_brings_the_table() {
        let s = survey("bar\ntumbler with whisky 40%\nmug at 12,0\nbottle\nlemon half");
        assert!(s.collisions.is_empty() && s.missed.is_empty(), "{:?} {:?}", s.collisions, s.missed);
    }

    #[test]
    fn every_copy_is_looked_at() {
        // Two thin gears of one name whose teeth cut through each other, and
        // a third beside them that merely touches.
        let s = survey("def wheel\n  gear 12 2 .1\nwheel at 0,0\nwheel at 3.2,0\nwheel at 0,5\ncamera top on wheel far");
        let pairs: Vec<_> = s.collisions.iter().map(|c| (c.a.as_str(), c.b.as_str())).collect();
        assert_eq!(pairs, [("wheel", "wheel 2")]);
        let s = survey("for i 6\n  box 4 at i*9,0\ncamera from 20,40,60 on 20,0,0");
        assert_eq!((s.sights.len(), s.sights[0].name.as_str()), (1, "box x6"));
        assert!(s.collisions.is_empty() && s.sights[0].size.x > 45.0);
    }

    #[test]
    fn land_is_no_body_to_cut_through() {
        let s = survey("height 400,400 smooth(20,90,len(p))*40\nbox 10,30,10 at 40,-4,0\ncamera from 0,90,300 on 0,20,0");
        assert!(s.collisions.is_empty(), "{:?}", s.collisions);
    }

    #[test]
    fn low_stays_above_ground_and_buried_cameras_are_reported() {
        let scene = "sheet 90000,90000\nbox 40,300,40\n";
        let s = survey(&format!("{scene}camera on box low far"));
        assert!(s.scene.camera.xf[0].o.y > 1.0 && s.buried_in.is_empty());
        let s = survey(&format!("{scene}camera from 0,-50,900 on box"));
        assert_eq!(s.buried_in, ["sheet"]);
    }

    #[test]
    fn a_camera_on_a_point_is_focused_there() {
        let s = survey("sheet 9000,9000\nbox 40\ncamera from 0,60,300 on 0,60,-100");
        assert!((s.scene.camera.focus[0] - 400.0).abs() < 1.0);
    }

    #[test]
    fn unoccluded_objects_share_the_pictures_index() {
        let film = Film::compile("void\nbox 10 at 0,0,0\nshot 1s 50mm still on box").unwrap();
        let mut stage = film.stage(0, Cache::default()).unwrap();
        let scene = stage.scene(0).unwrap();
        let solid = Solid::new(crate::group::Group {
            pieces: vec![crate::group::Piece {
                shape: scene.items[0].shape.clone(),
                xf: scene.items[0].xf[0],
                mats: vec![].into(),
                id: scene.items[0].id,
                light: None,
                no_shadow: false,
                off_camera: false,
                slight: false,
            }],
            ..Default::default()
        });
        let listed = Listed {
            name: "box".into(),
            it: Named { name: "box".into(), kind: "box".into(), whole: solid.clone(), solid: solid.clone(), timed: false, blends: false },
            all: vec!["box".into()],
            heap: false,
        };
        let view = Picture::new(&scene, 1.5);
        assert_eq!(view.sights(&[listed]).len(), 1);
        assert!(!solid.has_world(), "an unoccluded object needs no index of its own");
    }

    #[test]
    fn groups_do_not_collide_with_their_parts() {
        let s = survey("g = group\n  a = box 4 at -5,0\n  b = box 4 at 5,0\ncamera on g");
        assert!(s.collisions.is_empty(), "{:?}", s.collisions);
        assert_eq!(s.sights.len(), 3);
    }
}
