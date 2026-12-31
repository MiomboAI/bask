//! The flat pieces of a body: triangles in one plane that hang together.

use crate::body::Body;
use crate::curve::near;
use crate::sides::{Sides, LONE};
use crate::wide::{cross, dot, far, normal, plain, sub, unit, wide, W3};
use em_base::{par, Xf};
use std::array::from_fn;

/// A strip that is so thin, by its area and its length, may look anywhere.
const THIN: f64 = 0.05;
/// The cosine of the angle by which the surface may turn at a side that is no edge.
const SMOOTH: f64 = 0.99;
/// The same for sides of a piece that go one way.
const ONE_WAY: f64 = 0.995;
/// A mesh that looks at a corner as one of its flat pieces does, by the cosine of the angle
/// between them, is meant to be flat there.
pub const FLAT: f64 = 1.0 - 1e-6;
/// So many sides are looked at in one go.
const PART: usize = 1024;

/// The next side of the same triangle.
pub fn next(s: u32) -> u32 {
    s - s % 3 + (s + 1) % 3
}

/// What `one` says of so many.
pub fn every<T: Copy + Default + Send>(count: usize, one: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let mut all = vec![T::default(); count];
    par::chunks_mut(&mut all, PART, |k, part| part.iter_mut().enumerate().for_each(|(i, own)| *own = one(k * PART + i)));
    all
}

/// The triangles of a body between its places.
pub struct Skin {
    pub p: Vec<W3>,
    pub tri: Vec<[u32; 3]>,
    /// Which way the surface looks at each corner of them.
    pub ups: Vec<[W3; 3]>,
    /// The neighbour of every side, as `Sides` has it.
    pub mate: Vec<u32>,
    /// The same if the surface goes on there without an edge and is made of the same.
    on: Vec<u32>,
    /// Which run of the body each is in.
    pub run: Vec<usize>,
    /// How far a corner may be from where it is said to be, cm.
    pub near: f64,
}

pub struct Piece {
    pub corners: Vec<Corner>,
    pub middle: W3,
    pub up: W3,
    pub area: f64,
    pub thin: bool,
    /// It may be a part of something round: it has four sides at most, or is one triangle
    /// with crumbs beside it, or the surface looks another way at a corner of it.
    pub small: bool,
    /// Those that the surface goes on to without an edge.
    pub beside: Vec<u32>,
}

/// A place that a piece has, and which way the surface looks there.
pub struct Corner {
    pub place: u32,
    pub at: W3,
    pub up: W3,
}

impl Skin {
    pub fn of(body: &Body) -> Skin {
        let (places, joints) = body.joints();
        let tri: Vec<[u32; 3]> = body.tri.iter().map(|t| t.map(|i| joints[i as usize])).collect();
        let mate = Sides::of(&tri, &places).mate;
        let mut skin = Skin {
            p: places.into_iter().map(wide).collect(),
            tri,
            ups: body.tri.iter().map(|t| t.map(|i| wide(body.n[i as usize]))).collect(),
            mate,
            on: vec![],
            run: body.runs.iter().enumerate().flat_map(|(k, (_, run))| run.clone().map(move |_| k)).collect(),
            near: near(body.size(&Xf::ID)),
        };
        // Both say the same.
        skin.on = every(skin.mate.len(), |s| Some(skin.mate[s]).filter(|m| *m != LONE && *m > s as u32 && skin.goes_on(s as u32, *m)).unwrap_or(LONE));
        for s in 0..skin.on.len() {
            if skin.on[s] != LONE {
                let m = skin.on[s] as usize;
                skin.on[m] = s as u32;
            }
        }
        skin
    }

    fn goes_on(&self, s: u32, m: u32) -> bool {
        self.run[m as usize / 3] == self.run[s as usize / 3] && dot(self.up(s), self.up(next(m))) > SMOOTH && dot(self.up(next(s)), self.up(m)) > SMOOTH
    }

    pub fn corners(&self, t: u32) -> [W3; 3] {
        self.tri[t as usize].map(|i| self.p[i as usize])
    }

    /// The place at which a side begins.
    pub fn from(&self, s: u32) -> usize {
        self.tri[s as usize / 3][s as usize % 3] as usize
    }

    pub fn at(&self, s: u32) -> W3 {
        self.p[self.from(s)]
    }

    /// Which way the surface looks there.
    pub fn up(&self, s: u32) -> W3 {
        self.ups[s as usize / 3][s as usize % 3]
    }

    /// The same side of its neighbour, if the surface goes on there without an edge and is
    /// made of the same.
    pub fn beyond(&self, s: u32) -> Option<u32> {
        Some(self.on[s as usize]).filter(|m| *m != LONE)
    }

    /// Around the first end of this side of a triangle, or around its `last`, by all triangles
    /// from that one on that are the `same`: the side at which these end, and the angle that
    /// they have there.
    pub fn around(&self, side: u32, last: bool, same: impl Fn(u32) -> bool) -> (u32, f64) {
        let (mut s, mut angle) = (side, 0.0);
        loop {
            let end = if last { next(s) } else { s };
            let [x, y] = [next(end), next(next(end))].map(|c| sub(self.at(c), self.at(end)));
            let across = cross(x, y);
            angle += dot(across, across).sqrt().atan2(dot(x, y));
            s = if last { next(s) } else { next(next(s)) };
            match self.mate[s as usize] {
                m if m != LONE && m != side && same(m / 3) => s = m,
                _ => return (s, angle),
            }
        }
    }

