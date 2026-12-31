//! From where a picture is taken, and what of it lands where.

use crate::clip::{clipped, Point};
use crate::ink::Depth;
use crate::piece::{least, most, Corner};
use crate::raster::{Raster, Turn};
use em_base::{Aabb, Fx8, Xf, LANES, V3, V3x8};
use em_geo::Mesh;
use em_scene::Camera;

/// Nothing nearer than this is painted, cm.
const NEAR: f32 = 0.1;
/// Corners up to so many pixels away have their places told exactly enough; triangles that reach farther are cut
/// at the edge of the picture first.
const FAR: f32 = 8192.0;
/// A surface that lies only this share of a pixel from where it should be looks as if it were there.
const UNSEEN: f32 = 0.25;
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

    /// How far from its place, in cm, the surface of something inside of a box may be before anybody sees it in a picture `w` by `h`
    /// pixels large: there is no end to it if nothing of the box is in the picture.
    pub fn leeway(&self, b: &Aabb, w: usize, h: usize) -> f32 {
        let high = h as f32 / w as f32;
        let planes = self.sides(high);
        let corners = b.corners().map(|p| self.eye.point(p));
        let inside = |s: &(V3, f32), p: &V3| s.0.dot(*p) + s.1 >= 0.0;
        if b.is_empty() || planes.iter().any(|s| corners.iter().all(|p| !inside(s, p))) {
            return f32::INFINITY;
        }
        let nearest = |all: &mut dyn Iterator<Item = V3>| all.fold(f32::INFINITY, |near, p| near.min(-p.z));
        let far = match self.lines {
            Lines::Parallel(..) => 1.0,
            _ if b.holds(self.eye.inverse().o) => NEAR,
            _ if planes.iter().all(|s| corners.iter().all(|p| inside(s, p))) => nearest(&mut corners.into_iter()),
            // What of its sides is in the picture.
            _ => nearest(&mut (0..6).flat_map(|k| {
                let (over, [u, v]) = ((k & 1) << (k / 2), [1 << ((k / 2 + 1) % 3), 1 << ((k / 2 + 2) % 3)]);
                let side = [0, u, u | v, v].map(|c| Point { p: corners[over | c], right: 0.0, up: 0.0 });
                clipped(&side, &planes).into_iter().map(|q| q.p)
            })),
        };
        UNSEEN * 2.0 * self.half() / w as f32 * far.max(NEAR)
    }

    /// Whether who looks is on the side to which `way` points of a plane that lies `at` in that direction, or looks along it.
    pub(crate) fn is_before(&self, way: V3, at: f32) -> bool {
        let eye = self.eye.inverse();
        match self.lines {
            Lines::Meeting(_) => way.dot(eye.o) > at,
            Lines::Parallel(..) => way.dot(eye.z) > -1e-3 * way.len(),
        }
    }

    /// Half the width of the picture: at unit distance where the lines of sight meet.
    pub(crate) fn half(&self) -> f32 {
        match self.lines {
            Lines::Meeting(half) | Lines::Parallel(half, _) => half,
        }
    }

    /// What takes a thing around `p` so much farther away, and leaves it where it is in the picture.
    pub fn farther(&self, p: V3, by: f32) -> Xf {
        let away = match self.lines {
            Lines::Meeting(_) => Xf::scale(V3::splat(1.0 + by / self.eye.point(p).len().max(by))),
            Lines::Parallel(..) => Xf::translate(V3::Z * -by),
        };
        self.eye.inverse() * away * self.eye
    }

    /// What takes everything this share of the way nearer, and leaves it where it is in the picture.
    pub(crate) fn nearer(&self, share: f32) -> Xf {
        let nearer = match self.lines {
            Lines::Meeting(_) => Xf::scale(V3::splat(1.0 - share)),
            Lines::Parallel(_, far) => Xf::translate(V3::Z * (share * far)),
        };
        self.eye.inverse() * nearer * self.eye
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
    /// How near its middle is: what is farther away is hidden more often than not.
    middle: f32,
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
        Plate { view, middle: [w as f32 * 0.5, h as f32 * 0.5], scale: w as f32 * 0.5 / view.half(), high: h as f32 / w as f32, depth: view.depth(w) }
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
            Lines::Parallel(..) => Fx8::splat(self.scale),
        };
        V3x8::new(p.x.mul_add(k, Fx8::splat(self.middle[0])), (-p.y).mul_add(k, Fx8::splat(self.middle[1])), near)
    }

    /// Take the surface of `mesh`, which `place` puts into the world; `number` tells what each triangle of it goes by, if it is to be
    /// taken at all, and `both` whether what faces away can be seen too.
    pub fn take(&self, mesh: &Mesh, place: &Xf, number: impl Fn(usize) -> Option<u32>, both: bool, to: &mut Raster) {
        let m = self.view.eye * *place;
        let back = m.inverse();
        let base = to.corners.len();
        to.corners.resize(base + mesh.p.len().next_multiple_of(LANES), Corner::default());
        let axes = [m.x, m.y, m.z, m.o].map(V3x8::splat);
        let across = [back.x, back.y, back.z].map(V3x8::splat);
        let (mut farthest, mut nearest) = (Fx8::splat(f32::MAX), Fx8::zero());
        for (k, eight) in to.corners[base..].chunks_exact_mut(LANES).enumerate() {
            let ids: [u32; LANES] = std::array::from_fn(|l| (k * LANES + l).min(mesh.p.len() - 1) as u32);
            let (p, n) = (V3x8::load_at(&mesh.p, &ids), V3x8::load_at(&mesh.n, &ids));
            let there = axes[0] * p.x + axes[1] * p.y + axes[2] * p.z + axes[3];
            let at = self.place(there);
            (farthest, nearest) = (farthest.min(at.z), nearest.max(at.z));
            let faces = V3x8::new(across[0].dot(n), across[1].dot(n), across[2].dot(n)).norm();
            let (x, y, near, right, up) = (at.x.to_array(), at.y.to_array(), at.z.to_array(), faces.x.to_array(), faces.y.to_array());
            for (l, c) in eight.iter_mut().enumerate() {
                *c = Corner { x: x[l], y: y[l], near: near[l], right: right[l], up: up[l] };
            }
        }
        let sides = Sides { turned: m.det() < 0.0, both, middle: 0.5 * (farthest.least().max(0.0) + nearest.most()) };
        let mut t = 0;
        while t < mesh.tri.len() {
            let (own, [a, b, c]) = (number(t), mesh.tri[t]);
            // Most meshes are made of pieces with four corners, given as two triangles one after the other.
            let d = mesh.tri.get(t + 1).filter(|n| n[0] == a && n[1] == c && number(t + 1) == own).map(|n| n[2]);
            t += 1;
            let Some(own) = own else { continue };
            let first = base as u32;
            let (a, b, c) = (first + a, first + b, first + c);
            if let Some(d) = d.map(|d| first + d).filter(|&d| self.fits(to.between([a, b, c, d]))) {
                t += 1;
                self.add([a, b, c, d], 4, (mesh, &m), base, sides, own, to);
            } else {
                self.add([a, b, c, c], 3, (mesh, &m), base, sides, own, to);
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
        let q = to.between(all);
        let (left, right, top, low) = (least(q, |c| c.x), most(q, |c| c.x), least(q, |c| c.y), most(q, |c| c.y));
        if least(q, |c| c.near) <= 0.0 || left.min(top) < -FAR || right.max(low) > FAR {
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
        let q = to.between(all);
        let [a, b, c, d] = q;
        let area = (c.x - a.x) * (d.y - b.y) - (d.x - b.x) * (c.y - a.y);
        let behind = (area > 0.0) != sides.turned;
        if sides.both || !behind {
            to.add(all, number, if behind { Turn::Last } else if most(q, |c| c.near) < sides.middle { Turn::Second } else { Turn::First });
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

    /// The part of the picture that has all of a box in the world, as far as that is in it: where it begins and ends to the right and
    /// down, in pixels.
    pub fn around(&self, b: &Aabb) -> [[f32; 2]; 2] {
        let corners = b.corners().map(|p| self.view.eye.point(p));
        let at = self.place(V3x8::load_at(&corners, &std::array::from_fn(|l| l as u32)));
        let whole = [[0.0; 2], self.middle.map(|m| 2.0 * m)];
        // What reaches behind the eye can be anywhere.
        if at.z.least() <= 0.0 { whole } else { [[at.x.least(), at.y.least()], [at.x.most(), at.y.most()]] }
    }

    /// Whether anything of a box in the world can be in the picture, and how near it comes: the eye is at 0 and looks
    /// at what is less.
    pub fn sees(&self, b: &Aabb) -> Option<f32> {
        let b = b.transformed(&self.view.eye);
        (!b.is_empty() && self.view.sees(&b, self.high)).then_some(b.hi.z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;
    use em_geo::shapes;

    #[test]
    fn what_is_near_in_a_thing_hides_the_rest_of_it_before_that_costs_anything() {
        // A pipe with 24 sides that is higher than the picture: one sees the outsides of twelve, and would see the insides of the
        // others if those were not before them. Only beside its outline it takes a closer look to tell.
        let pipe = shapes::lathe(&[(9.0, -50.0), (10.0, -50.0), (10.0, 50.0), (9.0, 50.0), (9.0, -50.0)], 24);
        let view = View { eye: Xf::translate(v3(0.0, 0.0, -60.0)), lines: Lines::Meeting(0.5) };
        let mut raster = Raster::new(160, 96);
        Plate::new(view, 160, 96).take(&pipe, &Xf::ID, |_| Some(1), false, &mut raster);
        while raster.band().is_some() {}
        assert!((12..15).contains(&raster.made()), "{}", raster.made());
    }

    #[test]
    fn what_is_taken_farther_away_stays_where_it_is_in_the_picture() {
        let eye = Xf::translate(v3(3.0, 40.0, 90.0)) * Xf::rotate(V3::Y, 0.3) * Xf::rotate(V3::X, -0.4);
        for lines in [Lines::Meeting(0.5), Lines::Parallel(30.0, 60.0)] {
            let view = View { eye: eye.inverse(), lines };
            let plate = Plate::new(view, 640, 360);
            let at = |p: V3| plate.place(V3x8::splat(view.eye.point(p))).to_lanes()[0];
            let p = eye.point(v3(9.0, -4.0, -50.0));
            let there = view.farther(p, 2.0).point(p);
            let (a, b, far) = (at(p), at(there), (there - p).len());
            assert!((a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01 && b.z < a.z && (far - 2.0).abs() < 0.01, "{a:?} {b:?} {far}");
        }
    }

    /// Whatever is in a box, and wherever: moved by as much as it may be off its place it stays where it was in the picture, or
    /// nearly so.
    #[test]
    fn what_is_off_by_less_than_its_leeway_looks_as_if_it_were_in_its_place() {
        let eye = Xf::translate(v3(3.0, 40.0, 90.0)) * Xf::rotate(V3::Y, 0.3) * Xf::rotate(V3::X, -0.4);
        for (lines, small) in [(Lines::Meeting(0.5), 0.1), (Lines::Parallel(30.0, 60.0), 0.5)] {
            let view = View { eye: eye.inverse(), lines };
            let plate = Plate::new(view, 640, 360);
            let at = |p: V3| plate.place(V3x8::splat(view.eye.point(p))).to_lanes()[0];
            let (mut most, mut out) = (0.0f32, 0);
            for k in 0..60 {
                // Boxes ahead of the eye, some of them near, and some beside the picture.
                let c = eye.point(v3((k % 7) as f32 * 12.0 - 36.0, (k % 5) as f32 * 8.0 - 16.0, -20.0 - 9.0 * (k % 11) as f32));
                let b = Aabb::new(c - V3::splat(3.0), c + V3::splat(3.0));
                let leeway = view.leeway(&b, 640, 360);
                if leeway == f32::INFINITY {
                    out += 1;
                    continue;
                }
                for i in 0..64 {
                    let p = b.lo + v3((i % 4) as f32, (i / 4 % 4) as f32, (i / 16) as f32) * 2.0;
                    let V3 { x, y, .. } = at(p);
                    if !(0.0..640.0).contains(&x) || !(0.0..360.0).contains(&y) {
                        continue;
                    }
                    for d in [V3::X, V3::Y, V3::Z].map(|d| at(p + d * leeway)) {
                        most = most.max((d.x - x).hypot(d.y - y));
                    }
                }
            }
            assert!(most < 1.2 * UNSEEN && most > small * UNSEEN && (5..50).contains(&out), "{most} pixels, {out} unseen");
        }
    }
}
