//! The tightest body without a dent around any number of points [Barber and
//! others 1996].
//!
//! It begins as four of them. Whatever lies outside of it is shared out among the
//! faces that see it, and one after the other each face takes in the farthest of
//! its points: the faces that this one sees go, and new ones join it to their rim.

use crate::mesh::Mesh;
use crate::shapes::CREASE;
use em_base::V3;
use std::collections::HashMap;

/// What stands out by less than this share of the whole does not stand out.
const FLAT: f64 = 1e-6;

type P3 = [f64; 3];

fn sub(a: P3, b: P3) -> P3 {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dot(a: P3, b: P3) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}
fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// A triangle of the body as it is so far.
struct Face {
    at: [usize; 3],
    /// The faces beyond its sides, the first of which runs from its first corner to
    /// the second.
    beside: [usize; 3],
    /// Where it looks, and how far out it lies.
    way: P3,
    off: f64,
    /// Points that it sees, and the last one that has been found to see it.
    sees: Vec<usize>,
    seen: usize,
    gone: bool,
}

struct Hull {
    p: Vec<P3>,
    faces: Vec<Face>,
    /// How far something has to stand out.
    off: f64,
}

/// The hull of these points, or None if they all lie in one plane.
pub fn hull(points: &[V3]) -> Option<Mesh> {
    let from = points.iter().fold(V3::ZERO, |s, p| s + *p) / points.len().max(1) as f32;
    let p: Vec<P3> = points.iter().map(|p| [p.x - from.x, p.y - from.y, p.z - from.z].map(f64::from)).collect();
    let mut all = Hull::begin(p)?;
    let mut k = 0;
    while k < all.faces.len() {
        if !all.faces[k].gone {
            while let Some(far) = all.farthest(k) {
                if all.take_in(k, far) {
                    break;
                }
                // Rounding has left no clean rim: it is as good as in it.
                all.faces[k].sees.retain(|&i| i != far);
            }
        }
        k += 1;
    }
    let mut m = Mesh::default();
    let mut to = HashMap::new();
    for f in all.faces.iter().filter(|f| !f.gone) {
        let tri = f.at.map(|i| *to.entry(i).or_insert_with(|| m.push(points[i], V3::Y, [points[i].x, points[i].z])));
        m.tri.push(tri);
    }
    m.smooth(CREASE);
    Some(m)
}

impl Hull {
    /// The four points that lie farthest apart, one after the other.
    fn begin(p: Vec<P3>) -> Option<Hull> {
        let most = |far: &dyn Fn(P3) -> f64| (0..p.len()).max_by(|&i, &j| far(p[i]).total_cmp(&far(p[j])));
        let a = most(&|q| -q[0])?;
        let b = most(&|q| dot(sub(q, p[a]), sub(q, p[a])))?;
        let long = sub(p[b], p[a]);
        let size = dot(long, long).sqrt();
        let beside = |q: P3| {
            let n = cross(long, sub(q, p[a]));
            dot(n, n).sqrt() / size.max(1e-30)
        };
        let c = most(&beside)?;
        let way = cross(long, sub(p[c], p[a]));
        let unit = 1.0 / dot(way, way).sqrt().max(1e-30);
        let over = |q: P3| dot(way, sub(q, p[a])) * unit;
        let d = most(&|q| over(q).abs())?;
        let off = FLAT * size;
        if size == 0.0 || beside(p[c]) <= off || over(p[d]).abs() <= off {
            return None;
        }
        let (b, c) = if over(p[d]) > 0.0 { (c, b) } else { (b, c) };
        let mut all = Hull { p, faces: vec![], off };
        for (at, beside) in [([a, b, c], [1, 2, 3]), ([b, a, d], [0, 3, 2]), ([c, b, d], [0, 1, 3]), ([a, c, d], [0, 2, 1])] {
            all.add(at, beside);
        }
        let rest = (0..all.p.len()).collect();
        all.share(rest, 0);
        Some(all)
    }

    fn add(&mut self, at: [usize; 3], beside: [usize; 3]) {
        let [a, b, c] = at.map(|i| self.p[i]);
        let way = cross(sub(b, a), sub(c, a));
        let way = way.map(|v| v / dot(way, way).sqrt().max(1e-300));
        self.faces.push(Face { at, beside, way, off: dot(way, a), sees: vec![], seen: usize::MAX, gone: false });
    }

    fn height(&self, f: usize, p: usize) -> f64 {
        dot(self.faces[f].way, self.p[p]) - self.faces[f].off
    }

    /// How far point `p` is from the line through these two.
    fn beyond(&self, (a, b): (usize, usize), p: usize) -> f64 {
        let way = sub(self.p[b], self.p[a]);
        let n = cross(way, sub(self.p[p], self.p[a]));
        (dot(n, n) / dot(way, way).max(1e-300)).sqrt()
    }