    /// All pieces of those triangles that are not `taken`, and which of them each is in.
    pub fn pieces(&self, taken: &[bool]) -> (Vec<Piece>, Vec<u32>) {
        let normals: Vec<W3> = (0..self.tri.len() as u32).map(|t| normal(self.corners(t))).collect();
        let (pieces, of) = self.flat(taken, &normals);
        (pieces.into_iter().map(|tri| self.piece(tri, &of, &normals)).collect(), of)
    }

    /// Which piece each of those triangles is in that are not `taken`.
    pub fn planes(&self, taken: &[bool]) -> Vec<u32> {
        let normals: Vec<W3> = (0..self.tri.len() as u32).map(|t| normal(self.corners(t))).collect();
        self.flat(taken, &normals).1
    }

    /// The triangles of each piece, and which of them each is in. Two materials are in two.
    fn flat(&self, taken: &[bool], normals: &[W3]) -> (Vec<Vec<u32>>, Vec<u32>) {
        let sizes: Vec<f64> = normals.iter().map(|n| dot(*n, *n).sqrt()).collect();
        let twice = |t: u32| sizes[t as usize];
        // One that is hardly higher than a corner may be off does not know which
        // way it looks.
        let unsure = |t: u32| {
            let [a, b, c] = self.corners(t);
            let long = [sub(b, a), sub(c, b), sub(a, c)].iter().map(|d| dot(*d, *d)).fold(0.0, f64::max).sqrt();
            1e-3 + 2.0 * self.near * long / twice(t).max(1e-30)
        };
        // Each is as flat as its largest triangle.
        let mut order: Vec<u32> = (0..self.tri.len() as u32).filter(|t| !taken[*t as usize]).collect();
        order.sort_by(|a, b| twice(*b).total_cmp(&twice(*a)).then(a.cmp(b)));
        let mut of = vec![LONE; self.tri.len()];
        let mut pieces: Vec<Vec<u32>> = vec![];
        for first in order {
            if of[first as usize] != LONE {
                continue;
            }
            of[first as usize] = pieces.len() as u32;
            let (at, up) = (self.corners(first)[0], unit(normals[first as usize]));
            let within = |t: u32| {
                let on = self.corners(t).iter().all(|c| dot(sub(*c, at), up).abs() <= self.near);
                let turned = || far(cross(up, unit(normals[t as usize])), [0.0; 3]);
                // Thin ones may be folded over, but the surface looks one way there. Of
                // two sheets that lie on one another it does not.
                let looks = || self.ups[t as usize].iter().map(|n| dot(*n, up)).sum::<f64>();
                on && turned() < unsure(t) && looks() > -1.0
            };
            let mut tri = vec![first];
            let mut k = 0;
            while let Some(&t) = tri.get(k) {
                for m in (3 * t..3 * t + 3).map(|s| self.mate[s as usize]).filter(|m| *m != LONE).map(|m| m / 3) {
                    if of[m as usize] == LONE && !taken[m as usize] && self.run[m as usize] == self.run[t as usize] && within(m) {
                        of[m as usize] = pieces.len() as u32;
                        tri.push(m);
                    }
                }
                k += 1;
            }
            pieces.push(tri);
        }
        (pieces, of)
    }

    fn piece(&self, tri: Vec<u32>, of: &[u32], normals: &[W3]) -> Piece {
        let all = tri.iter().flat_map(|&t| self.tri[t as usize].into_iter().zip(self.ups[t as usize]));
        let mut corners: Vec<Corner> = all.map(|(place, up)| Corner { place, at: self.p[place as usize], up }).collect();
        corners.sort_by_key(|c| c.place);
        corners.dedup_by_key(|c| c.place);
        let sum = tri.iter().fold([0.0; 3], |s, &t| from_fn(|c| s[c] + normals[t as usize][c]));
        let middle = corners.iter().fold([0.0; 3], |m, c| from_fn(|k| m[k] + c.at[k] / corners.len() as f64));
        let (mut beside, mut ways): (Vec<u32>, Vec<W3>) = (vec![], vec![]);
        for s in tri.iter().flat_map(|t| 3 * t..3 * t + 3) {
            let m = self.mate[s as usize];
            if m != LONE && of[m as usize / 3] == of[s as usize / 3] {
                continue;
            }
            beside.extend(self.beyond(s).map(|m| of[m as usize / 3]).filter(|p| *p != LONE));
            let side = sub(self.at(next(s)), self.at(s));
            let way = unit(side);
            // One that is no longer than its ends may be off goes no way.
            if dot(side, side).sqrt() > 2.0 * self.near && ways.len() < 5 && ways.iter().all(|w| dot(*w, way) < ONE_WAY) {
                ways.push(way);
            }
        }
        beside.sort_unstable();
        beside.dedup();
        let on = |up: &W3| corners.iter().all(|c| dot(sub(c.at, middle), *up).abs() <= self.near);
        let up = Some(plain(sum)).filter(on).unwrap_or(unit(sum));
        let size = |n: W3| 0.5 * dot(n, n).sqrt();
        let area = size(sum);
        let small = ways.len() < 5 || area < 1.5 * size(normals[tri[0] as usize]) || corners.iter().any(|c| dot(c.up, up) < FLAT);
        let long = corners.iter().map(|c| sub(c.at, corners[0].at)).map(|d| dot(d, d)).fold(0.0, f64::max);
        Piece { corners, middle, up, area, thin: area < THIN * long, small, beside }
    }
}
