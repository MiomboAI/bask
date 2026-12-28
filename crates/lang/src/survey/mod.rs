//! What the camera sees, in words: where each named object sits in the
//! picture, how large it is, what it is made of, how much of it is hidden and
//! how sharp. Most mistakes of layout and framing show here, without rendering
//! a picture. What lights the shot has a module of its own.

mod footing;
mod light;
mod stuff;

use crate::group::Solid;
use crate::listed::{gathered, shown, Listed};
use crate::names::{Named, Names};
use em_base::hash::Rng;
use em_base::{v3, Aabb, V3};
use em_geo::{Hit, Placed, Ray, World};
use em_scene::{Camera, Item, Material, Scene, Slot};
use std::collections::{HashMap, HashSet};

pub use footing::{Adrift, Off};
pub use light::{Lamp, Lighting, Room, Sun};
pub(crate) use footing::{adrift, Ground};
pub(crate) use light::lighting;
pub(crate) use stuff::{hue, matters};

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

/// A picture as a coarse grid of rays, with what each of them meets on its way
/// up to the first thing that one cannot look through.
pub(crate) struct Picture<'a> {
    pub scene: &'a Scene,
    world: World,
    w: usize,
    h: usize,
    rays: Vec<V3>,
    met: Vec<Vec<Hit>>,
}

