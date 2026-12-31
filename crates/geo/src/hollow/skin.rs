//! A closed surface as triangles that know what lies beside them, parted into
//! pieces that do not break outwards.

use super::pieces::{Facet, Side};
use crate::mesh::Mesh;
use em_base::{Fx8, V3x8, LANES, V3};
use std::collections::{HashMap, HashSet, VecDeque};

pub(super) const NONE: u32 = u32::MAX;

/// Breaks between two faces below this angle are taken for the sides of something
/// round, in radians.
pub(super) const ROUND: f32 = 0.35;

pub(super) struct Skin<'m> {
    pub m: &'m Mesh,
    /// What is closer together is in the same place.
    pub slack: f32,
    /// Corners that lie in the same place are one.
    pub corners: Vec<V3>,
    /// Which one each corner of the mesh is.
    pub at: Vec<u32>,
    /// All of them once more, eight at a time.
    eights: Vec<V3x8>,
    pub tri: Vec<[u32; 3]>,
    /// The number of each triangle in the mesh.
    pub of: Vec<u32>,
    pub n: Vec<V3>,
    /// The triangle over the side across from each corner.
    beside: Vec<[u32; 3]>,
}

impl<'m> Skin<'m> {
    /// Nothing if there is a gap in it. What lies closer together than `slack` is
    /// in the same place.
    pub fn new(m: &'m Mesh, slack: f32) -> Option<Skin<'m>> {
        let (corners, at) = joined(&m.p, slack);
        let (of, tri): (Vec<u32>, Vec<[u32; 3]>) = (0..).zip(m.tri.iter().map(|t| t.map(|i| at[i as usize]))).filter(|(_, t)| whole(t)).unzip();
        // Every side by its ends, and which way it is taken.
        let mut sides: Vec<(u32, u32, bool, u32)> = vec![];
        for (t, c) in tri.iter().enumerate() {
            sides.extend((0..3).map(|k| (c[(k + 1) % 3], c[(k + 2) % 3], (t * 3 + k) as u32)).map(|(a, b, i)| (a.min(b), a.max(b), a < b, i)));
        }
        sides.sort_unstable();
        let mut beside = vec![[NONE; 3]; tri.len()];
        for same in sides.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
            if 2 * same.iter().filter(|s| s.2).count() != same.len() {
                return None;
            }
            if let [a, b] = same {
                beside[a.3 as usize / 3][a.3 as usize % 3] = b.3 / 3;
                beside[b.3 as usize / 3][b.3 as usize % 3] = a.3 / 3;
            }
        }
        let eights = corners.chunks(LANES).map(|c| V3x8::from_lanes(|l| c[l.min(c.len() - 1)])).collect();
        let mut skin = Skin { m, slack, corners, at, eights, tri, of, n: vec![], beside };
        skin.n = (0..skin.tri.len()).map(|t| skin.face(t)).collect();
        Some(skin)
    }

    pub fn places(&self, t: usize) -> [V3; 3] {
        self.tri[t].map(|i| self.corners[i as usize])
    }

    fn normals(&self, t: usize) -> [V3; 3] {
        self.m.tri[self.of[t] as usize].map(|i| self.m.n[i as usize])
    }

    /// Which way a triangle faces. Where its corners agree on that they know it better
    /// than three places do.
    fn face(&self, t: usize) -> V3 {
        let ([a, b, c], own) = (self.places(t), self.normals(t));
        let n = (b - a).cross(c - a).norm();
        if own.iter().all(|o| (*o - own[0]).len() < 1e-4) && own[0].dot(n) > 0.99 { own[0].norm() } else { n }
    }

    /// Which way the surface looks at corner `k` of a triangle, if that is a side of
    /// something round.
    pub fn facing(&self, t: usize, k: usize) -> V3 {
        let round = self.normals(t)[k];
        if round.dot(self.n[t]) > (0.5 * ROUND).cos() { round } else { self.n[t] }
    }

    /// The triangles around each corner.
    pub fn around(&self) -> Vec<Vec<u32>> {
        let mut around = vec![vec![]; self.corners.len()];
        self.tri.iter().zip(0..).for_each(|(c, t)| c.iter().for_each(|&i| around[i as usize].push(t)));
        around
    }

    /// The triangle over the side across from corner `k`.
    pub fn over(&self, t: usize, k: usize) -> Option<usize> {
        Some(self.beside[t][k] as usize).filter(|&o| o < self.tri.len())
    }

