//! A thing as it is seen from far away: made of parts some times larger, and
//! of fewer of them, that cover as much.
//!
//! Every connected part is simplified by itself, always joining the two
//! corners whose loss moves the surface least [Garland and Heckbert 1997].
//! Parts too small to be worth triangles of the new size, such as leaves, are
//! left out in turn, and those that stay grow until they cover the area of all
//! [Cook and others 2007].

use crate::mesh::Mesh;
use em_base::{hash, par, V3};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

/// A part has at least this many triangles.
const LEAST: f32 = 4.0;
/// Share of its area that a part must keep when corners are joined.
const KEPT: f32 = 0.4;
/// Weight of the outline of an open sheet against its surface.
const OUTLINE: f64 = 4.0;
/// How much of its length an edge may cost where nothing else tells which to
/// give up.
const SHORT: f64 = 1e-3;

/// Parts that one thread takes on at a time.
const BATCH: usize = 16;

type Tri = [u32; 3];

impl Mesh {
    /// As if made from triangles `k` times as wide and `k * k` times fewer.
    /// `lot` decides which of the small parts stay.
    pub fn coarser(&self, k: f32, lot: u64) -> Mesh {
        if k <= 1.0 || self.tri.is_empty() {
            return self.clone();
        }
        let area = |t: usize| 0.5 * self.face_normal(t, 0.0).len();
        let parts: Vec<_> = parts(self).into_iter().map(|part| (part.iter().map(|&t| area(t)).sum::<f32>(), part)).collect();
        let sum = |parts: &[(f32, Vec<usize>)]| parts.iter().map(|p| p.0).sum::<f32>();
        // Area of the new triangles, and the least a part must have.
        let unit = (k * k * sum(&parts) / self.tri.len() as f32).max(1e-20);
        let least = LEAST * unit;
        let (small, large): (Vec<_>, Vec<_>) = parts.into_iter().partition(|p| p.0 < least);
        // Triangles that stay, and how many are to be left with what area.
        let mut jobs: Vec<(&[usize], f32, f32)> = large.iter().map(|(own, part)| (&part[..], own / unit, *own)).collect();
        // Small parts in a row that have enough together send one by lot.
        let all = sum(&small);
        let stay = ((all / least).round() as u32).max(large.is_empty() as u32);
        let (share, mut passed, mut sent) = (all / stay.max(1) as f32, 0.0, 0);
        for (own, part) in &small {
            passed += own;
            if sent < stay && passed >= (sent as f32 + hash::unit(hash::combine64(lot, sent as u64) as u32)) * share {
                sent += 1;
                jobs.push((part, LEAST, share));
            }
        }
        let done = par::map(jobs.len().div_ceil(BATCH), |k| {
            let these = &jobs[k * BATCH..((k + 1) * BATCH).min(jobs.len())];
            let made = |&(part, want, area): &(&[usize], f32, f32)| Part::new(self, part).fewer(want as usize).covering(area);
            these.iter().map(made).collect::<Vec<_>>()
        });
        let mut out = Mesh::default();
        done.iter().flatten().for_each(|p| p.append_to(&mut out));
        out
    }
}

/// Triangles that hang together by their edges.
fn parts(m: &Mesh) -> Vec<Vec<usize>> {
    let at = welded(m);
    let mut sides: Vec<(u32, u32, u32)> = vec![];
    for (t, c) in m.tri.iter().enumerate() {
        let [a, b, c] = c.map(|i| at[i as usize]);
        sides.extend([(a, b), (b, c), (c, a)].map(|(a, b)| (a.min(b), a.max(b), t as u32)));
    }
    sides.sort_unstable();
    let mut root: Vec<u32> = (0..m.tri.len() as u32).collect();
    fn find(root: &mut [u32], mut i: u32) -> u32 {
        while root[i as usize] != i {
            root[i as usize] = root[root[i as usize] as usize];
            i = root[i as usize];
        }
        i
    }
    for w in sides.windows(2).filter(|w| (w[0].0, w[0].1) == (w[1].0, w[1].1)) {
        let (a, b) = (find(&mut root, w[0].2), find(&mut root, w[1].2));
        root[a.max(b) as usize] = a.min(b);
    }
    let (mut out, mut which) = (vec![], HashMap::new());
    for t in 0..m.tri.len() {
        let r = find(&mut root, t as u32);
        let i = *which.entry(r).or_insert_with(|| {
            out.push(vec![]);
            out.len() - 1
        });
        out[i].push(t);
    }
    out
}