impl Picture<'_> {
    pub fn new(scene: &Scene, aspect: f32) -> Picture<'_> {
        let world = World::new(scene.items.iter().map(|i| Placed::new(i.shape.clone(), i.xf[0], i.xf[0])).collect());
        let cam = &scene.camera;
        let (w, h) = (COLUMNS, (COLUMNS as f32 / aspect) as usize);
        let rays: Vec<V3> = (0..w * h).map(|k| direction(cam, (k % w) as f32 + 0.5, (k / w) as f32 + 0.5, w, h)).collect();
        let way = |d: &V3| {
            let (mut from, mut met) = (0.0, vec![]);
            loop {
                let hit = world.hit(Ray { o: cam.xf[0].o, d: *d, tmin: from, tmax: f32::INFINITY }, 0.0);
                from = hit.t + 1e-3;
                let item = scene.items.get(hit.item as usize);
                // Lights standing in the picture do not hide anything.
                if item.is_some_and(|i| i.off_camera) {
                    continue;
                }
                met.push(hit);
                if met.len() == WALLS || !item.is_some_and(|i| is_clear(material(i, &hit))) {
                    return met;
                }
            }
        };
        let met = rays.iter().map(way).collect();
        Picture { scene, world, w, h, rays, met }
    }

    /// What a ray through the scene meets first: how far away and what of.
    pub fn met(&self, o: V3, d: V3) -> Option<(f32, &Material)> {
        let hit = self.world.hit(Ray { o, d, tmin: 0.0, tmax: f32::INFINITY }, 0.0);
        let item = self.scene.items.get(hit.item as usize)?;
        Some((hit.t, material(item, &hit)))
    }

    /// Those of the `things` that are within the frame, largest first.
    pub fn sights(&self, things: &[Listed]) -> Vec<Sight> {
        let mut out: Vec<Sight> = things.iter().filter_map(|l| self.sight(l)).collect();
        out.sort_by(|a, b| b.area.total_cmp(&a.area).then(a.name.cmp(&b.name)));
        out
    }

    /// Whether the camera stands before a thing so large that it is a part of the
    /// place, as the wall behind it is.
    fn surrounds(&self, l: &Listed) -> bool {
        let (eye, solid) = (self.scene.camera.xf[0].o, &l.it.solid);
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
        let eye = self.scene.camera.xf[0].o;
        let meets = |o: &Listed, d: V3| if crosses(&o.it.solid.bounds, eye, d) { o.it.solid.cast(eye, d) } else { None };
        let ends = self.rays.iter().zip(&self.met).filter(|(d, _)| meets(l, **d).is_some()).filter_map(|(d, m)| Some((*d, m.last()?.t)));
        let mut votes: HashMap<&str, usize> = HashMap::new();
        // Some of the looks tell as much as all of them.
        for (d, t) in ends.step_by(3).take(60) {
            let first = things.iter().filter(|o| o.name != l.name).find(|o| meets(o, d).is_some_and(|s| (s - t).abs() < 1e-3 * t + 1e-2));
            first.map(|o| *votes.entry(&o.name).or_default() += 1);
        }
        votes.into_iter().max_by_key(|v| (v.1, std::cmp::Reverse(v.0))).map(|v| v.0.to_string())
    }

    fn sight(&self, l: &Listed) -> Option<Sight> {
        let (w, h, cam, solid) = (self.w, self.h, &self.scene.camera, &l.it.solid);
        let eye = cam.xf[0].o;
        // A hidden lamp only lights the picture.
        if solid.group.solids().all(|(p, _)| p.off_camera) {
            return None;
        }
        let mut all = 0;
        let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
        let mut blur = f32::INFINITY;
        let mut seen = vec![];
        for (k, d) in self.rays.iter().enumerate() {
            if !crosses(&solid.bounds, eye, *d) {
                continue;
            }
            let Some(t) = solid.cast(eye, *d) else { continue };
            all += 1;
            (left, right) = (left.min(k % w), right.max(k % w + 1));
            (top, bottom) = (top.min(k / w), bottom.max(k / w + 1));
            if let Some(hit) = self.met[k].iter().find(|h| t < h.t * 1.0005 + 1e-3) {
                blur = blur.min(spread(cam, t * -cam.xf[0].z.dot(*d)));
                seen.push((*hit, *d));
            }
        }
        (all > 0).then(|| Sight {
            name: l.name.clone(),
            kind: l.it.kind.to_string(),
            count: l.it.count(),
            stuff: stuff::stuff(self.scene, &seen),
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
fn is_clear(m: &Material) -> bool {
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
pub(crate) fn missed(things: &[Listed], seen: &[&Sight], own: &HashSet<String>, view: &Picture) -> Vec<Missed> {
    let any = |l: &Listed, f: fn(&Sight) -> bool| seen.iter().any(|s| s.name == l.name && f(s));
    let (shown, lost): (Vec<&Listed>, Vec<&Listed>) = things.iter().partition(|l| any(l, Sight::shows));
    let below = |b: &Aabb, c: V3| (b.lo.x..=b.hi.x).contains(&c.x) && (b.lo.z..=b.hi.z).contains(&c.z);
    let carries = |b: &Aabb| shown.iter().any(|l| below(b, l.it.solid.bounds.center()));
    let place = |l: &Listed| !shown.is_empty() && !any(l, |_| true) && view.surrounds(l);
    let lost = lost.into_iter().filter(|l| !l.is_absent() && !carries(&l.it.solid.bounds) && l.it.solid.group.shining().is_empty() && !place(l));
    let told = |l: &Listed| {
        let hidden = any(l, |_| true);
        let by = if hidden { view.hiding(l, things) } else { None };
        Missed { name: l.name.clone(), hidden, by, own: l.all.iter().any(|n| own.contains(n)) }
    };
    lost.map(told).collect()
}

/// What shines among the objects.
pub(crate) fn shining(names: &Names) -> impl Iterator<Item = String> {
    gathered(&shown(names)).into_iter().filter(|l| !l.it.solid.group.shining().is_empty()).map(|l| l.name)
}

/// Points of what the shot is about: the objects it speaks of, or all there
/// are.
pub(crate) fn points(names: &Names, spoken: &[&Named]) -> Vec<V3> {
    if !spoken.is_empty() {
        return spoken.iter().flat_map(|n| n.whole.outline()).copied().collect();
    }
    let faces = |b: Aabb| [V3::Y, V3::X, -V3::X, V3::Z, -V3::Z].map(|d| b.center() + d * (b.size() * 0.5));
    shown(names).iter().flat_map(|l| faces(l.it.bounds())).collect()
}

/// Pairs of objects that occupy the same space.
pub fn collisions(names: &Names) -> Vec<Clash> {
    let mut all: Vec<_> = shown(names).into_iter().filter(|l| !l.it.blends).map(|l| (l.name, l.it.solid)).collect();
    all.sort_by(|a, b| a.1.bounds.lo.x.total_cmp(&b.1.bounds.lo.x));
    let mut out = vec![];
    let mut tests = 0;
    for (i, (a, x)) in all.iter().enumerate() {
        for (b, y) in all[i + 1..].iter().take_while(|(_, y)| y.bounds.lo.x < x.bounds.hi.x) {
            let both = Aabb::new(x.bounds.lo.max(y.bounds.lo), x.bounds.hi.min(y.bounds.hi));
            let size = both.size();
            // Objects that merely touch are resting on each other.
            let touch = 0.02 * x.bounds.size().max_comp().min(y.bounds.size().max_comp());
            if size.x.min(size.y).min(size.z) < touch.min(0.25) || tests == MOST_TESTS {
                continue;
            }
            tests += 1;
            // What lies below a thing's own ground is let into its support.
            let ground = x.origin.y.max(y.origin.y);
            let mut rng = Rng::new(7);
            let any = (0..400).map(|_| both.lo + v3(rng.f() * size.x, rng.f() * size.y, rng.f() * size.z));
            let hits: Vec<V3> = any.filter(|p| p.y > ground && within(x, *p) && within(y, *p)).collect();
            if hits.len() > 4 {
                let mut shared = Aabb::EMPTY;
                hits.iter().for_each(|p| shared.grow(*p));
                let s = shared.size();
                let (deep, along) = [(s.x, "x"), (s.y, "y"), (s.z, "z")].into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).expect("three axes");
                out.push(Clash { a: a.clone(), b: b.clone(), deep, along });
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
fn within(s: &Solid, p: V3) -> bool {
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

/// Where the ray through column `x` and row `y` of `w` by `h` goes.
pub(crate) fn direction(cam: &Camera, x: f32, y: f32, w: usize, h: usize) -> V3 {
    let k = cam.half_width() * 2.0 / w as f32;
    let m = &cam.xf[0];
    (m.x * ((x - w as f32 * 0.5) * k) + m.y * ((h as f32 * 0.5 - y) * k) - m.z).norm()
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

/// Does the way from `o` along `d` lead through a box?
pub(crate) fn crosses(b: &Aabb, o: V3, d: V3) -> bool {
    let (mut near, mut far) = (0.0f32, f32::INFINITY);
    for (lo, hi, o, d) in [(b.lo.x, b.hi.x, o.x, d.x), (b.lo.y, b.hi.y, o.y, d.y), (b.lo.z, b.hi.z, o.z, d.z)] {
        let (a, b) = ((lo - o) / d, (hi - o) / d);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    near <= far * 1.0001 + 1e-3
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};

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
    fn groups_do_not_collide_with_their_parts() {
        let s = survey("g = group\n  a = box 4 at -5,0\n  b = box 4 at 5,0\ncamera on g");
        assert!(s.collisions.is_empty(), "{:?}", s.collisions);
        assert_eq!(s.sights.len(), 3);
    }
}
