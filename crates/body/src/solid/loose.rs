//! What is left beside round faces and nets: flat faces, and loose ones, which lie as their
//! edges want.

use super::faces::{Faces, Sheet};
use super::grid::Steps;
use super::line::{Beside, Line};
use super::pieces::{next, Piece, Skin};
use super::surface::Surface;
use crate::sides::LONE;
use crate::wide::{cross, dot, sub, W3};
use std::f64::consts::TAU;
use std::mem::replace;

impl Faces {
    /// Add what there is on the left of an edge along so many sides of triangles from `first`
    /// on, or on the right of one that goes `back`.
    fn add<'a>(&'a self, all: &mut Beside<'a>, first: u32, many: usize, back: bool) {
        let face = self.of[first as usize / 3] as usize;
        match &self.sheets[face] {
            _ if self.loose[face] => {}
            Sheet::Told(s) => all.told.push(s),
            Sheet::Net(net) => {
                let [side, at] = self.along[&first];
                let part = net.sides[side].part(at, at + many);
                all.nets.push(if back { part.back() } else { part });
            }
        }
    }

    /// What there is on both sides of an edge along these sides of triangles.
    pub fn beside(&self, mate: &[u32], sides: &[u32]) -> Beside<'_> {
        let mut all = Beside::default();
        self.add(&mut all, sides[0], sides.len(), false);
        match mate[sides[sides.len() - 1] as usize] {
            // A rim is the same from both.
            LONE => self.add(&mut all, sides[0], sides.len(), false),
            m => self.add(&mut all, m, sides.len(), true),
        }
        all
    }

    /// Give those triangles faces that have none yet. They are flat, together with all others
    /// of the same of `pieces`, except where an edge would not stay in that plane: a triangle
    /// is loose there, and so is a step.
    pub fn fill(&mut self, steps: &Steps, pieces: &[Piece], piece: &[u32]) {
        let skin = steps.skin;
        let own = |t: u32| piece[t as usize] as usize;
        let left: Vec<u32> = (0..piece.len() as u32).filter(|&t| self.of[t as usize] == LONE).collect();
        let mut many = vec![0; pieces.len()];
        left.iter().for_each(|&t| many[own(t)] += 1);
        // A step that is not in one plane is loose if there is no more of these planes.
        let step = |t: u32| steps.is_step(t).then(|| steps.both(3 * t)).filter(|two| two.iter().all(|t| self.of[*t as usize] == LONE));
        let bent = left.iter().filter_map(|&t| step(t)).filter(|&[a, b]| own(a) != own(b) && many[own(a)] == 1 && many[own(b)] == 1);
        let flat = |k: usize| Surface::Flat { at: pieces[k].middle, up: pieces[k].up };
        let crooked = left.iter().filter(|&&t| (3 * t..3 * t + 3).any(|s| self.is_crooked(skin, &flat(own(t)), s, many[own(t)] == 1)));
        let whole = crooked.map(|&t| step(t).filter(|&[a, b]| own(a) == own(b)).map_or([t; 2], |two| two));
        for [a, b] in bent.chain(whole).collect::<Vec<_>>() {
            if [a, b].iter().all(|t| self.of[*t as usize] == LONE) {
                self.take([a, b].into_iter(), Sheet::Told(flat(own(a))), true);
            }
        }
        // What is left of a piece may be in parts now.
        for first in left {
            if self.of[first as usize] != LONE {
                continue;
            }
            let face = self.sheets.len() as u32;
            let mut next = vec![first];
            while let Some(t) = next.pop() {
                if replace(&mut self.of[t as usize], face) != face {
                    next.extend((3 * t..3 * t + 3).map(|s| skin.mate[s as usize]).filter(|m| *m != LONE).map(|m| m / 3).filter(|&m| self.of[m as usize] == LONE && own(m) == own(first)));
                }
            }
            self.take([].into_iter(), Sheet::Told(flat(own(first))), false);
        }
    }

    /// Would an edge along this side of a triangle leave the surface that this is on, or have
    /// no room there because it is `alone`?
    pub fn is_crooked(&self, skin: &Skin, on: &Surface, s: u32, alone: bool) -> bool {
        let m = skin.mate[s as usize];
        if m == LONE || self.of[m as usize / 3] == LONE {
            return false;
        }
        let mut all = Beside { told: vec![on], nets: vec![] };
        self.add(&mut all, m, 1, true);
        let [a, b, c] = [s, next(s), next(next(s))].map(|s| skin.at(s));
        let angle = |x: W3, y: W3| {
            let across = cross(x, y);
            if alone { dot(across, across).sqrt().atan2(dot(x, y)) } else { TAU }
        };
        Line::of(&all, &[a, b], [angle(sub(b, a), sub(c, a)), angle(sub(a, b), sub(c, b))], skin.near).1 > 2.0 * skin.near
    }
}

#[cfg(test)]
mod tests {
    use super::super::ends::tests::{exact, sheet};

    /// Three steps each way in the middle of a net are triangles around one place, of which none
    /// goes with those beside it.
    #[test]
    fn what_is_left_beside_a_net_goes_along_its_edges() {
        let at = |i: usize, j: usize| [i, j].map(|i| 0.25 * i as f64);
        let steps = (0..12 * 12).map(|n| (n / 12, n % 12)).filter(|(i, j)| ![i, j].iter().all(|i| (5..8).contains(*i)));
        let wave = |u: f64, v: f64| [u, 0.3 * (0.8 * u).sin() * (0.7 * v + 0.2 * u).cos(), -v];
        let mut mesh = sheet(steps.map(|(i, j)| [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]), wave);
        let around = [[5, 5], [6, 5], [7, 5], [8, 5], [8, 6], [8, 7], [8, 8], [7, 8], [6, 8], [5, 8], [5, 7], [5, 6]].map(|[i, j]| at(i, j));
        let fan = (0..12).map(|k| [around[k], around[(k + 1) % 12], [1.6, 1.65], [1.6, 1.65]]);
        let mut fan = sheet(fan, wave);
        fan.tri.retain(|t| t[2] % 4 != 3);
        mesh.append(&fan);
        let [nets, flat, _] = exact(&mesh);
        assert!(nets > 4 && flat == 0, "{nets} {flat}");
    }
}
