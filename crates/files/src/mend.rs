//! From a mesh for pictures to closed solids that face outwards.

use crate::sides::{shells, wedges, Face, Shell, Sides, LONE};
use crate::wide::{dot, narrow, normal, six_volumes, unit, wide, W3};
use em_base::V3;
use em_geo::Mesh;
use std::f64::consts::PI;

/// Corners along open edges that are no farther apart than this share of the
/// size of a thing are one: they were worked out in two ways.
const ALIKE: f32 = 1e-6;
/// So many places of a wall are looked at to tell whether it is that of a
/// hollow.
const LOOKS: usize = 16;

/// A mesh on its way to be a `Body`.
pub struct Net {
    pub p: Vec<V3>,
    pub n: Vec<V3>,
    /// For every corner the first of those that are one with it.
    pub one: Vec<u32>,
    pub tri: Vec<[u32; 3]>,
    /// Of every triangle, in rising order.
    pub slot: Vec<u8>,
}

impl Net {
    pub fn new(mesh: &Mesh) -> Net {
        let one = places(&mesh.p);
        let mut net = Net { p: mesh.p.clone(), n: mesh.n.clone(), one, tri: mesh.tri.clone(), slot: (0..mesh.tri.len()).map(|t| mesh.slot_of(t)).collect() };
        net.sort();
        net.drop_flat();
        net
    }

    /// Close it and turn it outwards. How many sides stay open?
    pub fn mend(&mut self) -> usize {
        let mut sides = Sides::of(&self.joined(), &self.p);
        if !sides.lone.is_empty() && self.close(&sides.lone) {
            self.drop_flat();
            sides = Sides::of(&self.joined(), &self.p);
        }
        // Corners that are one are at one place to the last bit.
        (0..self.p.len()).for_each(|i| self.p[i] = self.p[self.one[i] as usize]);
        self.part(&sides);
        self.turn_out(&sides);
        while self.unpinch(&sides.crowded) {}
        self.compact();
        self.even_out();
        sides.lone.len()
    }

    /// Triangles between the first corners of every place.
    fn joined(&self) -> Vec<[u32; 3]> {
        self.tri.iter().map(|t| t.map(|i| self.one[i as usize])).collect()
    }

    /// Put triangles of one slot together.
    fn sort(&mut self) {
        if self.slot.is_sorted() {
            return;
        }
        let mut order: Vec<u32> = (0..self.tri.len() as u32).collect();
        order.sort_by_key(|&t| self.slot[t as usize]);
        self.tri = order.iter().map(|&t| self.tri[t as usize]).collect();
        self.slot = order.iter().map(|&t| self.slot[t as usize]).collect();
    }