    /// Those beside a triangle, and how much the surface breaks between.
    pub fn beside(&self, t: usize) -> impl Iterator<Item = (usize, f32)> + '_ {
        (0..3).filter_map(move |k| self.over(t, k).map(|o| (o, self.breaks(t, k))))
    }

    /// How much the surface breaks over a side, more than nothing if it does so
    /// outwards.
    fn breaks(&self, t: usize, k: usize) -> f32 {
        let o = self.beside[t][k] as usize;
        let far = (self.n[t] - self.n[o]).len();
        let across = self.tri[o].iter().find(|i| !self.tri[t].contains(i)).map_or(V3::ZERO, |&i| self.corners[i as usize] - self.places(t)[(k + 1) % 3]);
        let high = across.dot(self.n[t]);
        if far < 1e-4 || high.abs() < self.slack { 0.0 } else { -far.copysign(high) }
    }

    /// Whether none of the body stands out over the plane of a triangle by more than
    /// `slack`.
    fn is_under(&self, t: usize, slack: f32) -> bool {
        let n = V3x8::splat(self.n[t]);
        let high = Fx8::splat(self.n[t].dot(self.places(t)[0]) + slack);
        self.eights.iter().all(|p| p.dot(n).lt(high).all())
    }

    /// Whether it is under all of them. It is if the surface hangs together and breaks
    /// inwards nowhere; where it does one has to look.
    pub fn is_convex(&self, slack: f32) -> bool {
        let (mut seen, mut open, mut count) = (vec![false; self.tri.len()], vec![0], 0);
        while let Some(t) = open.pop() {
            if std::mem::replace(&mut seen[t], true) {
                continue;
            }
            count += 1;
            let beside = self.beside[t];
            if beside.contains(&NONE) || (0..3).any(|k| self.breaks(t, k) < 0.0) && !self.is_under(t, slack) {
                return false;
            }
            open.extend(beside.map(|o| o as usize));
        }
        count == self.tri.len()
    }

    /// Which way these triangles face and how high up they lie, if they are flat and all
    /// of the body is under them.
    pub fn plane(&self, these: &[usize]) -> Option<(V3, f32)> {
        let first = these[0];
        let (n, high) = (self.n[first], self.n[first].dot(self.places(first)[0]));
        let flat = |&t: &usize| (self.n[t] - n).len() < 1e-4 && self.places(t).iter().all(|p| (p.dot(n) - high).abs() < self.slack);
        (these.iter().all(flat) && self.is_under(first, self.slack)).then_some((n, high))
    }

    /// Whether what lies under a triangle by `wall` still is one that lies as it
    /// does, with sides that have kept more than such a `share` of their length: where
    /// the surface is rounder than that there is nothing.
    pub fn reaches(&self, t: usize, wall: f32, share: f32) -> bool {
        let (p, n) = (self.places(t), self.normals(t));
        (0..3).all(|k| {
            let side = p[(k + 1) % 3] - p[k];
            side.dot(side - (n[(k + 1) % 3] - n[k]) * wall) > share * side.len2()
        })
    }

    /// The piece that each triangle belongs to, and how many there are.
    pub fn pieces(&self, wall: f32) -> (Vec<u32>, usize) {
        let deep: Vec<bool> = (0..self.tri.len()).map(|t| self.reaches(t, wall, 0.1)).collect();
        let next = |t: usize| self.beside(t).filter(|(_, breaks)| *breaks <= ROUND).map(|(o, _)| o);
        let (mut piece, mut count) = (vec![NONE; self.tri.len()], 0);
        let mut grow = |piece: &mut Vec<u32>, first: usize, on: &dyn Fn(usize) -> bool| {
            let mut open = vec![first];
            piece[first] = count;
            while let Some(t) = open.pop() {
                for o in next(t).filter(|&o| on(o)) {
                    if piece[o] == NONE {
                        piece[o] = count;
                        open.push(o);
                    }
                }
            }
            count += 1;
        };
        for t in (0..self.tri.len()).filter(|&t| deep[t]) {
            if piece[t] == NONE {
                grow(&mut piece, t, &|o| deep[o]);
            }
        }
        // What is rounder goes to the pieces around it, half to one and half to the
        // other: the hollow has an edge there.
        let mut open: VecDeque<usize> = (0..self.tri.len()).filter(|&t| piece[t] != NONE).collect();
        while let Some(t) = open.pop_front() {
            for o in next(t) {
                if piece[o] == NONE {
                    piece[o] = piece[t];
                    open.push_back(o);
                }
            }
        }
        for t in 0..self.tri.len() {
            if piece[t] == NONE {
                grow(&mut piece, t, &|_| true);
            }
        }
        (piece, count as usize)
    }

    /// All triangles for one who measures distances, where each is in one of these
    /// pieces.
    pub fn facets(&self, piece: &[u32]) -> Vec<Facet> {
        let around = self.around();
        // Each face around a corner counts by its angle there.
        let look = |i: u32| {
            let angle = |t: usize| {
                let k = self.tri[t].iter().position(|c| *c == i).expect("it is around this corner");
                let (p, q) = (self.places(t), |j: usize| (k + j) % 3);
                (p[q(1)] - p[k]).norm().dot((p[q(2)] - p[k]).norm()).clamp(-1.0, 1.0).acos()
            };
            around[i as usize].iter().fold(V3::ZERO, |sum, &t| sum + self.n[t as usize] * angle(t as usize))
        };
        let looks: Vec<V3> = (0..self.corners.len() as u32).map(look).collect();
        // How far the faces around its corners face away from a triangle.
        let bend = |t: usize| self.tri[t].iter().flat_map(|&i| &around[i as usize]).map(|&o| (self.n[o as usize] - self.n[t]).len()).fold(0.0, f32::max);
        let side = |t: usize, k: usize| {
            let o = self.beside[t][k];
            let n = self.n[t] + if o == NONE { V3::ZERO } else { self.n[o as usize] };
            if o == NONE || piece[o as usize] != piece[t] {
                return Side { n, within: true, outside: true, end: true, lean: 0.0 };
            }
            // Twice the sine of half the angle, and from that its tangent.
            let breaks = self.breaks(t, k);
            let sin = 0.5 * breaks;
            Side { n, within: breaks < 0.0, outside: breaks > 0.0, end: false, lean: sin / (1.0 - sin * sin).max(1e-6).sqrt() }
        };
        (0..self.tri.len()).map(|t| Facet { sides: [0, 1, 2].map(|k| side(t, k)), looks: self.tri[t].map(|i| looks[i as usize]), bend: bend(t), ..Facet::new(self.places(t), self.n[t]) }).collect()
    }
}

