//! What the camera sees, in words: where each named object sits in the
//! picture, how large it is, how much of it is hidden and how sharp. Most
//! mistakes of layout and framing show here, without rendering a picture.

use crate::build::{Named, Names, GROUP};
use crate::group::Solid;
use em_base::hash::Rng;
use em_base::{v3, Aabb, V3};
use em_geo::{Placed, Ray, World};
use em_scene::{Camera, Scene};

/// Rays across the picture; enough to tell a tenth from a fifth.
const COLUMNS: usize = 128;

/// One object as it appears.
#[derive(Clone, Debug)]
pub struct Sight {
    pub name: String,
    /// Width, height and depth, cm.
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
    /// Edges of the picture it runs into.
    pub fn cut(&self) -> Vec<&'static str> {
        let e = 1.2 / COLUMNS as f32;
        let sides = [(self.left < e, "left"), (self.right > 1.0 - e, "right"), (self.top < e, "top"), (self.bottom > 1.0 - e, "bottom")];
        sides.into_iter().filter(|s| s.0).map(|s| s.1).collect()
    }
}

/// Objects in the picture of `scene`, largest first.
pub fn sights(scene: &Scene, names: &Names, aspect: f32) -> Vec<Sight> {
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
    let mut out: Vec<Sight> = distinct(names)
        .into_iter()
        .filter_map(|(name, n)| {
            let (mut seen, mut all) = (0, 0);
            let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
            let mut blur = f32::INFINITY;
            for (k, d) in rays.iter().enumerate() {
                if !crosses(&n.solid.bounds, eye, *d) {
                    continue;
                }
                let Some(t) = n.solid.cast(eye, *d) else { continue };
                all += 1;
                (left, right) = (left.min(k % w), right.max(k % w + 1));
                (top, bottom) = (top.min(k / w), bottom.max(k / w + 1));
                if t < first[k] * 1.0005 + 1e-3 {
                    seen += 1;
                    let depth = t * -cam.xf[0].z.dot(*d);
                    blur = blur.min(cam.pupil() * (1.0 / depth - 1.0 / cam.focus[0]).abs() / cam.half_width());
                }
            }
            if all == 0 {
                return None;
            }
            Some(Sight {
                name,
                size: n.solid.bounds.size(),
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

/// Pairs of objects that occupy the same space, with the depth of the overlap.
pub fn collisions(names: &Names) -> Vec<(String, String)> {
    let all: Vec<_> = distinct(names).into_iter().filter(|(_, n)| !n.blends).collect();
    let mut out = vec![];
    for (i, (a, x)) in all.iter().enumerate() {
        for (b, y) in &all[i + 1..] {
            let (p, q) = (x.solid.bounds, y.solid.bounds);
            let both = Aabb::new(p.lo.max(q.lo), p.hi.min(q.hi));
            let size = both.size();
            // Objects that merely touch are resting on each other.
            if size.x.min(size.y).min(size.z) < 0.25 {
                continue;
            }
            let mut rng = Rng::new(7);
            let hits = (0..240)
                .filter(|_| {
                    let p = both.lo + v3(rng.f() * size.x, rng.f() * size.y, rng.f() * size.z);
                    within(&x.solid, p) && within(&y.solid, p)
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

/// Is `p` inside the closed surface of `s`? Counts crossings along a ray.
fn within(s: &Solid, p: V3) -> bool {
    let d = v3(0.271, 0.913, 0.305).norm();
    let (mut o, mut n) = (p, 0);
    while let Some(t) = s.cast(o, d) {
        n += 1;
        if n > 64 {
            break;
        }
        o += d * (t + 1e-3);
    }
    n % 2 == 1
}

/// Each object once, in a fixed order; scenery and groups that were given no
/// name left out.
fn distinct(names: &Names) -> Vec<(String, &Named)> {
    let shown = |n: &Named| !n.solid.group.set && !n.solid.bounds.is_empty() && *n.name != *GROUP;
    let mut v: Vec<(&String, &Named)> = names.iter().filter(|(_, n)| shown(n)).collect();
    v.sort_by(|a, b| (&a.1.name, a.0).cmp(&(&b.1.name, b.0)));
    let mut out: Vec<(String, &Named)> = vec![];
    for (_, n) in v {
        // One object is entered under its kind, its name and as the latest.
        if !out.iter().any(|(_, o)| o.name == n.name && o.solid.bounds == n.solid.bounds) {
            out.push((n.name.to_string(), n));
        }
    }
    out
}

fn direction(cam: &Camera, x: f32, y: f32, w: usize, h: usize) -> V3 {
    let k = cam.half_width() * 2.0 / w as f32;
    let m = &cam.xf[0];
    (m.x * ((x - w as f32 * 0.5) * k) + m.y * ((h as f32 * 0.5 - y) * k) - m.z).norm()
}

fn crosses(b: &Aabb, o: V3, d: V3) -> bool {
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
        let s = survey("a = box 10 at 0,0\nshot 2s\n  camera 50mm still level on a fill 50%");
        let a = &s.sights[0];
        assert_eq!((a.name.as_str(), a.place().as_str()), ("a", "centre"));
        assert!((0.4..0.6).contains(&a.height()), "{a:?}");
        assert!(a.hidden < 0.05 && a.cut().is_empty() && a.blur < 1.0, "{a:?}");
    }

    #[test]
    fn hidden_and_overlapping_objects_are_noticed() {
        let s = survey("a = box 10 at 0,0\nb = box 4 at 0,-20\nc = ball 4 at 6,0\nshot 2s\n  camera 85mm still level on a fill 40%");
        let get = |n: &str| s.sights.iter().find(|s| s.name == n).unwrap().hidden;
        assert!(get("b") > 0.9 && get("a") < 0.6);
        assert_eq!(s.collisions, [("a".to_string(), "c".to_string())]);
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
