//! From where a picture is taken, and what of it lands where.

use crate::clip::{clipped, Point};
use crate::ink::Depth;
use crate::piece::Corner;
use crate::raster::Raster;
use em_base::{Aabb, Xf, LANES, V3, V3x8};
use em_geo::Mesh;
use em_scene::Camera;

/// Nothing nearer than this is painted, cm.
const NEAR: f32 = 0.1;
/// Corners up to so many pixels away have their places told exactly enough; triangles that reach farther are cut
/// at the edge of the picture first.
const FAR: f32 = 8192.0;
/// By how much the way that a surface faces at the fourth corner of a piece may differ from what the other three
/// say: too little to be seen.
const BEND: f32 = 0.04;

#[derive(Copy, Clone, Debug)]
pub struct View {
    /// World to eye, which looks along -z and has y up.
    pub eye: Xf,
    pub lines: Lines,
}

/// How the lines of sight run.
#[derive(Copy, Clone, Debug)]
pub enum Lines {
    /// Through one point: half the width of the picture at unit distance.
    Meeting(f32),
    /// Side by side: half the width of the picture in cm, and how far away the farthest thing is.
    Parallel(f32, f32),
}

impl View {
    /// What the camera of a film sees when the shutter opens, through a lens without faults.
    pub fn of(camera: &Camera) -> View {
        View { eye: camera.xf[0].inverse(), lines: Lines::Meeting(camera.half_width()) }
    }

    /// How far a step between two pixels has to go to be an edge.
    pub(crate) fn depth(&self, w: usize) -> Depth {
        match self.lines {
            Lines::Meeting(half) => Depth { share: 2.0 * half / w as f32, more: 0.0 },
            Lines::Parallel(half, _) => Depth { share: 0.0, more: 2.0 * half / w as f32 },
        }
    }

    /// Whether any of a box, in the space of the eye, can be in a picture of this shape.
    fn sees(&self, b: &Aabb, high: f32) -> bool {
        // Behind each side of the picture lie the points whose sum is less than nothing.
        let sides = self.sides(high);
        let corners = b.corners();
        sides.iter().all(|s| corners.iter().any(|p| s.0.dot(*p) + s.1 >= 0.0))
    }

    /// The planes that bound what is seen: the way inwards and how far they are from the eye.
    pub(crate) fn sides(&self, high: f32) -> [(V3, f32); 5] {
        // A little wider than the picture, so that no cut shows in it.
        const ROOM: f32 = 1.02;
        let v = V3::new;
        match self.lines {
            Lines::Meeting(half) => {
                let (x, y) = (half * ROOM, half * high * ROOM);
                [(v(0.0, 0.0, -1.0), -NEAR), (v(1.0, 0.0, -x), 0.0), (v(-1.0, 0.0, -x), 0.0), (v(0.0, 1.0, -y), 0.0), (v(0.0, -1.0, -y), 0.0)]
            }
            Lines::Parallel(half, far) => {
                let (x, y) = (half * ROOM, half * high * ROOM);
                [(v(0.0, 0.0, 1.0), far), (v(1.0, 0.0, 0.0), x), (v(-1.0, 0.0, 0.0), x), (v(0.0, 1.0, 0.0), y), (v(0.0, -1.0, 0.0), y)]
            }
        }
    }
}

/// Which sides of a surface are to be painted.
#[derive(Copy, Clone)]
struct Sides {
    /// It is mirrored: its front is where its back was.
    turned: bool,
    /// What faces away is painted too.
    both: bool,
}

/// The picture of a view: which place in it a point of the eye's space has.
#[derive(Copy, Clone)]
pub(crate) struct Plate {
    view: View,
    /// Its middle, and pixels per unit.
    middle: [f32; 2],
    scale: f32,
    high: f32,
    depth: Depth,
}

