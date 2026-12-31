//! Inner corners that no cutter gets into.
//!
//! A cutter is round, so it leaves a corner between two walls round. One that stands on one
//! of the two faces and goes along the other makes a sharp one, if there is room for it above
//! that face. A wall that leans over it takes a cutter that leans as well, and what is only
//! covered a little takes one with a head on a thin neck, as the slots of a machine's table do.

use super::form::Form;
use super::Craft;
use crate::sides::{Sides, LONE};
use crate::wide::{cross, dot, far, sub, unit, wide, W3};
use em_base::V3;
use em_geo::{Ray, Shape};
use std::array::from_fn;

/// Faces between which it turns less than this, by the cosine, are one that is round, or
/// what a cutter leaves between them nobody sees.
const TURNS: f64 = 0.82;
/// A corner that goes on into another by less than this is round about something: it was
/// turned, or a cutter went around there.
const BENDS: f64 = 0.85;
/// But the other is as long as this part of it at least, or else it is only its end that is
/// round.
const ALIKE: f64 = 0.25;
/// Half as wide as the cutter that is tried, cm.
const CUTTER: f64 = 0.05;
/// Corners shorter than this, cm, are none that one sees.
const SHORT: f64 = 0.05;
/// Sharper than that, by the cosine as well, is where two round things touch.
const OVER: f64 = -0.95;

#[derive(Clone, Debug)]
pub struct Corners {
    pub count: usize,
    /// The middle of the longest, and how long that is.
    pub at: W3,
    pub long: f64,
}

struct Corner {
    /// Its places, which begins and which ends it, and the triangles on both sides.
    ends: [u32; 2],
    faces: [u32; 2],
    way: W3,
    long: f64,
}

/// Those in what is milled. What is not `joined` is made for itself, so it is in nobody's way.
pub fn corners(form: &Form, joined: &[u32]) -> Option<Corners> {
    let (places, joints) = form.body.joints();
    let tri: Vec<[u32; 3]> = form.body.tri.iter().map(|t| t.map(|i| joints[i as usize])).collect();
    let mate = Sides::of(&tri, &places).mate;
    let at = |i: u32| wide(places[i as usize]);
    let from = |s: u32| tri[s as usize / 3][s as usize % 3];
    let mut all: Vec<Corner> = vec![];
    for (s, m) in (0..).zip(mate.iter().copied()).filter(|(s, m)| *m != LONE && s < m) {
        let faces = [s / 3, m / 3];
        let looks = faces.map(|t| form.looks[t as usize]);
        let across = from(m - m % 3 + (m + 2) % 3);
        let ends = [from(s), from(m)];
        let way = sub(at(ends[1]), at(ends[0]));
        let milled = faces.iter().all(|t| form.craft[*t as usize] == Some(Craft::Milled));
        if milled && (OVER..TURNS).contains(&dot(looks[0], looks[1])) && dot(sub(at(across), at(ends[0])), looks[0]) > form.touch {
            all.push(Corner { ends, faces, way: unit(way), long: far(at(ends[0]), at(ends[1])) });
        }
    }
    if all.is_empty() {
        return None;
    }
    // Which others begin or end where one does.
    let mut meets: Vec<(u32, usize)> = all.iter().enumerate().flat_map(|(k, c)| c.ends.map(|e| (e, k))).collect();
    meets.sort_unstable();
    let there = |e: u32| meets[meets.partition_point(|m| m.0 < e)..].iter().take_while(move |m| m.0 == e).map(|m| m.1);
    let block = Block { form, joined, shape: form.shape() };
    let mut seen = vec![false; all.len()];
    let mut found: Option<Corners> = None;
    for first in 0..all.len() {
        if std::mem::replace(&mut seen[first], true) {
            continue;
        }
        // All that goes straight on from there is one corner.
        let mut line = vec![first];
        let mut round = false;
        let mut k = 0;
        while let Some(&c) = line.get(k) {
            for other in all[c].ends.into_iter().flat_map(there).filter(|o| *o != c) {
                let turn = dot(all[c].way, all[other].way).abs();
                if turn > 0.9999 {
                    if !std::mem::replace(&mut seen[other], true) {
                        line.push(other);
                    }
                } else if turn > BENDS && all[other].long > ALIKE * all[c].long {
                    round = true;
                }
            }
            k += 1;
        }
        let long: f64 = line.iter().map(|c| all[*c].long).sum();
        let longest = line.iter().map(|c| &all[*c]).max_by(|a, b| a.long.total_cmp(&b.long)).expect("one is there");
        let middle: W3 = from_fn(|k| 0.5 * (at(longest.ends[0])[k] + at(longest.ends[1])[k]));
        if round || long < SHORT || !block.has_no_room(longest, middle) {
            continue;
        }
        let best = found.get_or_insert(Corners { count: 0, at: middle, long });
        best.count += 1;
        if long > best.long {
            (best.at, best.long) = (middle, long);
        }
    }
    found
}

