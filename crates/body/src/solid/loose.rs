//! What is left beside round faces and nets: flat faces, and loose ones, which lie as their
//! edges want.

use super::faces::{Faces, Sheet};
use super::grid::Steps;
use super::line::{Beside, Line};
use super::pieces::{next, Piece, Skin};
use super::surface::Surface;
use crate::sides::LONE;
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
        let same = |t: u32, m: u32| own(m) == own(t) && self.of[m as usize] == LONE;
        let crooked = left.iter().filter(|&&t| (3 * t..3 * t + 3).any(|s| self.leaves(skin, &flat(own(t)), s, |m| same(t, m)) > 2.0 * skin.near));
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

    /// How far would an edge along this side of a triangle leave the surface that this is on, or
    /// what is beyond, if it has only as much room as there is between those that are the
    /// `same`?
    pub fn leaves(&self, skin: &Skin, on: &Surface, s: u32, same: impl Fn(u32) -> bool) -> f64 {
        let m = skin.mate[s as usize];
        if m == LONE || self.of[m as usize / 3] == LONE {
            return 0.0;
        }
        let mut all = Beside { told: vec![on], nets: vec![] };
        self.add(&mut all, m, 1, true);
        let room = [false, true].map(|last| skin.around(s, last, &same).1);
        Line::of(&all, &[s, next(s)].map(|s| skin.at(s)), room, skin.near).1
    }
}

#[cfg(test)]
mod tests {
    use super::super::ends::tests::{exact, sheet};
    use std::f64::consts::{PI, TAU};
    use std::ops::Range;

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

    fn steps(across: Range<usize>, up: Range<usize>) -> impl Iterator<Item = [[f64; 2]; 4]> {
        let at = |i: usize, j: usize| [i, j].map(|i| i as f64);
        across.flat_map(move |i| up.clone().map(move |j| [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]))
    }

    /// The plane of a wide step beside a ball cuts that in a much smaller circle than goes
    /// through its corners.
    #[test]
    fn a_flat_step_beside_a_ball_goes_along_it() {
        // From the sixth row on it is no ball, and leans to one side.
        let cap = |u: f64, v: f64| {
            let (row, on) = (v.min(6.0), (v - 6.0).max(0.0));
            let ((s, c), (t, d)) = ((TAU * u / 12.0).sin_cos(), (PI * row / 18.0).sin_cos());
            [t * c * (1.0 + 0.1 * on) + 0.1 * on, d - 0.2 * on, t * s * (1.0 + 0.1 * on)]
        };
        let mut mesh = sheet(steps(0..12, 1..7), cap);
        mesh.tri.iter_mut().for_each(|t| t.swap(1, 2));
        mesh.n.iter_mut().for_each(|n| *n = -*n);
        // Some lean so far that there is room for the circle.
        assert_eq!(exact(&mesh), [8, 4, 24]);
    }

    /// Few steps are round by chance one way, and those beside them another way.
    #[test]
    fn what_is_round_by_chance_goes_along_what_is_beside_it() {
        let turn = |k: f64| (PI * k / 18.0).sin_cos();
        let bow = |u: f64, v: f64| {
            let ((s, c), (t, d), (m, n)) = (turn(u), turn(v - 1.0), turn(0.5));
            // Above the first of them it is straight across, and bends back around another axis.
            let (across, out) = (m * (2.0 * u - 1.0), n - 1.0 + d);
            if v <= 1.0 || u > 1.5 { [s, v, c] } else { [out * m + across * n, 1.0 + t, out * n - across * m] }
        };
        // What touches the other one lies as that wants, and the rest is flat.
        let [nets, flat, _] = exact(&sheet(steps(0..4, 0..1).chain(steps(0..1, 1..5)), bow));
        assert_eq!((nets, flat), (1, 3));
    }
}
