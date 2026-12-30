//! The faces of a body as it was meant: a mesh has only triangles, but those on top
//! of a plate are one flat face, and those around a hole are one round one.
//!
//! What is flat has been put together. Where the surface goes on from piece to piece
//! without an edge, one that is round is looked for that all of them are on. If
//! there is none, it is looked for on a few that lie side by side, and then all
//! others that lie on it are added [Schnabel and others 2007]. Whatever is on no
//! such surface stays flat pieces.

use super::pieces::{Piece, Skin};
use super::surface::{about, across, Outline, Surface};
use crate::sides::LONE;
use crate::wide::{dot, sub, W3};
use em_base::par;
use std::collections::{HashMap, HashSet};
use std::f64::consts::TAU;

/// Along each way that it bends something round has so many corners, or it is so
/// by chance.
const ROWS: usize = 5;
/// And it turns so far, 20 degrees, if it is not all of a patch: a few pieces of
/// anything smooth are all but round.
const TURN: f64 = 0.35;
/// So many corners are enough to tell a surface by, or to begin with.
const TOLD: usize = 100;
const FEW: usize = 40;
/// After so many vain tries one after the other nothing more is looked for in a
/// patch.
const TRIES: usize = 200;
/// A strip that is so thin, by its area and its length, may look anywhere.
const THIN: f64 = 0.05;

/// The faces of a skin.
pub struct Faces {
    pub surfaces: Vec<Surface>,
    /// Which of them each triangle belongs to.
    pub of: Vec<u32>,
}

impl Faces {
    pub fn of(skin: &Skin) -> Faces {
        let (pieces, piece) = skin.pieces();
        let round = Round { skin, pieces: &pieces };
        let patches = round.patches();
        let mut face = vec![LONE; pieces.len()];
        let mut surfaces = vec![];
        for (s, all) in par::map(patches.len(), |k| round.faces(&patches[k])).into_iter().flatten() {
            all.iter().for_each(|&k| face[k as usize] = surfaces.len() as u32);
            surfaces.push(s);
        }
        for (f, p) in face.iter_mut().zip(&pieces).filter(|(f, _)| **f == LONE) {
            *f = surfaces.len() as u32;
            surfaces.push(Surface::Flat { at: p.middle, up: p.up });
        }
        Faces { surfaces, of: piece.iter().map(|&k| face[k as usize]).collect() }
    }
}

/// What is needed to look for something round.
struct Round<'a> {
    skin: &'a Skin,
    pieces: &'a [Piece],
}

/// A surface and pieces on it that hang together.
type Found = (Surface, Vec<u32>);