/// One number for all vertices in the same place.
fn welded(m: &Mesh) -> Vec<u32> {
    let mut seen = HashMap::new();
    let key = |p: &V3| [p.x, p.y, p.z].map(|c| (c + 0.0).to_bits());
    m.p.iter().map(|p| { let n = seen.len() as u32; *seen.entry(key(p)).or_insert(n) }).collect()
}

/// Sum of the squared distances to some planes, by where one is.
#[derive(Copy, Clone, Default)]
struct Loss([f64; 10]);

impl Loss {
    fn plane(n: V3, p: V3, weight: f64) -> Loss {
        let [a, b, c, x, y, z] = [n.x, n.y, n.z, p.x, p.y, p.z].map(|v| v as f64);
        let d = -(a * x + b * y + c * z);
        Loss([a * a, a * b, a * c, a * d, b * b, b * c, b * d, c * c, c * d, d * d].map(|v| v * weight))
    }

    fn add(&mut self, o: &Loss) {
        self.0.iter_mut().zip(o.0).for_each(|(a, b)| *a += b);
    }

    fn at(&self, p: V3) -> f64 {
        let ([x, y, z], q) = ([p.x, p.y, p.z].map(|v| v as f64), &self.0);
        let cross = q[1] * x * y + q[2] * x * z + q[3] * x + q[5] * y * z + q[6] * y + q[8] * z;
        q[0] * x * x + q[4] * y * y + q[7] * z * z + 2.0 * cross + q[9]
    }
}

/// Corner `from` might move to `to`, as things stood when it was `noted`.
struct Join {
    cost: f64,
    from: u32,
    to: u32,
    noted: [u32; 2],
}

impl Ord for Join {
    fn cmp(&self, o: &Join) -> Ordering {
        // The cheapest is the greatest.
        o.cost.total_cmp(&self.cost).then_with(|| (o.from, o.to).cmp(&(self.from, self.to)))
    }
}
impl PartialOrd for Join {
    fn partial_cmp(&self, o: &Join) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl PartialEq for Join {
    fn eq(&self, o: &Join) -> bool {
        self.cmp(o).is_eq()
    }
}
impl Eq for Join {}

fn those_left(tri: &[(usize, Tri)], gone: &[bool]) -> Vec<(usize, Tri)> {
    tri.iter().zip(gone).filter(|(_, gone)| !**gone).map(|(t, _)| *t).collect()
}

/// One connected part. Its corners are places; which vertices of the mesh meet
/// there is only asked in the end.
#[derive(Clone)]
struct Part<'a> {
    mesh: &'a Mesh,
    p: Vec<V3>,
    vertices: Vec<Vec<u32>>,
    /// Which triangle of the mesh each was, and its corners.
    tri: Vec<(usize, Tri)>,
}

