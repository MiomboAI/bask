//! A thing as it is seen from far away: made of parts some times larger, and
//! of fewer of them, that cover as much.
//!
//! Every connected part is simplified by itself, always joining the two
//! corners whose loss moves the surface least [Garland and Heckbert 1997].
//! Parts too small to be worth triangles of the new size, such as leaves, are
//! left out in turn, and those that stay grow until they cover the area of all
//! [Cook and others 2007].

use crate::mesh::{exactly, Mesh};
use em_base::hash::Map;
use em_base::{hash, par, V3};
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::ops::Range;
use std::rc::Rc;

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

/// A part of a mesh that stays: which one, how many triangles are to be left of it, and
/// what area it is to cover.
struct Stays {
    part: usize,
    want: usize,
    area: f32,
}

impl Mesh {
    /// As if made from triangles `k` times as wide and `k * k` times fewer.
    /// `lot` decides which of the small parts stay.
    pub fn coarser(&self, k: f32, lot: u64) -> Mesh {
        self.all_coarser(&[k], lot).swap_remove(0)
    }

    /// The same for several `k`. To join corners takes nearly all the time, and
    /// whatever is joined for one `k` is joined for every larger one as well.
    pub fn all_coarser(&self, ks: &[f32], lot: u64) -> Vec<Mesh> {
        let same = |k: f32| k <= 1.0 || self.tri.is_empty();
        if ks.iter().all(|k| same(*k)) {
            return vec![self.clone(); ks.len()];
        }
        let area = |t: usize| 0.5 * self.face_normal(t, 0.0).len();
        let parts: Vec<_> = parts(self).into_iter().map(|part| (part.iter().map(|&t| area(t)).sum::<f32>(), part)).collect();
        let areas: Vec<f32> = parts.iter().map(|p| p.0).collect();
        let stay: Vec<Vec<Stays>> = ks.iter().map(|&k| if same(k) { vec![] } else { staying(&areas, self.tri.len(), k, lot) }).collect();
        // Everything that is to be made of a part, side by side.
        let mut jobs: Vec<(usize, usize, usize)> = stay.iter().enumerate().flat_map(|(k, all)| all.iter().enumerate().map(move |(i, s)| (s.part, k, i))).collect();
        jobs.sort_unstable();
        let jobs: Vec<_> = jobs.chunk_by(|a, b| a.0 == b.0).collect();
        let done = par::map(jobs.len().div_ceil(BATCH), |b| {
            let these = &jobs[b * BATCH..((b + 1) * BATCH).min(jobs.len())];
            let made = |job: &&[(usize, usize, usize)]| {
                let part = Part::new(self, &parts[job[0].0].1);
                let wants: Vec<usize> = job.iter().map(|&(_, k, i)| stay[k][i].want).collect();
                let left = part.fewer(&wants);
                job.iter().zip(left).map(|(&(_, k, i), tri)| (k, i, part.with(tri).covering(stay[k][i].area).mesh())).collect::<Vec<_>>()
            };
            these.iter().flat_map(made).collect::<Vec<_>>()
        });
        let mut done: Vec<_> = done.into_iter().flatten().collect();
        done.sort_unstable_by_key(|d| (d.0, d.1));
        let mut out: Vec<Mesh> = ks.iter().map(|&k| if same(k) { self.clone() } else { Mesh::default() }).collect();
        done.iter().for_each(|(k, _, part)| out[*k].append(part));
        out
    }
}