impl Round<'_> {
    fn piece(&self, k: u32) -> &Piece {
        &self.pieces[k as usize]
    }

    fn area(&self, all: &[u32]) -> f64 {
        all.iter().map(|&k| self.piece(k).area).sum()
    }

    /// Small pieces from `first` on that hang together without an edge, of which
    /// `with` is true.
    fn grown(&self, first: u32, with: impl Fn(u32) -> bool) -> Vec<u32> {
        let mut seen = HashSet::from([first]);
        let mut all: Vec<u32> = Some(first).into_iter().filter(|k| with(*k)).collect();
        let mut k = 0;
        while let Some(&p) = all.get(k) {
            all.extend(self.piece(p).beside.iter().copied().filter(|&o| self.piece(o).small && seen.insert(o) && with(o)));
            k += 1;
        }
        all
    }

    /// All small pieces, by which hang together.
    fn patches(&self) -> Vec<Vec<u32>> {
        let mut seen = vec![false; self.pieces.len()];
        let mut all = vec![];
        for first in (0..seen.len() as u32).filter(|&k| self.piece(k).small) {
            if !seen[first as usize] {
                let patch = self.grown(first, |_| true);
                patch.iter().for_each(|&k| seen[k as usize] = true);
                all.push(patch);
            }
        }
        all.into_iter().filter(|p| p.len() > 1).collect()
    }

    /// Corners of `all`, and which way the surface looks there: about `most` of them.
    fn told(&self, all: &[u32], most: usize) -> Vec<(W3, W3)> {
        let corners = || all.iter().flat_map(|&k| &self.piece(k).tri).flat_map(|&t| (0..3).map(move |k| (t, k)));
        let step = corners().count().div_ceil(most);
        corners().step_by(step).map(|(t, k)| (self.skin.corners(t)[k], self.skin.ups[t as usize][k])).collect()
    }

    /// Surfaces through all of `set`.
    fn through(&self, set: &[u32], most: usize) -> Vec<Surface> {
        let sides: Vec<(W3, W3)> = set.iter().step_by(set.len().div_ceil(most)).map(|&k| self.piece(k)).map(|p| (p.middle, p.up)).collect();
        Surface::round(&self.told(set, most), &sides, self.skin.near)
    }

    /// Is piece `k` on `s`, with all of its corners and as one of many steps around it?
    fn is_on(&self, k: u32, s: &Surface) -> bool {
        let p = self.piece(k);
        let far = |i: &u32| {
            let d = sub(self.skin.p[*i as usize], self.skin.p[p.corners[0] as usize]);
            dot(d, d)
        };
        let thin = || p.area < THIN * p.corners.iter().map(far).fold(0.0, f64::max);
        let looks = |t: &u32| self.skin.corners(*t).into_iter().zip(self.skin.ups[*t as usize]).all(|c| s.looks(&c, self.skin.near));
        let on = |i: &u32| {
            let c = self.skin.p[*i as usize];
            s.off(c).abs() <= self.skin.near && s.is_step(p.middle, c)
        };
        p.corners.iter().all(on) && p.tri.iter().all(looks) && (dot(s.up(p.middle), p.up) > 0.9 || thin())
    }

    /// The round faces of a patch.
    fn faces(&self, patch: &[u32]) -> Vec<Found> {
        if let Some(s) = self.through(patch, TOLD).into_iter().find(|s| patch.iter().all(|&k| self.is_on(k, s)) && self.bends(s, patch, 0.0)) {
            return vec![(s, patch.to_vec())];
        }
        let mut free: HashSet<u32> = patch.iter().copied().collect();
        let mut faces = vec![];
        loop {
            // The larger ones have the first word: a part of a ball may be on a cone.
            let mut found = self.parts(patch, &free);
            found.sort_by(|a, b| self.area(&b.1).total_cmp(&self.area(&a.1)));
            let before = faces.len();
            for (s, all) in found {
                // What another has taken may have cut it in two.
                let mut left: HashSet<u32> = all.iter().copied().filter(|k| free.contains(k)).collect();
                for k in all {
                    let own = self.grown(k, |o| left.contains(&o));
                    own.iter().for_each(|o| _ = left.remove(o));
                    if self.bends(&s, &own, TURN) {
                        own.iter().for_each(|o| _ = free.remove(o));
                        faces.push((s, own));
                    }
                }
            }
            if faces.len() == before {
                return faces;
            }
        }
    }

    /// Surfaces that parts of the pieces of a patch that are still `free` are on, and
    /// those parts, which may overlap.
    fn parts(&self, patch: &[u32], free: &HashSet<u32>) -> Vec<Found> {
        let mut found: Vec<Found> = vec![];
        let mut done: HashSet<u32> = HashSet::new();
        // On which of the finds that are not worth it each piece is: apart for those
        // from three pieces, since a simpler surface may go through these.
        let mut vain: [HashMap<u32, Vec<usize>>; 2] = Default::default();
        let (mut tried, mut last) = (0, 0);
        // From all over the patch, one far from the next: so what has most pieces is
        // found soon.
        let mut order: Vec<(u32, u32)> = (0u32..).map(|i| i.wrapping_mul(0x9e37_79b9)).zip(patch.iter().copied().filter(|k| free.contains(k))).collect();
        order.sort_unstable();
        for (k, set) in order.iter().flat_map(|&(_, k)| self.sets(k, free).into_iter().map(move |set| (k, set))) {
            let own = (set.len() == 3) as usize;
            let known = |p: &u32| vain[own].get(p).map_or(&[][..], |v| &v[..]);
            if done.contains(&k) || known(&k).iter().any(|f| set.iter().all(|p| known(p).contains(f))) {
                continue;
            }
            if tried == last + TRIES {
                break;
            }
            tried += 1;
            // One that goes on beyond them is no chance.
            let reached = self.through(&set, FEW).into_iter().filter_map(|s| self.settled(k, s, set.len(), free));
            if let Some((s, all)) = reached.reduce(|a, b| if b.1.len() > a.1.len() { b } else { a }) {
                if self.bends(&s, &all, TURN) {
                    last = tried;
                    done.extend(&all);
                    found.push((s, all));
                } else {
                    all.iter().for_each(|&p| vain[own].entry(p).or_default().push(tried));
                }
            }
        }
        found
    }

    /// All that is on `s` from piece `k` on, if there are more than `few`. All of
    /// them tell better where it is than those that it was made from, and then more
    /// may be on it.
    fn settled(&self, k: u32, s: Surface, few: usize, free: &HashSet<u32>) -> Option<Found> {
        let reached = |s: Surface| (s, self.grown(k, |o| free.contains(&o) && self.is_on(o, &s)));
        let mut best = reached(s);
        let mut before = few;
        while best.1.len() > before {
            before = best.1.len();
            let next = reached(best.0.settled(&self.told(&best.1, TOLD), self.skin.near));
            if next.1.len() >= before {
                best = next;
            }
        }
        Some(best).filter(|b| b.1.len() > few)
    }

    /// Piece `k` with those beside it that may be on a surface with it: with all,
    /// and with one on each side that do not touch.
    fn sets(&self, k: u32, free: &HashSet<u32>) -> Vec<Vec<u32>> {
        let beside: Vec<u32> = self.piece(k).beside.iter().copied().filter(|o| free.contains(o)).collect();
        let apart = |a: u32, b: u32| !self.piece(a).corners.iter().any(|c| self.piece(b).corners.contains(c));
        let pairs = (0..beside.len()).flat_map(|i| (0..i).map(move |j| (i, j))).map(|(i, j)| [beside[j], beside[i]]).filter(|[a, b]| apart(*a, *b));
        let all = Some([&[k], &beside[..]].concat()).filter(|_| beside.len() > 1);
        all.into_iter().chain(pairs.take(6).map(|[a, b]| vec![a, k, b])).collect()
    }

    /// Whether these bend with it in more than a few steps and at least so far, and
    /// it is no surface that crosses itself.
    fn bends(&self, s: &Surface, all: &[u32], least: f64) -> bool {
        let Surface::Round { at, axis, outline, .. } = *s else { return false };
        let [x, y] = across(axis);
        let corners = || all.iter().flat_map(|&k| &self.piece(k).corners).map(|&i| about(at, axis, self.skin.p[i as usize]));
        let turns = |mut angles: Vec<f64>| {
            angles.sort_by(f64::total_cmp);
            angles.dedup_by(|a, b| *a - *b < 1e-3);
            // The widest gap is what it does not go around.
            let round = angles.iter().zip(angles.iter().cycle().skip(1)).map(|(a, b)| (b - a).rem_euclid(TAU));
            angles.len() >= ROWS && TAU - round.fold(0.0, f64::max) >= least
        };
        let around = || turns(corners().filter(|c| c.0[0] > self.skin.near).map(|(_, way)| dot(way, y).atan2(dot(way, x))).collect());
        match outline {
            Outline::Line { .. } => around(),
            Outline::Arc { out: o, along: a, radius } => {
                let simple = o.abs() <= self.skin.near || o > radius;
                simple && turns(corners().map(|([out, along], _)| (along - a).atan2(out - o)).collect()) && around()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::Body;
    use crate::wide::{normal, unit};
    use em_base::v3;
    use em_geo::{shapes, Mesh};
    use std::f32::consts::TAU;

    /// How many faces are flat, upright, leaning, of a ball and of a ring.
    fn kinds(mesh: &Mesh) -> [usize; 5] {
        let body = Body::new(mesh);
        assert!(body.is_solid());
        let skin = Skin::of(&body);
        let faces = Faces::of(&skin);
        let mut out = [0; 5];
        for s in &faces.surfaces {
            out[match s {
                Surface::Flat { .. } => 0,
                Surface::Round { outline: Outline::Line { lean, .. }, .. } => 1 + (lean.abs() > 1e-4) as usize,
                Surface::Round { outline: Outline::Arc { out, .. }, .. } => 3 + (out.abs() > 1e-4) as usize,
            }] += 1;
        }
        // Every triangle lies on its face and looks the same way.
        for (t, &f) in (0..).zip(&faces.of) {
            let s = &faces.surfaces[f as usize];
            let c = skin.corners(t);
            assert!(c.iter().all(|c| s.off(*c).abs() <= skin.near));
            let up = normal(c);
            assert!(dot(up, up) < 1e-12 || dot(unit(up), s.up(c[0])) > 0.8, "{s:?}");
        }
        out
    }

    fn round(r: f32, n: usize) -> Vec<(f32, f32)> {
        (0..n).map(|k| (TAU * k as f32 / n as f32).sin_cos()).map(|(s, c)| (r * c, r * s)).collect()
    }

    /// A quarter of a circle in a profile.
    fn bow(x: f32, y: f32, r: f32, from: f32) -> impl Iterator<Item = (f32, f32)> {
        (0..=6).map(move |k| (from + TAU / 24.0 * k as f32).sin_cos()).map(move |(s, c)| (x + r * c, y + r * s))
    }

    #[test]
    fn a_box_with_soft_edges_has_twelve_round_ones_and_eight_corners() {
        assert_eq!(kinds(&shapes::rounded_box(v3(8.0, 4.0, 6.0), 0.5, 4)), [6, 12, 0, 8, 0]);
        assert_eq!(kinds(&shapes::rounded_box(v3(8.0, 4.0, 6.0), 0.0, 1)), [6, 0, 0, 0, 0]);
    }

    #[test]
    fn a_plate_with_holes_has_a_round_face_in_each() {
        let hole = |x: f32| round(0.6, 24).iter().map(|p| (p.0 + x, p.1)).collect::<Vec<_>>();
        let plate = [(-5.0, -2.0), (5.0, -2.0), (5.0, 2.0), (-5.0, 2.0)];
        assert_eq!(kinds(&shapes::extrude(&plate, &[hole(-3.0), hole(0.0), hole(3.0)], 1.0, 0.0)), [6, 3, 0, 0, 0]);
        // A nut has only the hole.
        assert_eq!(kinds(&shapes::extrude(&round(2.0, 6), &[round(1.0, 32)], 1.0, 0.0)), [8, 1, 0, 0, 0]);
    }

    #[test]
    fn what_is_turned_has_the_faces_of_its_profile() {
        assert_eq!(kinds(&shapes::sphere(2.0, 32)), [0, 0, 0, 1, 0]);
        assert_eq!(kinds(&shapes::lathe(&[(0.0, 0.0), (3.0, 0.0), (2.0, 4.0), (0.0, 4.0)], 48)), [2, 0, 1, 0, 0]);
        let soft: Vec<(f32, f32)> = Some((0.0, 0.0)).into_iter().chain(bow(2.5, 0.5, 0.5, -TAU / 4.0)).chain(bow(2.5, 3.5, 0.5, 0.0)).chain([(0.0, 4.0)]).collect();
        assert_eq!(kinds(&shapes::lathe(&soft, 48)), [2, 1, 0, 0, 2]);
    }
}