impl Part<'_> {
    fn new<'a>(mesh: &'a Mesh, of: &[usize]) -> Part<'a> {
        let mut seen: HashMap<[u32; 3], u32> = HashMap::new();
        let mut part = Part { mesh, p: vec![], vertices: vec![], tri: vec![] };
        for &t in of {
            let corner = mesh.tri[t].map(|v| {
                let p = mesh.p[v as usize];
                let i = *seen.entry([p.x, p.y, p.z].map(|c| (c + 0.0).to_bits())).or_insert_with(|| {
                    part.p.push(p);
                    part.vertices.push(vec![]);
                    part.p.len() as u32 - 1
                });
                let all = &mut part.vertices[i as usize];
                if !all.contains(&v) {
                    all.push(v);
                }
                i
            });
            if corner[0] != corner[1] && corner[1] != corner[2] && corner[2] != corner[0] {
                part.tri.push((t, corner));
            }
        }
        part
    }

    /// Twice its area along the normal of a triangle.
    fn normal(&self, c: Tri) -> V3 {
        let [a, b, c] = c.map(|i| self.p[i as usize]);
        (b - a).cross(c - a)
    }

    fn area(&self, tri: &[(usize, Tri)]) -> f32 {
        tri.iter().map(|t| 0.5 * self.normal(t.1).len()).sum()
    }

    /// Join corners until no more than `want` triangles are left, or two, four
    /// or more times as many if it would collapse with fewer.
    fn fewer(mut self, want: usize) -> Self {
        let mut marks: Vec<usize> = std::iter::successors(Some(want.max(1)), |w| Some(2 * w)).take_while(|w| *w < self.tri.len()).collect();
        marks.reverse();
        let least = KEPT * self.area(&self.tri);
        let mut best = None;
        self.join(&marks, |left| {
            if self.area(&left) > least {
                best = Some(left);
            }
        });
        self.tri = best.unwrap_or(self.tri);
        self
    }

    /// Cover `area`: joining cuts off what is round, and some parts stand for
    /// others.
    fn covering(mut self, area: f32) -> Self {
        // What is bent does not grow quite as told.
        for _ in 0..3 {
            self.grow(area / self.area(&self.tri).max(1e-20), 2.0 * area.sqrt());
        }
        self
    }

    /// What it takes away from the surface to move corner `a` to `b`.
    fn cost(&self, tri: &[(usize, Tri)], loss: &[Loss], faces: &[Vec<u32>], a: u32, b: u32) -> f64 {
        let mut all = loss[a as usize];
        all.add(&loss[b as usize]);
        let long = (self.p[a as usize] - self.p[b as usize]).len2() as f64;
        let turns_over = faces[a as usize].iter().map(|&t| tri[t as usize].1).filter(|c| !c.contains(&b)).any(|c| {
            let (old, new) = (self.normal(c), self.normal(c.map(|v| if v == a { b } else { v })));
            old.dot(new) <= 0.1 * old.len() * new.len()
        });
        all.at(self.p[b as usize]).max(0.0) + long * long * if turns_over { 1.0 } else { SHORT }
    }

    /// Join corners, the cheapest first, and tell what is `left` as soon as
    /// there are no more triangles than each of the `marks`, falling numbers.
    fn join(&self, marks: &[usize], mut left_at: impl FnMut(Vec<(usize, Tri)>)) {
        let Some(&want) = marks.last() else { return };
        let mut tri = self.tri.clone();
        let mut loss = vec![Loss::default(); self.p.len()];
        let mut faces: Vec<Vec<u32>> = vec![vec![]; self.p.len()];
        let mut sides = vec![];
        for (t, &(_, c)) in self.tri.iter().enumerate() {
            let n = self.normal(c);
            let plane = Loss::plane(n.norm(), self.p[c[0] as usize], n.len() as f64);
            for k in 0..3 {
                loss[c[k] as usize].add(&plane);
                faces[c[k] as usize].push(t as u32);
                let (a, b) = (c[k], c[(k + 1) % 3]);
                sides.push((a.min(b), a.max(b), t as u32));
            }
        }
        sides.sort_unstable();
        let mut heap = BinaryHeap::new();
        for same in sides.chunk_by(|x, y| (x.0, x.1) == (y.0, y.1)) {
            let (a, b, t) = same[0];
            if same.len() == 1 {
                // A sheet ends here.
                let along = self.p[b as usize] - self.p[a as usize];
                let edge = Loss::plane(along.cross(self.normal(self.tri[t as usize].1)).norm(), self.p[a as usize], OUTLINE * along.len2() as f64);
                loss[a as usize].add(&edge);
                loss[b as usize].add(&edge);
            }
        }
        for same in sides.chunk_by(|x, y| (x.0, x.1) == (y.0, y.1)) {
            let (a, b, _) = same[0];
            heap.extend([(a, b), (b, a)].map(|(a, b)| Join { cost: self.cost(&tri, &loss, &faces, a, b), from: a, to: b, noted: [0; 2] }));
        }
        let mut now = vec![0u32; self.p.len()];
        let mut gone = vec![false; tri.len()];
        let mut left = tri.len();
        let mut marks = marks.iter().copied().peekable();
        while left > want {
            let Some(j) = heap.pop() else { break };
            let (a, b) = (j.from as usize, j.to as usize);
            if [now[a], now[b]] != j.noted {
                continue;
            }
            for t in std::mem::take(&mut faces[a]) {
                let c = &mut tri[t as usize].1;
                if c.contains(&j.to) {
                    gone[t as usize] = true;
                    left -= 1;
                } else {
                    c.iter_mut().filter(|v| **v == j.from).for_each(|v| *v = j.to);
                    faces[b].push(t);
                }
            }
            let own = loss[a];
            loss[b].add(&own);
            (now[a], now[b]) = (u32::MAX, now[b] + 1);
            let mut around: Vec<u32> = vec![];
            for &t in &faces[b] {
                around.extend(tri[t as usize].1.iter().filter(|&&v| v != j.to && !gone[t as usize]));
            }
            around.sort_unstable();
            around.dedup();
            for &v in &around {
                faces[v as usize].retain(|&t| !gone[t as usize]);
            }
            faces[b].retain(|&t| !gone[t as usize]);
            let mut at_a_mark = false;
            while marks.next_if(|m| left <= *m).is_some() {
                at_a_mark = true;
            }
            if at_a_mark {
                left_at(those_left(&tri, &gone));
            }
            for v in around {
                for (a, b) in [(j.to, v), (v, j.to)] {
                    heap.push(Join { cost: self.cost(&tri, &loss, &faces, a, b), from: a, to: b, noted: [now[a as usize], now[b as usize]] });
                }
            }
        }
        // Nothing more could be joined.
        if marks.peek().is_some() {
            left_at(those_left(&tri, &gone));
        }
    }

    /// Cover `by` times the area: by width first, and by length as well once it
    /// is as wide as long. It does not grow beyond a size of `most`.
    fn grow(&mut self, by: f32, most: f32) {
        let mut used: Vec<u32> = self.tri.iter().flat_map(|t| t.1).collect();
        used.sort_unstable();
        used.dedup();
        let p = |i: &u32| self.p[*i as usize];
        let middle = used.iter().map(p).fold(V3::ZERO, |m, q| m + q) / used.len().max(1) as f32;
        let farthest = |from: V3| used.iter().map(p).max_by(|a, b| (*a - from).len2().total_cmp(&(*b - from).len2())).unwrap_or(from);
        let end = farthest(middle);
        let along = farthest(end) - end;
        let (long, way) = (along.len(), along.norm());
        let wide = 2.0 * used.iter().map(p).map(|q| (q - middle).cross(way).len()).fold(0.0, f32::max);
        if long <= 0.0 || wide <= 0.0 {
            return;
        }
        let (across, length) = if wide * by <= long {
            (by, 1.0)
        } else {
            let both = (long * wide * by).sqrt();
            (both / wide, both / long)
        };
        let (across, length) = (across.min((most / wide).max(1.0)), length.min((most / long).max(1.0)));
        for i in used {
            let d = self.p[i as usize] - middle;
            let up = way * d.dot(way);
            self.p[i as usize] = middle + up * length + (d - up) * across;
        }
    }

    /// Each corner takes the vertex whose normal suits its triangle best.
    fn append_to(&self, out: &mut Mesh) {
        let m = self.mesh;
        let mut new: HashMap<u32, u32> = HashMap::new();
        for &(t, c) in &self.tri {
            let n = self.normal(c);
            let suits = |v: &u32| m.n[*v as usize].dot(n);
            let corners = c.map(|i| {
                let v = *self.vertices[i as usize].iter().max_by(|a, b| suits(a).total_cmp(&suits(b))).expect("every corner has a vertex");
                *new.entry(v).or_insert_with(|| out.push(self.p[i as usize], m.n[v as usize], m.uv[v as usize]))
            });
            out.tri.push(corners);
            if !m.slot.is_empty() {
                out.slot.push(m.slot_of(t));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;
    use em_base::{v3, Xf};

    fn area(m: &Mesh) -> f32 {
        m.measure(&Xf::ID).1
    }

    /// Fewer triangles by the square, and about as much to be seen.
    #[test]
    fn covers_as_much_with_less() {
        let ball = shapes::sphere(5.0, 32);
        let mut rod = shapes::rounded_box(v3(0.5, 40.0, 0.5), 0.2, 3);
        rod.append(&ball);
        for (name, m) in [("ball", &ball), ("rod and ball", &rod)] {
            for k in [2.0, 4.0, 8.0] {
                let c = m.coarser(k, 1);
                let fewer = m.tri.len() as f32 / c.tri.len() as f32;
                assert!((0.7 * k * k..1.5 * k * k).contains(&fewer), "{name} {k}: {} of {}", c.tri.len(), m.tri.len());
                let (a, b) = (area(m), area(&c));
                assert!((a - b).abs() < 0.08 * a, "{name} {k}: {a} {b}");
                let (a, b) = (m.bounds(), c.bounds());
                assert!((a.size() - b.size()).len() < 0.25 * a.size().len(), "{name} {k}: {a:?} {b:?}");
            }
        }
    }

    /// What is as thin as a line neither vanishes nor bursts.
    #[test]
    fn thin_things_stay_thin() {
        let mut flower = Mesh::default();
        for (size, at) in [(v3(0.12, 7.0, 0.12), 7.0), (v3(0.5, 0.01, 0.3), 14.0), (v3(1e-4, 3.0, 1e-4), 3.0), (v3(0.5, 0.5, 0.5), 14.0)] {
            let mut part = shapes::sphere(1.0, 16);
            part.transform(&(Xf::translate(v3(0.0, at, 0.0)) * Xf::scale(size)));
            flower.append(&part);
        }
        let whole = area(&flower);
        for k in [1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 16.0, 100.0] {
            let c = flower.coarser(k, 1);
            assert!((0.5..1.7).contains(&(area(&c) / whole)), "{k}: {} of {whole}", area(&c));
            let (a, b) = (flower.bounds(), c.bounds());
            let more = (a.lo - b.lo).max(b.hi - a.hi).max_comp();
            assert!(more < 2.0 * (k * k * LEAST * whole / flower.tri.len() as f32).sqrt(), "{k}: {b:?}");
        }
    }

    /// Of many leaves some stay, spread over the whole, and grow.
    #[test]
    fn leaves_are_left_out_evenly() {
        let mut leaf = Mesh::default();
        for k in 0..5 {
            for x in [-0.5, 0.5] {
                leaf.push(v3(x, k as f32, 0.1 * (k * k) as f32), V3::Z, [x, k as f32]);
            }
        }
        (0..4).for_each(|k| leaf.quad(2 * k, 2 * k + 1, 2 * k + 3, 2 * k + 2));
        let mut tree = Mesh::default();
        for i in 0..400 {
            let mut one = leaf.clone();
            one.transform(&(Xf::translate(v3((i % 20) as f32 * 9.0, (i / 20) as f32 * 9.0, 0.0)) * Xf::rotate(V3::Y, i as f32)));
            tree.append(&one);
        }
        let c = tree.coarser(4.0, 1);
        assert!((49..=51).contains(&(c.tri.len() / 4)), "every eighth leaf, of four triangles: {}", c.tri.len());
        assert!((area(&c) - area(&tree)).abs() < 0.03 * area(&tree));
        let mean = |m: &Mesh| m.p.iter().fold(V3::ZERO, |a, b| a + *b) / m.p.len() as f32;
        assert!((mean(&c) - mean(&tree)).len() < 6.0, "{:?} {:?}", mean(&c), mean(&tree));
        assert_eq!(c.p, tree.coarser(4.0, 1).p, "the same every time");
    }
}