    /// Drop triangles two corners of which are one.
    fn drop_flat(&mut self) {
        let whole = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|i| self.one[i as usize]);
            a != b && b != c && c != a
        };
        if !self.tri.iter().all(whole) {
            let keep: Vec<bool> = self.tri.iter().map(whole).collect();
            let mut k = keep.iter();
            self.tri.retain(|_| *k.next().expect("one for each"));
            let mut k = keep.iter();
            self.slot.retain(|_| *k.next().expect("one for each"));
        }
    }

    /// Let the ends of open edges be one where they all but touch. Did any?
    fn close(&mut self, lone: &[[u32; 2]]) -> bool {
        let p = &self.p;
        let near = ALIKE * p.iter().fold(0.0f32, |s, q| s.max(q.map(f32::abs).max_comp()));
        // Along this way hardly any two of a row or a sheet are level.
        let along = |i: u32| p[i as usize].dot(V3::new(0.354_1, 0.482_7, 0.801_0));
        let mut ends: Vec<u32> = lone.iter().flatten().copied().collect();
        ends.sort_unstable();
        ends.dedup();
        ends.sort_by(|a, b| along(*a).total_cmp(&along(*b)));
        let mut to: Vec<u32> = (0..p.len() as u32).collect();
        let mut any = false;
        for (k, &a) in ends.iter().enumerate() {
            for &b in ends[k + 1..].iter().take_while(|b| along(**b) - along(a) <= near) {
                if (p[a as usize] - p[b as usize]).len() <= near {
                    unite(&mut to, a, b);
                    any = true;
                }
            }
        }
        if any {
            self.one.iter_mut().for_each(|i| *i = root(&to, *i));
        }
        any
    }

    /// Another corner where `i` is. It is one with no other as yet.
    fn copy(&mut self, i: u32) -> u32 {
        let new = self.p.len() as u32;
        self.p.push(self.p[i as usize]);
        self.n.push(self.n[i as usize]);
        self.one.push(new);
        new
    }

    /// Give every solid corners of its own where several meet at an edge, so that
    /// each of them can be told by its corners.
    fn part(&mut self, sides: &Sides) {
        if sides.crowded.is_empty() {
            return;
        }
        let mut crowded = vec![false; self.p.len()];
        sides.crowded.iter().flatten().for_each(|&i| crowded[i as usize] = true);
        // Corners of triangles at these places, those of one place together.
        let place = |c: usize| self.one[self.tri[c / 3][c % 3] as usize];
        let mut corners: Vec<(u32, u32)> = (0..3 * self.tri.len()).map(|c| (place(c), c as u32)).filter(|c| crowded[c.0 as usize]).collect();
        corners.sort_unstable();
        for here in corners.chunk_by(|x, y| x.0 == y.0) {
            let index = |c: u32| here.binary_search_by_key(&c, |x| x.1).expect("a neighbour is at the same place") as u32;
            let mut fan: Vec<u32> = (0..here.len() as u32).collect();
            for (k, &(_, c)) in here.iter().enumerate() {
                // The neighbour across the side that leaves from here ends here.
                let mate = sides.mate[c as usize];
                if mate != LONE {
                    unite(&mut fan, k as u32, index(mate - mate % 3 + (mate + 1) % 3));
                }
            }
            // The first fan keeps the place, each other gets corners of its own.
            for first in (1..here.len() as u32).filter(|&k| fan[k as usize] == k) {
                let mut own: Vec<(u32, u32)> = vec![];
                for &(_, c) in (first..).zip(&here[first as usize..]).filter(|(k, _)| root(&fan, *k) == first).map(|x| x.1) {
                    let (t, k) = (c as usize / 3, c as usize % 3);
                    let old = self.tri[t][k];
                    let new = own.iter().find(|o| o.0 == old).map_or_else(|| self.copy(old), |o| o.1);
                    self.one[new as usize] = own.first().map_or(new, |o| o.1);
                    own.push((old, new));
                    self.tri[t][k] = new;
                }
            }
        }
    }

    /// Two walls that touch along an edge and hang together at both of its ends
    /// still have the same two corners there. All but the first get another in
    /// the middle. Was there such an edge? One triangle after the other: it may
    /// have several.
    fn unpinch(&mut self, crowded: &[[u32; 2]]) -> bool {
        if crowded.is_empty() {
            return false;
        }
        let mut at: Vec<V3> = crowded.iter().flatten().map(|&i| self.p[i as usize]).collect();
        at.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)).then(a.z.total_cmp(&b.z)));
        let known = |i: u32| {
            let q = self.p[i as usize];
            at.binary_search_by(|a| a.x.total_cmp(&q.x).then(a.y.total_cmp(&q.y)).then(a.z.total_cmp(&q.z))).is_ok()
        };
        let known: Vec<bool> = (0..self.p.len() as u32).map(known).collect();
        let mut edges: Vec<([u32; 2], u32)> = vec![];
        for (t, corners) in self.joined().iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (corners[k], corners[(k + 1) % 3]);
                if known[a as usize] && known[b as usize] {
                    edges.push(([a.min(b), a.max(b)], (3 * t + k) as u32));
                }
            }
        }
        edges.sort_unstable();
        let mut touched = vec![];
        let mut more: Vec<([u32; 3], u8)> = vec![];
        for edge in edges.chunk_by(|x, y| x.0 == y.0).filter(|e| e.len() > 2) {
            let ends = edge[0].0;
            let face = |&(_, side): &([u32; 2], u32)| {
                let (t, k) = (side as usize / 3, side as usize % 3);
                let corner = |k: usize| self.tri[t][k % 3] as usize;
                Face { side, down: self.one[corner(k)] != ends[0], across: self.p[corner(k + 2)] }
            };
            for (x, y) in wedges(ends.map(|i| self.p[i as usize]), edge.iter().map(face).collect()).into_iter().skip(1) {
                if touched.contains(&(x / 3)) || touched.contains(&(y / 3)) {
                    continue;
                }
                touched.extend([x / 3, y / 3]);
                let one = self.p.len() as u32;
                for side in [x, y] {
                    let (t, k) = (side as usize / 3, side as usize % 3);
                    let (a, b) = (self.tri[t][k], self.tri[t][(k + 1) % 3]);
                    let new = self.copy(a);
                    self.p[new as usize] = (self.p[a as usize] + self.p[b as usize]) * 0.5;
                    self.n[new as usize] = self.n[a as usize] + self.n[b as usize];
                    self.one[new as usize] = one;
                    let mut half = self.tri[t];
                    half[k] = new;
                    more.push((half, self.slot[t]));
                    self.tri[t][(k + 1) % 3] = new;
                }
            }
        }
        for (t, s) in &more {
            self.tri.push(*t);
            self.slot.push(*s);
        }
        self.sort();
        !more.is_empty()
    }

    /// Turn round every closed surface that faces inwards, unless it is the wall
    /// of a hollow within another. Normals look to the side that faces do; of a
    /// sheet, which has no inside, they say which side that is.
    fn turn_out(&mut self, sides: &Sides) {
        let shells = shells(&sides.mate);
        let from = self.p.first().copied().unwrap_or(V3::ZERO);
        let seen = |t: u32, from: V3| self.tri[t as usize].map(|i| wide(self.p[i as usize] - from));
        let volume = |s: &Shell| if s.closed { s.tri.iter().map(|&t| six_volumes(seen(t, from))).sum::<f64>() } else { 0.0 };
        let volumes: Vec<f64> = shells.iter().map(volume).collect();
        // Whether others wind around a shell, whichever way.
        let within = |s: &Shell, all: &[&Shell]| {
            let round = |q: V3| all.iter().flat_map(|s| &s.tri).map(|&t| angle(seen(t, q))).sum::<f64>().abs() > 2.0 * PI;
            !all.is_empty() && s.tri.iter().step_by(s.tri.len().div_ceil(LOOKS)).all(|&t| round(self.p[self.tri[t as usize][0] as usize]))
        };
        let those = |f: &dyn Fn(&Shell, f64) -> bool| shells.iter().zip(&volumes).filter(|(s, v)| f(s, **v)).map(|(s, _)| s).collect::<Vec<_>>();
        let inwards = those(&|_, v| v < 0.0);
        let solid = if inwards.is_empty() { vec![] } else { those(&|_, v| v > 0.0) };
        let inside_out: Vec<&Shell> = inwards.into_iter().filter(|s| !within(s, &solid)).collect();
        // How much more of it looks where its normals do than away from there.
        let agrees = |s: &Shell| {
            let one = |t: u32| {
                let [a, b, c] = self.tri[t as usize].map(|i| i as usize);
                (self.p[b] - self.p[a]).cross(self.p[c] - self.p[a]).dot(self.n[a] + self.n[b] + self.n[c])
            };
            s.tri.iter().map(|&t| one(t)).sum::<f32>()
        };
        let mut wrong: Vec<(&Shell, bool, bool)> = vec![];
        for (s, &v) in shells.iter().zip(&volumes) {
            let against = agrees(s) < 0.0;
            // The hollows of what is inside out are so too.
            let turns = if s.closed { inside_out.iter().any(|o| std::ptr::eq(*o, s)) || v != 0.0 && within(s, &inside_out) } else { against };
            wrong.extend((turns || against).then_some((s, turns, turns != against)));
        }
        // Corners that get other normals may belong to other surfaces too.
        let mut to = vec![LONE; if wrong.is_empty() { 0 } else { self.p.len() }];
        for (s, turns, turns_normals) in wrong {
            for &t in &s.tri {
                let mut corners = self.tri[t as usize];
                if turns_normals {
                    corners = corners.map(|i| {
                        if to[i as usize] == LONE {
                            let new = self.copy(i);
                            self.one[new as usize] = self.one[i as usize];
                            self.n[new as usize] = -self.n[i as usize];
                            to[i as usize] = new;
                        }
                        to[i as usize]
                    });
                }
                if turns {
                    corners.swap(1, 2);
                }
                self.tri[t as usize] = corners;
            }
        }
    }

    /// Leave out corners that no triangle has.
    fn compact(&mut self) {
        let mut used = vec![false; self.p.len()];
        for &i in self.tri.iter().flatten() {
            used[i as usize] = true;
        }
        if used.iter().all(|u| *u) {
            return;
        }
        // The first of those that are one may be among them.
        let mut to = vec![LONE; used.len()];
        let mut first = vec![LONE; used.len()];
        let mut left = 0;
        for i in (0..used.len()).filter(|&i| used[i]) {
            let one = self.one[i] as usize;
            if first[one] == LONE {
                first[one] = left as u32;
            }
            to[i] = left as u32;
            (self.p[left], self.n[left], self.one[left]) = (self.p[i], self.n[i], first[one]);
            left += 1;
        }
        self.p.truncate(left);
        self.n.truncate(left);
        self.one.truncate(left);
        self.tri.iter_mut().flatten().for_each(|i| *i = to[*i as usize]);
    }

    /// Make all normals one long. A corner may have none, where the faces around
    /// it are too small to tell: it gets that of its triangles, and any if those
    /// have no size at all.
    fn even_out(&mut self) {
        let mut none: Vec<u32> = vec![];
        for (i, n) in self.n.iter_mut().enumerate() {
            let long = n.len();
            if long > 0.0 { *n = *n / long } else { none.push(i as u32) }
        }
        if none.is_empty() {
            return;
        }
        let mut sums = vec![[0.0; 3]; none.len()];
        for t in &self.tri {
            for k in t.iter().filter_map(|i| none.binary_search(i).ok()) {
                let face = unit(normal(t.map(|i| wide(self.p[i as usize]))));
                (0..3).for_each(|c| sums[k][c] += face[c]);
            }
        }
        for (i, sum) in none.into_iter().zip(sums) {
            self.n[i as usize] = if dot(sum, sum) > 0.0 { narrow(unit(sum)) } else { V3::Y };
        }
    }
}

