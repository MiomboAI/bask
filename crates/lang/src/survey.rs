//! What the camera sees, in words: where each named object sits in the
//! picture, how large it is, how much of it is hidden and how sharp. Most
//! mistakes of layout and framing show here, without rendering a picture.

use crate::build::{Named, Names, GROUP};
use crate::group::{Group, Solid};
use em_base::hash::Rng;
use em_base::{v3, Aabb, V3};
use em_geo::{Placed, Ray, World};
use em_scene::{Camera, Scene};
use std::collections::HashMap;
use std::rc::Rc;

/// Rays across the picture; enough to tell a tenth from a fifth.
const COLUMNS: usize = 128;
/// Up to this many objects of one name are reported one by one.
const APART: usize = 3;
/// Pairs of objects looked at closely.
const MOST_TESTS: usize = 400;

/// One object as it appears.
#[derive(Clone, Debug)]
pub struct Sight {
    pub name: String,
    /// What it is, whatever it is called, and how many of these: 3 of `apple`
    /// for `fruit = row 3 apple`.
    pub kind: String,
    pub count: usize,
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

/// What the report has a line for: an object, or all copies of one.
pub(crate) struct Listed {
    pub name: String,
    pub kind: Rc<str>,
    pub count: usize,
    pub solid: Rc<Solid>,
}

/// Those of the `things` that are in the picture of `scene`, largest first.
pub(crate) fn sights(scene: &Scene, things: &[Listed], aspect: f32) -> Vec<Sight> {
    let world = World::new(scene.items.iter().map(|i| Placed::new(i.shape.clone(), i.xf[0], i.xf[0])).collect());
    let cam = &scene.camera;
    let (w, h) = (COLUMNS, (COLUMNS as f32 / aspect) as usize);
    let rays: Vec<V3> = (0..w * h).map(|k| direction(cam, (k % w) as f32 + 0.5, (k / w) as f32 + 0.5, w, h)).collect();
    let eye = cam.xf[0].o;
    let first: Vec<f32> = rays
        .iter()
        .map(|d| {
            // Lights standing in the picture do not hide anything.
            let mut from = 0.0;
            loop {
                let hit = world.hit(Ray { o: eye, d: *d, tmin: from, tmax: f32::INFINITY }, 0.0);
                match scene.items.get(hit.item as usize) {
                    Some(i) if i.off_camera => from = hit.t + 1e-3,
                    _ => return hit.t,
                }
            }
        })
        .collect();
    let mut out: Vec<Sight> = things
        .iter()
        .filter_map(|Listed { name, kind, count, solid }| {
            let (mut seen, mut all) = (0, 0);
            let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
            let mut blur = f32::INFINITY;
            for (k, d) in rays.iter().enumerate() {
                if !crosses(&solid.bounds, eye, *d) {
                    continue;
                }
                let Some(t) = solid.cast(eye, *d) else { continue };
                all += 1;
                (left, right) = (left.min(k % w), right.max(k % w + 1));
                (top, bottom) = (top.min(k / w), bottom.max(k / w + 1));
                if t < first[k] * 1.0005 + 1e-3 {
                    seen += 1;
                    blur = blur.min(spread(cam, t * -cam.xf[0].z.dot(*d)));
                }
            }
            if all == 0 {
                return None;
            }
            Some(Sight {
                name: name.clone(),
                kind: kind.to_string(),
                count: *count,
                at: solid.bounds.center(),
                size: solid.bounds.size(),
                area: all as f32 / (w * h) as f32,
                hidden: 1.0 - seen as f32 / all as f32,
                left: left as f32 / w as f32,
                right: right as f32 / w as f32,
                top: top as f32 / h as f32,
                bottom: bottom as f32 / h as f32,
                blur: if seen > 0 { blur * 1000.0 } else { 0.0 },
            })
        })
        .collect();
    out.sort_by(|a, b| b.area.total_cmp(&a.area).then(a.name.cmp(&b.name)));
    out
}

/// Objects of which none of the `seen` shows anything: they are outside of the
/// picture or behind something. What carries or holds a thing that shows is
/// not missed.
pub fn missed(names: &Names, seen: &[&Sight]) -> Vec<String> {
    let shows = |l: &Listed| seen.iter().any(|s| s.name == l.name && s.shows());
    let (shown, lost): (Vec<_>, Vec<_>) = listed(names).into_iter().partition(shows);
    let below = |b: &Aabb, c: V3| (b.lo.x..=b.hi.x).contains(&c.x) && (b.lo.z..=b.hi.z).contains(&c.z);
    let carries = |b: &Aabb| shown.iter().any(|l| below(b, l.solid.bounds.center()));
    lost.into_iter().filter(|l| !carries(&l.solid.bounds)).map(|l| l.name).collect()
}

/// Pairs of objects that occupy the same space.
pub fn collisions(names: &Names) -> Vec<(String, String)> {
    let mut all: Vec<_> = numbered(names).into_iter().filter(|(_, n)| !n.blends).map(|(label, n)| (label, &n.solid)).collect();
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
            let hits = (0..400)
                .filter(|_| {
                    let p = both.lo + v3(rng.f() * size.x, rng.f() * size.y, rng.f() * size.z);
                    p.y > ground && within(x, p) && within(y, p)
                })
                .count();
            if hits > 4 {
                out.push((a.clone(), b.clone()));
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

/// Tells things of one name apart: `box`, `box 2`.
#[derive(Default)]
pub(crate) struct Labels(HashMap<String, usize>);

impl Labels {
    pub fn next(&mut self, name: &str) -> String {
        let k = self.0.entry(name.into()).or_default();
        *k += 1;
        if *k == 1 { name.into() } else { format!("{name} {k}") }
    }
}

/// Every object that is there to be looked at, under a name of its own.
/// Scenery is left out, and so are groups without a name.
pub(crate) fn numbered(names: &Names) -> Vec<(String, &Named)> {
    let shown = |n: &&Named| !n.solid.group.set && !n.solid.bounds.is_empty() && *n.name != *GROUP;
    let mut labels = Labels::default();
    names.values().filter(shown).map(|n| (labels.next(&n.name), n)).collect()
}

/// The same, with the many copies of one thing taken together: `box x19`.
pub(crate) fn listed(names: &Names) -> Vec<Listed> {
    let mut kinds: Vec<Vec<(String, &Named)>> = vec![];
    for (label, n) in numbered(names) {
        match kinds.iter_mut().find(|k| k[0].1.name == n.name) {
            Some(k) => k.push((label, n)),
            None => kinds.push(vec![(label, n)]),
        }
    }
    let one = |(name, n): (String, &Named)| Listed { name, kind: n.kind.clone(), count: n.count(), solid: n.solid.clone() };
    let together = |all: Vec<(String, &Named)>| {
        if all.len() <= APART {
            return all.into_iter().map(one).collect();
        }
        let mut g = Group::default();
        all.iter().for_each(|(_, n)| g.append(&n.solid.group, 0));
        let (name, kind) = (format!("{} x{}", all[0].0, all.len()), all[0].1.kind.clone());
        vec![Listed { name, kind, count: all.iter().map(|n| n.1.count()).sum(), solid: Solid::new(g) }]
    };
    kinds.into_iter().flat_map(together).collect()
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
        assert_eq!(s.collisions, [("a".to_string(), "c".to_string())]);
    }

    #[test]
    fn what_never_gets_into_the_picture_is_missed() {
        let s = survey("a = box 10 at 0,0\nb = box 4 at 0,-20\nc = box 4 at 90,0\nd = ball 3 at -60+t*30,20\nshot 4s\n  camera 85mm still level front on a fill 40%");
        assert_eq!(s.missed, ["b", "c"]);
        let s = survey("table oak\n  bowl\n    a = ball 3\n  b = ball 3 at 30,0\ncamera close on a");
        assert_eq!(s.missed, ["b"]);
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
        assert_eq!(s.collisions, [("wheel".to_string(), "wheel 2".to_string())]);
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