/// Whether a triangle has three corners: others vanish when places are joined.
pub(super) fn whole(t: &[u32; 3]) -> bool {
    t[0] != t[1] && t[1] != t[2] && t[2] != t[0]
}

/// The borders of some triangles, corner by corner, with these on the left.
pub(super) fn borders(tri: &[[u32; 3]]) -> Vec<Vec<u32>> {
    let sides = || tri.iter().filter(|t| whole(t)).flat_map(|t| (0..3).map(|k| (t[k], t[(k + 1) % 3])));
    let all: HashSet<(u32, u32)> = sides().collect();
    let open: Vec<(u32, u32)> = sides().filter(|(a, b)| !all.contains(&(*b, *a))).collect();
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    open.iter().for_each(|(a, b)| next.entry(*a).or_default().push(*b));
    let mut out = vec![];
    for (start, _) in open {
        let (mut at, mut ring) = (start, vec![]);
        while let Some(to) = next.get_mut(&at).and_then(Vec::pop) {
            ring.push(at);
            at = to;
        }
        if !ring.is_empty() {
            out.push(ring);
        }
    }
    out
}

/// One of all places that lie closer together than `slack`, and which of these each
/// one is.
pub(super) fn joined(p: &[V3], slack: f32) -> (Vec<V3>, Vec<u32>) {
    let (mut all, mut known): (Vec<V3>, HashMap<[i32; 3], Vec<u32>>) = (vec![], HashMap::new());
    let cell = |p: V3| (p * (0.1 / slack)).map(f32::floor);
    let at = p
        .iter()
        .map(|&p| {
            // Mostly all that is so close is in one cell.
            let (lo, hi) = (cell(p - V3::splat(slack)), cell(p + V3::splat(slack)));
            for k in 0..8 {
                let c = [0, 1, 2].map(|a| if k >> a & 1 == 0 { lo[a] } else { hi[a] } as i32);
                if (0..3).any(|a| k >> a & 1 == 1 && lo[a] == hi[a]) {
                    continue;
                }
                if let Some(&i) = known.get(&c).and_then(|some| some.iter().find(|&&i| (all[i as usize] - p).map(f32::abs).max_comp() <= slack)) {
                    return i;
                }
            }
            all.push(p);
            known.entry(cell(p).to_array().map(|v| v as i32)).or_default().push(all.len() as u32 - 1);
            all.len() as u32 - 1
        })
        .collect();
    (all, at)
}