/// The angle under which a triangle is seen from the origin: less than none
/// from behind it [Van Oosterom and Strackee 1983].
pub fn angle([a, b, c]: [W3; 3]) -> f64 {
    let [x, y, z] = [a, b, c].map(|v| dot(v, v).sqrt());
    2.0 * six_volumes([a, b, c]).atan2(x * y * z + dot(a, b) * z + dot(b, c) * x + dot(c, a) * y)
}

/// Of every place the first corner that is there.
fn places(p: &[V3]) -> Vec<u32> {
    let mask = (2 * p.len()).next_power_of_two().max(2) - 1;
    let mut table = vec![LONE; mask + 1];
    let bits = |v: V3| [v.x, v.y, v.z].map(|c| (c + 0.0).to_bits());
    let find = |(i, &q): (usize, &V3)| {
        let own = bits(q);
        let mix = own.iter().fold(0u64, |h, &b| (h.rotate_left(23) ^ b as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut at = (mix >> 32) as usize & mask;
        loop {
            match table[at] {
                LONE => {
                    table[at] = i as u32;
                    return i as u32;
                }
                k if bits(p[k as usize]) == own => return k,
                _ => at = (at + 1) & mask,
            }
        }
    };
    p.iter().enumerate().map(find).collect()
}

/// The first of those that `i` has been united with.
fn root(to: &[u32], mut i: u32) -> u32 {
    while to[i as usize] != i {
        i = to[i as usize];
    }
    i
}

fn unite(to: &mut [u32], a: u32, b: u32) {
    let (x, y) = (root(to, a), root(to, b));
    to[x.max(y) as usize] = x.min(y);
}

#[cfg(test)]
mod tests {
    use crate::body::Body;
    use crate::read::Found;
    use crate::wide::wide;
    use em_base::{v3, V3};
    use em_geo::{shapes, Mesh};

    /// The faces between cells that are full and those that are not, each with
    /// corners of its own.
    fn cells(full: &[[i32; 3]]) -> Mesh {
        let mut m = Mesh::default();
        for c in full {
            for (axis, up) in [(0, 0), (0, 1), (1, 0), (1, 1), (2, 0), (2, 1)] {
                let mut next = *c;
                next[axis] += 2 * up - 1;
                if full.contains(&next) {
                    continue;
                }
                let mut n = [0.0; 3];
                n[axis] = (2 * up - 1) as f32;
                let first = m.p.len() as u32;
                for (a, b) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                    let mut p = *c;
                    p[axis] += up;
                    p[(axis + 1) % 3] += a;
                    p[(axis + 2) % 3] += b;
                    m.push(v3(p[0] as f32, p[1] as f32, p[2] as f32), v3(n[0], n[1], n[2]), [0.0; 2]);
                }
                let [a, b, c, d] = [0, 1, 2, 3].map(|k| first + k);
                if up == 1 { m.quad(a, b, c, d) } else { m.quad(d, c, b, a) }
            }
        }
        m
    }

    /// The body with its places as one.
    fn joined(b: &Body) -> Found {
        let tri: Vec<[usize; 3]> = b.tri.iter().map(|t| t.map(|i| b.one[i as usize] as usize)).collect();
        Found { name: String::new(), p: b.p.iter().map(|p| wide(*p)).collect(), tri }
    }

    /// Closed, with every edge there once each way, of this volume, and with
    /// normals that look where faces do.
    fn solid(b: &Body, volume: f64) {
        let f = joined(b);
        assert!(b.is_solid() && f.open() == 0, "{} and {} sides are open", b.open, f.open());
        assert!((f.volume() - volume).abs() < 1e-4 * volume, "{} and not {volume}", f.volume());
        for t in &b.tri {
            let [x, y, z] = t.map(|i| i as usize);
            let face = (b.p[y] - b.p[x]).cross(b.p[z] - b.p[x]);
            assert!([x, y, z].iter().all(|&i| face.dot(b.n[i]) > 0.0 && (b.n[i].len() - 1.0).abs() < 1e-6));
        }
    }

    #[test]
    fn corners_at_one_place_are_one() {
        let b = Body::new(&cells(&[[0, 0, 0]]));
        solid(&b, 1.0);
        assert_eq!((b.p.len(), b.joints().0.len()), (24, 8), "but each side keeps its own normals");
        // The last digits of a place depend on how it was worked out.
        let mut m = cells(&[[0, 0, 0]]);
        m.p[0].x += 4e-7;
        solid(&Body::new(&m), 1.0);
    }

    #[test]
    fn what_is_open_says_so() {
        let mut m = cells(&[[0, 0, 0]]);
        m.tri.truncate(10);
        let b = Body::new(&m);
        assert_eq!((b.is_solid(), b.open), (false, 4));
    }

    #[test]
    fn two_that_touch_along_an_edge_stay_two() {
        let b = Body::new(&cells(&[[0, 0, 0], [1, 0, 1]]));
        solid(&b, 2.0);
        assert_eq!(b.joints().0.len(), 16);
    }

    /// The walls of a grille touch along an edge that both hang on at its ends.
    #[test]
    fn walls_that_touch_within_one_solid_are_told_apart() {
        let slab = |y| [[0, y, 0], [1, y, 0], [0, y, 1], [1, y, 1]];
        let all = [&slab(0)[..], &[[0, 1, 0], [1, 1, 1]], &slab(2)].concat();
        solid(&Body::new(&cells(&all)), 10.0);
    }

    #[test]
    fn what_faces_inwards_is_turned_round_unless_it_is_a_hollow() {
        let block: Vec<[i32; 3]> = (0..27).map(|k| [k % 3, k / 3 % 3, k / 9]).filter(|c| *c != [1, 1, 1]).collect();
        solid(&Body::new(&cells(&block)), 26.0);
        let mut inwards = cells(&block);
        inwards.tri.iter_mut().for_each(|t| t.swap(1, 2));
        solid(&Body::new(&inwards), 26.0);
        inwards.n.iter_mut().for_each(|n| *n = -*n);
        solid(&Body::new(&inwards), 26.0);
    }

    #[test]
    fn a_sheet_looks_where_its_normals_do() {
        let mut m = shapes::plane(2.0, 2.0);
        m.tri.iter_mut().for_each(|t| t.swap(1, 2));
        let b = Body::new(&m);
        assert!(!b.is_solid() && b.n.iter().all(|n| *n == V3::Y));
        assert!(b.tri.iter().all(|t| (b.p[t[1] as usize] - b.p[t[0] as usize]).cross(b.p[t[2] as usize] - b.p[t[0] as usize]).y > 0.0));
    }

    /// A solid whose corners have no normals gets them from its faces.
    #[test]
    fn normals_are_one_long() {
        let mut m = cells(&[[0, 0, 0]]);
        m.n[..8].iter_mut().for_each(|n| *n = V3::ZERO);
        m.n[8..].iter_mut().for_each(|n| *n = *n * 3.0);
        solid(&Body::new(&m), 1.0);
    }
}