/// What a corner is cut out of.
struct Block<'a> {
    form: &'a Form,
    joined: &'a [u32],
    shape: Shape,
}

impl Block<'_> {
    /// Is there no room for a cutter on either face?
    fn has_no_room(&self, c: &Corner, middle: W3) -> bool {
        let looks = c.faces.map(|t| self.form.looks[t as usize]);
        let touch = self.form.touch;
        let own = self.of(c.faces[0]);
        // What a cutter meets that stands so, and which way it stood. If it is within matter it
        // is too thick for the slot, and that is another fault.
        let free = |from: W3, way: W3| self.first(own, from, way).is_none();
        let stands = |floor: W3, wall: W3| {
            // Away from the corner along the floor, to the side on which the wall is not.
            let along = cross(c.way, floor);
            let aside = unit(if dot(along, wall) < 0.0 { along.map(|x| -x) } else { along });
            let foot = from_fn(|k| middle[k] + 1.05 * CUTTER * aside[k] + 2.0 * touch * floor[k]);
            let over = dot(floor, wall).min(0.0);
            let way = unit(from_fn(|k| floor[k] - over * wall[k]));
            let (t, high) = self.first(own, foot, way)?;
            // The neck is as far from the wall as the head is high, and goes either way.
            let neck: W3 = from_fn(|k| foot[k] + high * aside[k]);
            let fits = self.first(own, foot, aside).is_none_or(|(_, wide)| wide > high + CUTTER);
            (!fits || !free(neck, way) && !free(neck, way.map(|x| -x))).then_some((t, way))
        };
        // Within another solid there is no corner. A line may meet just the edge of something,
        // so two are asked.
        let buried = || {
            [0.8, 1.25].iter().all(|part| {
                let out = unit(from_fn(|k| looks[0][k] + part * looks[1][k]));
                let there = from_fn(|k| middle[k] + 10.0 * touch * out[k]);
                self.first(own, there, out).is_some_and(|(t, _)| dot(self.form.looks[t as usize], out) > 0.0)
            })
        };
        let hits = [stands(looks[0], looks[1]), stands(looks[1], looks[0])];
        let narrow = |hit: &Option<(u32, W3)>| hit.is_some_and(|(t, way)| dot(self.form.looks[t as usize], way) > 0.0);
        hits.iter().all(Option::is_some) && !hits.iter().any(narrow) && !buried()
    }

    fn of(&self, t: u32) -> u32 {
        self.joined[self.form.solid[t as usize] as usize]
    }

    /// The triangle of its own that a line meets first, and how far off.
    fn first(&self, own: u32, from: W3, way: W3) -> Option<(u32, f64)> {
        let vector = |v: W3| V3::new(v[0] as f32, v[1] as f32, v[2] as f32);
        let mut begins = 0.0;
        loop {
            let mut ray = Ray { o: vector(from), d: vector(way), tmin: begins, tmax: f32::INFINITY };
            let (_, _, t) = self.shape.hit(&mut ray, 0.0).0?;
            if self.of(t) == own {
                return Some((t, ray.tmax as f64));
            }
            begins = ray.tmax * (1.0 + 1e-6) + 1e-7;
        }
    }
}