    /// Give each of these points to the face from number `first` on that it stands
    /// highest over, if it does.
    fn share(&mut self, points: Vec<usize>, first: usize) {
        for i in points {
            let high = (first..self.faces.len()).map(|f| (self.height(f, i), f)).max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, f)) = high.filter(|h| h.0 > self.off) {
                self.faces[f].sees.push(i);
            }
        }
    }

    fn farthest(&self, f: usize) -> Option<usize> {
        self.faces[f].sees.iter().copied().max_by(|&i, &j| self.height(f, i).total_cmp(&self.height(f, j)))
    }

    /// Put point `p`, which face `from` sees, on the body, unless the faces that go
    /// for it have no simple rim.
    fn take_in(&mut self, from: usize, p: usize) -> bool {
        let (mut seen, mut next, mut sides) = (vec![from], 0, vec![]);
        self.faces[from].seen = p;
        while next < seen.len() {
            let (at, beside) = (self.faces[seen[next]].at, self.faces[seen[next]].beside);
            for (k, g) in beside.into_iter().enumerate() {
                let side = (at[k], at[(k + 1) % 3]);
                let high = self.height(g, p);
                // A face in one plane with it stays, unless what joined the two would
                // be as thin as a hair.
                if high > self.off || high > -self.off && self.beyond(side, p) <= 3.0 * self.off {
                    if self.faces[g].seen != p {
                        self.faces[g].seen = p;
                        seen.push(g);
                    }
                } else {
                    sides.push((side.0, side.1, g));
                }
            }
            next += 1;
        }
        // What was reached another way is no longer beyond a side. The rim goes around
        // once, and through every corner of it once.
        sides.retain(|s| self.faces[s.2].seen != p);
        let rim: HashMap<usize, (usize, usize)> = sides.iter().map(|s| (s.0, (s.1, s.2))).collect();
        let Some(&(start, ..)) = sides.first() else { return false };
        let mut around = vec![];
        let mut at = start;
        while let Some(&(to, g)) = rim.get(&at).filter(|_| around.len() < rim.len()) {
            around.push((at, to, g));
            at = to;
            if at == start {
                break;
            }
        }
        if at != start || around.len() != sides.len() {
            return false;
        }
        let (first, n) = (self.faces.len(), around.len());
        for (k, &(a, b, g)) in around.iter().enumerate() {
            self.add([a, b, p], [g, first + (k + 1) % n, first + (k + n - 1) % n]);
            let back = self.faces[g].at.iter().position(|&i| i == b).expect("they share this side");
            self.faces[g].beside[back] = first + k;
        }
        let mut loose = vec![];
        for f in seen {
            self.faces[f].gone = true;
            loose.append(&mut self.faces[f].sees);
        }
        self.share(loose, first);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::{closed, volume};
    use crate::shapes;
    use em_base::{hash::Rng, v3, Xf};
    use std::f32::consts::PI;

    fn at(m: &Mesh, x: f32, y: f32, z: f32) -> Vec<V3> {
        m.p.iter().map(|p| *p + v3(x, y, z)).collect()
    }

    #[test]
    fn it_has_the_volume_of_what_it_should_be() {
        let ball = shapes::sphere(1.0, 96);
        let block = shapes::rounded_box(v3(2.0, 2.0, 2.0), 0.0, 1);
        for (name, points, want, tris) in [
            ("a block", at(&block, 0.0, 0.0, 0.0), 8.0, 12),
            ("two blocks", [at(&block, 0.0, 0.0, 0.0), at(&block, 3.0, 0.0, 0.0)].concat(), 20.0, 12),
            ("a capsule", [at(&ball, 0.0, 0.0, 0.0), at(&ball, 5.0, 1.0, 2.0)].concat(), PI * (4.0 / 3.0 + 30f32.sqrt()), usize::MAX),
            ("a tent", [at(&block, 0.0, 0.0, 0.0), vec![v3(0.0, 5.0, 0.0)]].concat(), 8.0 + 4.0, 10 + 4),
        ] {
            let m = hull(&points).unwrap();
            assert!(closed(&m) && m.tri.len() <= tris, "{name}: {}", m.tri.len());
            assert!((volume(&m) / want - 1.0).abs() < 4e-3, "{name}: {} instead of {want}", volume(&m));
        }
        assert!(hull(&[V3::ZERO, V3::X, V3::Y, v3(3.0, 2.0, 0.0)]).is_none() && hull(&[]).is_none());
    }

    /// Points on a lattice, of which many lie in one plane or on one line, and
    /// others anywhere.
    #[test]
    fn nothing_stands_out_of_it() {
        let mut r = Rng::new(5);
        for k in 0..200 {
            let round = |v: f32| if k % 2 == 0 { (v * 3.0).round() } else { v * 3.0 };
            let turn = Xf::rotate(v3(1.0, 2.0, 3.0).norm(), if k % 4 < 2 { 0.0 } else { 0.3 });
            let n = 5 + r.u32() as usize % 120;
            let points: Vec<V3> = (0..n).map(|_| turn.point(v3(r.range(-1.0, 1.0), r.range(-1.0, 1.0), r.range(-1.0, 1.0)).map(round))).collect();
            let Some(m) = hull(&points) else { continue };
            assert!(closed(&m) && volume(&m) > 0.0, "{k} is open");
            for t in 0..m.tri.len() {
                let (a, n) = (m.p[m.tri[t][0] as usize], m.face_normal(t, 0.0).norm());
                let out = points.iter().map(|p| (*p - a).dot(n)).fold(0.0, f32::max);
                assert!(out < 3e-5, "{k}: a point stands out by {out}");
            }
        }
    }
}