/// Which parts stay in a mesh of `count` triangles that is made `k` times coarser, by the
/// area of each.
fn staying(areas: &[f32], count: usize, k: f32, lot: u64) -> Vec<Stays> {
    // Area of the new triangles, and the least a part must have.
    let unit = (k * k * areas.iter().sum::<f32>() / count as f32).max(1e-20);
    let least = LEAST * unit;
    let (small, large): (Vec<usize>, Vec<usize>) = (0..areas.len()).partition(|&p| areas[p] < least);
    let mut stay: Vec<Stays> = large.iter().map(|&part| Stays { part, want: (areas[part] / unit) as usize, area: areas[part] }).collect();
    // Small parts in a row that have enough together send one by lot.
    let all = small.iter().map(|&p| areas[p]).sum::<f32>();
    let many = ((all / least).round() as u32).max(large.is_empty() as u32);
    let (share, mut passed, mut sent) = (all / many.max(1) as f32, 0.0, 0);
    for part in small {
        passed += areas[part];
        if sent < many && passed >= (sent as f32 + hash::unit(hash::combine64(lot, sent as u64) as u32)) * share {
            sent += 1;
            stay.push(Stays { part, want: LEAST as usize, area: share });
        }
    }
    stay
}

/// Triangles that hang together by their edges.
fn parts(m: &Mesh) -> Vec<Vec<usize>> {
    let at = m.welded(exactly);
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
    let (mut out, mut which) = (vec![], Map::default());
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

impl Join {
    /// Its cost, and after that its corners, as one whole number: a heap compares so often
    /// that it must not have to guess how each comparison ends.
    fn rank(&self) -> u128 {
        // Sorts like `total_cmp`.
        let bits = self.cost.to_bits() as i64;
        let cost = (bits ^ ((bits >> 63) as u64 >> 1) as i64) as u64 ^ 1 << 63;
        (cost as u128) << 64 | (self.from as u128) << 32 | self.to as u128
    }
}

impl Ord for Join {
    fn cmp(&self, o: &Join) -> Ordering {
        // The cheapest is the greatest.
        o.rank().cmp(&self.rank())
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
struct Part<'a> {
    of: &'a Mesh,
    p: Vec<V3>,
    vertices: Rc<Vec<Vec<u32>>>,
    /// Which triangle of the mesh each was, and its corners.
    tri: Rc<Vec<(usize, Tri)>>,
}

impl<'a> Part<'a> {
    fn new(of: &'a Mesh, these: &[usize]) -> Part<'a> {
        let mut seen: Map<[u32; 3], u32> = Map::default();
        let (mut places, mut vertices, mut tri): (Vec<V3>, Vec<Vec<u32>>, Vec<(usize, Tri)>) = Default::default();
        for &t in these {
            let corner = of.tri[t].map(|v| {
                let p = of.p[v as usize];
                let i = *seen.entry(exactly(p)).or_insert_with(|| {
                    places.push(p);
                    vertices.push(vec![]);
                    places.len() as u32 - 1
                });
                let all = &mut vertices[i as usize];
                if !all.contains(&v) {
                    all.push(v);
                }
                i
            });
            if corner[0] != corner[1] && corner[1] != corner[2] && corner[2] != corner[0] {
                tri.push((t, corner));
            }
        }
        Part { of, p: places, vertices: Rc::new(vertices), tri: Rc::new(tri) }
    }

    /// The same with other triangles between its corners.
    fn with(&self, tri: Rc<Vec<(usize, Tri)>>) -> Part<'a> {
        Part { tri, p: self.p.clone(), vertices: self.vertices.clone(), ..*self }
    }

    /// Twice its area along the normal of a triangle.
    fn normal(&self, c: Tri) -> V3 {
        let [a, b, c] = c.map(|i| self.p[i as usize]);
        (b - a).cross(c - a)
    }

    fn area(&self, tri: &[(usize, Tri)]) -> f32 {
        tri.iter().map(|t| 0.5 * self.normal(t.1).len()).sum()
    }

    /// Its triangles once corners are joined until no more than each of `wants` are left,
    /// or two, four or more times as many if it would collapse with fewer.
    fn fewer(&self, wants: &[usize]) -> Vec<Rc<Vec<(usize, Tri)>>> {
        let steps = |want: usize| std::iter::successors(Some(want.max(1)), |w| Some(2 * w)).take_while(|w| *w < self.tri.len());
        // At how many triangles to look at what is left, and for which of them.
        let mut marks: Vec<(usize, usize)> = wants.iter().enumerate().flat_map(|(i, &want)| steps(want).map(move |w| (w, i))).collect();
        marks.sort_unstable_by(|a, b| b.cmp(a));
        let least = KEPT * self.area(&self.tri);
        let mut best = vec![self.tri.clone(); wants.len()];
        self.join(&marks.iter().map(|m| m.0).collect::<Vec<_>>(), |these, left| {
            if self.area(&left) > least {
                let left = Rc::new(left);
                marks[these].iter().for_each(|m| best[m.1] = left.clone());
            }
        });
        best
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

    /// The same, and how long that is.
    fn facing(&self, c: Tri) -> (V3, f32) {
        let n = self.normal(c);
        (n, n.len())
    }

    /// How to make one of two corners. Of the two ways only the cheaper one is ever taken:
    /// nothing puts an end to it that would leave the other.
    fn cheaper(&self, tri: &[(usize, Tri)], facing: &[(V3, f32)], loss: &[Loss], faces: &[Vec<u32>], now: &[u32], [a, b]: [u32; 2]) -> Join {
        let way = |from: u32, to: u32| Join { cost: self.cost(tri, facing, loss, faces, from, to), from, to, noted: [now[from as usize], now[to as usize]] };
        way(a, b).max(way(b, a))
    }

    /// What it takes away from the surface to move corner `a` to `b`. Each triangle comes with
    /// its corners and with what `Part::facing` says of it, which is asked again and again.
    fn cost(&self, tri: &[(usize, Tri)], facing: &[(V3, f32)], loss: &[Loss], faces: &[Vec<u32>], a: u32, b: u32) -> f64 {
        let mut all = loss[a as usize];
        all.add(&loss[b as usize]);
        let long = (self.p[a as usize] - self.p[b as usize]).len2() as f64;
        let turns_over = faces[a as usize].iter().map(|&t| (tri[t as usize].1, facing[t as usize])).filter(|(c, _)| !c.contains(&b)).any(|(c, (old, was))| {
            let (new, is) = self.facing(c.map(|v| if v == a { b } else { v }));
            old.dot(new) <= 0.1 * was * is
        });
        all.at(self.p[b as usize]).max(0.0) + long * long * if turns_over { 1.0 } else { SHORT }
    }

    /// Join corners, the cheapest first, and tell what is `left` as soon as
    /// there are no more triangles than some of the `marks`, falling numbers.
    fn join(&self, marks: &[usize], mut left_at: impl FnMut(Range<usize>, Vec<(usize, Tri)>)) {
        let Some(&want) = marks.last() else { return };
        let mut tri = (*self.tri).clone();
        let mut facing: Vec<(V3, f32)> = tri.iter().map(|t| self.facing(t.1)).collect();
        let mut loss = vec![Loss::default(); self.p.len()];
        let mut faces: Vec<Vec<u32>> = vec![vec![]; self.p.len()];
        let mut sides = vec![];
        for (t, &(_, c)) in self.tri.iter().enumerate() {
            let (n, long) = facing[t];
            let plane = Loss::plane(n.norm(), self.p[c[0] as usize], long as f64);
            for k in 0..3 {
                loss[c[k] as usize].add(&plane);
                faces[c[k] as usize].push(t as u32);
                let (a, b) = (c[k], c[(k + 1) % 3]);
                sides.push((a.min(b), a.max(b), t as u32));
            }
        }
        sides.sort_unstable();
        for same in sides.chunk_by(|x, y| (x.0, x.1) == (y.0, y.1)) {
            let (a, b, t) = same[0];
            if same.len() == 1 {
                // A sheet ends here.
                let along = self.p[b as usize] - self.p[a as usize];
                let edge = Loss::plane(along.cross(facing[t as usize].0).norm(), self.p[a as usize], OUTLINE * along.len2() as f64);
                loss[a as usize].add(&edge);
                loss[b as usize].add(&edge);
            }
        }
        let mut now = vec![0u32; self.p.len()];
        sides.dedup_by_key(|s| (s.0, s.1));
        let mut heap: BinaryHeap<Join> = sides.iter().map(|&(a, b, _)| self.cheaper(&tri, &facing, &loss, &faces, &now, [a, b])).collect();
        let mut gone = vec![false; tri.len()];
        let (mut left, mut passed) = (tri.len(), 0);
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
                    facing[t as usize] = self.facing(*c);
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
            let next = passed + marks[passed..].iter().take_while(|m| left <= **m).count();
            if next > passed {
                left_at(passed..next, those_left(&tri, &gone));
                passed = next;
            }
            heap.extend(around.iter().map(|&v| self.cheaper(&tri, &facing, &loss, &faces, &now, [j.to, v])));
        }
        // Nothing more could be joined.
        if passed < marks.len() {
            left_at(passed..marks.len(), those_left(&tri, &gone));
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

    /// What it is by now. Each corner takes the vertex whose normal suits its triangle best.
    fn mesh(&self) -> Mesh {
        let (m, mut out) = (self.of, Mesh::default());
        let mut new: Map<u32, u32> = Map::default();
        for &(t, c) in self.tri.iter() {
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
        out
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

    /// The middle of a sheet can go to its rim, and what is halfway along a side to a corner:
    /// nothing is lost. The other way round some of the sheet would go with it.
    #[test]
    fn a_sheet_loses_nothing_to_its_rim() {
        let mut sheet = Mesh::default();
        for k in 0..9 {
            sheet.push(v3((k % 3) as f32, 0.0, (k / 3) as f32), V3::Y, [0.0; 2]);
        }
        [0, 1, 3, 4].into_iter().for_each(|a| sheet.quad(a, a + 3, a + 4, a + 1));
        let part = Part::new(&sheet, &(0..8).collect::<Vec<_>>());
        for (want, left) in [6, 4, 2].into_iter().zip(part.fewer(&[6, 4, 2])) {
            assert!(left.len() <= want, "{want}: {}", left.len());
            assert_eq!(part.area(&left), 4.0, "{want}");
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

    /// Corners are joined once for all of them, and each is what it would be by itself.
    #[test]
    fn several_at_once_are_what_each_is_alone() {
        let mut m = shapes::sphere(5.0, 24);
        m.append(&shapes::rounded_box(v3(0.5, 12.0, 0.5), 0.2, 3));
        for k in 0..60 {
            let mut crumb = shapes::sphere(0.3, 6);
            crumb.transform(&Xf::translate(v3((k % 8) as f32, 9.0, (k / 8) as f32)));
            m.append(&crumb);
        }
        m.slot = (0..m.tri.len()).map(|t| (t % 3) as u8).collect();
        let ks = [3.0, 1.0, 2.0, 11.0, 5.0, 3.0];
        for (k, c) in ks.iter().zip(m.all_coarser(&ks, 9)) {
            let alone = m.coarser(*k, 9);
            assert_eq!((c.p, c.n, c.uv, c.tri, c.slot), (alone.p, alone.n, alone.uv, alone.tri, alone.slot), "{k}");
        }
        assert_eq!(m.all_coarser(&[1.0, 0.5], 9).iter().map(|c| c.tri.len()).collect::<Vec<_>>(), [m.tri.len(); 2]);
    }

    #[test]
    fn the_cheapest_is_joined_first() {
        let costs = [f64::NEG_INFINITY, -2.5, -0.0, 0.0, 1e-300, 1.0, 1.0 + f64::EPSILON, 3e8, f64::INFINITY];
        let all: Vec<Join> = costs.iter().flat_map(|&cost| [(0, 1), (0, 7), (3, 1)].map(|(from, to)| Join { cost, from, to, noted: [0; 2] })).collect();
        for (i, a) in all.iter().enumerate() {
            for (k, b) in all.iter().enumerate() {
                assert_eq!(a.cmp(b), k.cmp(&i), "{} {} {}, {} {} {}", a.cost, a.from, a.to, b.cost, b.from, b.to);
            }
        }
    }
}
