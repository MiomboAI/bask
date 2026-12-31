//! How many times a body goes around a place, told by a ray from there.
//!
//! The ray begins on an edge and goes where numbers without a common pattern lead. If it still
//! touches the border of a face, another one is sent: so what is told is never in doubt.

use crate::face::BOTH;
use crate::space::{across, cross, sign, Space, Spot};
use crate::tree::{Tree, NONE};
use crate::weave::{Bodies, Edge, Weave};
use crate::wide::W;
use crate::Fault;
use std::cell::OnceCell;

/// Ways of the rays, and one across each.
const WAYS: [[[i64; 3]; 2]; 8] = [
    [[7, 11, 5], [3, -1, 2]],
    [[-9, 5, 13], [1, 4, -3]],
    [[5, -13, 8], [2, 1, 5]],
    [[-6, -7, 11], [5, -2, 1]],
    [[14, 3, -10], [-1, 3, 4]],
    [[-3, 15, -4], [4, 1, -5]],
    [[11, -4, -9], [1, 5, 2]],
    [[-13, -9, -2], [2, -5, 3]],
];
/// So many are sent before it is given up.
const MOST: usize = 64;

pub struct Rays<'a> {
    space: &'a Space,
    bodies: &'a Bodies<'a>,
    trees: [OnceCell<Tree>; 2],
}

impl<'a> Rays<'a> {
    pub fn new(space: &'a Space, bodies: &'a Bodies<'a>) -> Rays<'a> {
        Rays { space, bodies, trees: Default::default() }
    }

    /// How many times body `k` goes around what a ray comes through that leaves an edge, and where
    /// that ray goes.
    pub fn from(&self, weave: &Weave, edge: &Edge, k: usize) -> Result<([i64; 3], i32), Fault> {
        let planes: Vec<u32> = weave.halves[edge.halves.clone()].iter().map(|h| h.plane).collect();
        for n in 0..MOST {
            let [way, side] = WAYS[n % WAYS.len()];
            if planes.iter().any(|p| self.along(*p, way) == 0) {
                continue;
            }
            let spot = self.space.between(edge.ends, [1 + (n / 3) as i64, 1 + (n / 5) as i64]);
            if let Some(times) = self.times(&spot, way, cross(way, side), &planes, k) {
                return Ok((way, times));
            }
        }
        Err(Fault::Tangled)
    }

    /// How much higher above a plane one step along `way` leads.
    fn along(&self, plane: u32, way: [i64; 3]) -> i128 {
        let n = self.space.planes[plane as usize].n;
        (0..3).map(|k| n[k] as i128 * way[k] as i128).sum()
    }

    /// None if it is in doubt.
    fn times(&self, from: &Spot, way: [i64; 3], up: [i64; 3], planes: &[u32], k: usize) -> Option<i32> {
        let first = [0, self.bodies.second][k];
        let mut near = vec![];
        self.tree(k).along(from.at, way.map(|w| w as f64), |i| near.push(first + i as usize));
        let mut times = 0;
        for number in near {
            let face = &self.bodies.faces[number];
            // Those in whose planes the edge lies are left behind, and none of them touches it
            // without being known there.
            if planes.contains(&face.plane) {
                continue;
            }
            let (height, along) = (self.space.height(face.plane, from), self.along(face.plane, way));
            let here = height.sign() == 0;
            if !here && height.sign() * sign(along) >= 0 {
                continue;
            }
            // Of the borders that the ray sees at its own height, how many are on one side of it.
            let sideways = across(self.space.planes[face.plane as usize].n, up);
            let mut within = false;
            for side in self.bodies.sides(number as u32).iter().filter(|s| s.on != BOTH) {
                let ends = side.ends.map(|p| self.space.further(up, p, from));
                let crosses = (ends[0] < 0) != (ends[1] < 0);
                if !crosses && !(here && ends[0] * ends[1] == 0) {
                    continue;
                }
                let plane = self.space.beside(side.line, face.plane);
                let own = self.space.height(plane, from);
                let beyond = if here { own.sign() } else { (own * W::of(along) - height * W::of(self.along(plane, way))).sign() * sign(along) };
                if beyond == 0 {
                    return None;
                }
                let n = self.space.planes[plane as usize].n;
                let leads = (0..3).fold(W::default(), |sum, k| sum + W::product(sideways[k], n[k] as i128)).sign();
                within ^= crosses && beyond * leads < 0;
            }
            if within && here {
                return None;
            }
            if within {
                times += if (along > 0) == face.up { 1 } else { -1 };
            }
        }
        Some(times)
    }

    fn tree(&self, k: usize) -> &Tree {
        let (first, second) = self.bodies.faces.split_at(self.bodies.second);
        self.trees[k].get_or_init(|| Tree::new([first, second][k].iter().map(|f| (f.reach, NONE))))
    }
}