impl Plate {
    pub fn new(view: View, w: usize, h: usize) -> Plate {
        let half = match view.lines {
            Lines::Meeting(half) | Lines::Parallel(half, _) => half,
        };
        Plate { view, middle: [w as f32 * 0.5, h as f32 * 0.5], scale: w as f32 * 0.5 / half, high: h as f32 / w as f32, depth: view.depth(w) }
    }

    /// Where eight points are, and how near. Those behind the eye have a nearness below nothing.
    #[inline(always)]
    fn place(&self, p: V3x8) -> V3x8 {
        let near = match self.view.lines {
            Lines::Meeting(_) => -p.z.recip(),
            Lines::Parallel(_, far) => p.z + far,
        };
        let k = match self.view.lines {
            Lines::Meeting(_) => near * self.scale,
            Lines::Parallel(..) => em_base::Fx8::splat(self.scale),
        };
        V3x8::new(p.x.mul_add(k, em_base::Fx8::splat(self.middle[0])), (-p.y).mul_add(k, em_base::Fx8::splat(self.middle[1])), near)
    }

    /// Take the surface of `mesh`, which `place` puts into the world; `number` tells what each part of it goes by, and `both`
    /// whether what faces away can be seen too.
    pub fn take(&self, mesh: &Mesh, place: &Xf, number: impl Fn(u8) -> Option<u32>, both: bool, to: &mut Raster) {
        let m = self.view.eye * *place;
        let sides = Sides { turned: m.det() < 0.0, both };
        let back = m.inverse();
        let base = to.corners.len();
        to.corners.resize(base + mesh.p.len().next_multiple_of(LANES), Corner::default());
        let axes = [m.x, m.y, m.z, m.o].map(V3x8::splat);
        let across = [back.x, back.y, back.z].map(V3x8::splat);
        for (k, eight) in to.corners[base..].chunks_exact_mut(LANES).enumerate() {
            let ids: [u32; LANES] = std::array::from_fn(|l| (k * LANES + l).min(mesh.p.len() - 1) as u32);
            let (p, n) = (V3x8::load_at(&mesh.p, &ids), V3x8::load_at(&mesh.n, &ids));
            let there = axes[0] * p.x + axes[1] * p.y + axes[2] * p.z + axes[3];
            let at = self.place(there);
            let faces = V3x8::new(across[0].dot(n), across[1].dot(n), across[2].dot(n)).norm();
            let (x, y, near, right, up) = (at.x.to_array(), at.y.to_array(), at.z.to_array(), faces.x.to_array(), faces.y.to_array());
            for (l, c) in eight.iter_mut().enumerate() {
                *c = Corner { x: x[l], y: y[l], near: near[l], right: right[l], up: up[l] };
            }
        }
        let mut slot = (0, number(0));
        let mut t = 0;
        while t < mesh.tri.len() {
            let own = mesh.slot_of(t);
            if own != slot.0 {
                slot = (own, number(own));
            }
            let [a, b, c] = mesh.tri[t];
            // Most meshes are made of pieces with four corners, given as two triangles one after the other.
            let d = mesh.tri.get(t + 1).filter(|n| n[0] == a && n[1] == c && mesh.slot_of(t + 1) == own).map(|n| n[2]);
            t += 1;
            let Some(number) = slot.1 else { continue };
            if let Some(d) = d.filter(|&d| self.fits([a, b, c, d].map(|k| &to.corners[base + k as usize]))) {
                t += 1;
                self.add([a, b, c, d].map(|k| base as u32 + k), 4, (mesh, &m), base, sides, number, to);
            } else {
                self.add([a, b, c, c].map(|k| base as u32 + k), 3, (mesh, &m), base, sides, number, to);
            }
        }
    }

    /// Whether four corners bound one piece that is all but flat and bulges nowhere inwards.
    #[inline(always)]
    fn fits(&self, [a, b, c, d]: [&Corner; 4]) -> bool {
        let area = |p: &Corner, q: &Corner, r: &Corner| (q.x - p.x) * (r.y - p.y) - (r.x - p.x) * (q.y - p.y);
        let (abc, acd, abd, bcd) = (area(a, b, c), area(a, c, d), area(a, b, d), area(b, c, d));
        let turns = if abc > 0.0 { abc.min(acd).min(abd).min(bcd) > 0.0 } else { abc.max(acd).max(abd).max(bcd) < 0.0 };
        if !turns || a.near.min(b.near).min(c.near).min(d.near) <= 0.0 {
            return false;
        }
        // Where the fourth one would be if it lay in the plane of the others.
        let (s, t) = (-acd / abc, abd / abc);
        let off = |get: fn(&Corner) -> f32| (get(a) + s * (get(b) - get(a)) + t * (get(c) - get(a)) - get(d)).abs();
        let pixel = self.depth.share * d.near + self.depth.more;
        off(|c| c.near) < 0.5 * pixel && off(|c| c.right).max(off(|c| c.up)) < BEND
    }

    /// Hand on a piece with so many corners, or what of it is in the picture.
    #[inline(always)]
    fn add(&self, all: [u32; 4], count: usize, (mesh, m): (&Mesh, &Xf), base: usize, sides: Sides, number: u32, to: &mut Raster) {
        let q = all.map(|k| to.corners[k as usize]);
        let least = |get: fn(&Corner) -> f32| get(&q[0]).min(get(&q[1])).min(get(&q[2])).min(get(&q[3]));
        let most = |get: fn(&Corner) -> f32| get(&q[0]).max(get(&q[1])).max(get(&q[2])).max(get(&q[3]));
        let (left, right, top, low) = (least(|c| c.x), most(|c| c.x), least(|c| c.y), most(|c| c.y));
        if least(|c| c.near) <= 0.0 || left.min(top) < -FAR || right.max(low) > FAR {
            let whole: Vec<Point> = all[..count].iter().map(|&k| {
                let c = &to.corners[k as usize];
                Point { p: m.point(mesh.p[k as usize - base]), right: c.right, up: c.up }
            }).collect();
            let first = to.corners.len() as u32;
            let cut = clipped(&whole, &self.view.sides(self.high));
            to.corners.extend(cut.iter().map(|q| self.corner(q)));
            for k in (2..cut.len() as u32).step_by(2) {
                let last = (k + 1).min(cut.len() as u32 - 1);
                self.hand([first, first + k - 1, first + k, first + last], sides, number, to);
            }
            return;
        }
        if right < 0.0 || left > self.middle[0] * 2.0 || low < 0.0 || top > self.middle[1] * 2.0 {
            return;
        }
        self.hand(all, sides, number, to);
    }

    /// Hand on a piece that is in the picture, and which side of it one sees.
    #[inline(always)]
    fn hand(&self, all: [u32; 4], sides: Sides, number: u32, to: &mut Raster) {
        let [a, b, c, d] = all.map(|k| &to.corners[k as usize]);
        let area = (c.x - a.x) * (d.y - b.y) - (d.x - b.x) * (c.y - a.y);
        let behind = (area > 0.0) != sides.turned;
        if sides.both || !behind {
            to.add(all, number, behind);
        }
    }

    fn corner(&self, q: &Point) -> Corner {
        let at = self.place(V3x8::splat(q.p)).lane(0);
        Corner { x: at.x, y: at.y, near: at.z, right: q.right, up: q.up }
    }

    /// Whether the eye can be inside of what fills a box that `place` puts into the world.
    pub fn is_in(&self, b: &Aabb, place: &Xf) -> bool {
        let eye = (self.view.eye * *place).inverse();
        let near = V3::splat(NEAR * eye.mean_scale());
        matches!(self.view.lines, Lines::Meeting(_)) && Aabb::new(b.lo - near, b.hi + near).holds(eye.o)
    }

    /// Whether anything of a box in the world can be in the picture, and how near it comes: the eye is at 0 and looks
    /// at what is less.
    pub fn sees(&self, b: &Aabb) -> Option<f32> {
        let b = b.transformed(&self.view.eye);
        (!b.is_empty() && self.view.sees(&b, self.high)).then_some(b.hi.z)
    }
}
