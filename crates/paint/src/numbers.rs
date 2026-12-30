//! By which number everything in a picture goes. Where two of them meet there is a line, and each has its own look.

use crate::shown::Shown;
use crate::tones::{Look, NOWHERE};
use std::collections::HashMap;
use std::sync::Arc;

/// All numbers have to go into two bytes, and those of the faces where bodies are cut come after these.
const MOST: usize = 60000;
/// Triangles take so many numbers in turn. In a mesh of rows neighbours are a row apart, and no row is as long as a prime number or a
/// few of them: that tells each triangle from those beside it.
const TURNS: [usize; 6] = [16381, 4093, 1021, 251, 61, 13];

/// The numbers of one thing: one for each of its materials, and that so many times over.
#[derive(Copy, Clone)]
pub struct Own {
    first: u32,
    slots: u32,
    turns: u32,
}

impl Own {
    /// That of triangle `t`, which has the material in `slot`.
    #[inline(always)]
    pub fn of(&self, t: usize, slot: usize) -> u32 {
        (self.first + t as u32 % self.turns * self.slots + slot as u32).min(MOST as u32)
    }
}

/// Numbers for all that is `shown`, and for every triangle of it if there are to be `wires` along them; and what is seen under each.
pub fn numbers(shown: &[Shown], wires: bool) -> (Vec<Own>, Vec<Look>) {
    // If there are not enough for all, the copies of a thing share those of the first.
    let fewest = if wires { TURNS[TURNS.len() - 1] } else { 1 };
    let shared = shown.iter().map(|s| s.looks.len()).sum::<usize>() * fewest > MOST;
    let mut known = HashMap::new();
    let whose: Vec<usize> = shown.iter().enumerate().map(|(k, s)| {
        let kind = || (Arc::as_ptr(&s.item.shape), s.item.materials.iter().map(Arc::as_ptr).collect::<Vec<_>>());
        if shared { *known.entry(kind()).or_insert(k) } else { k }
    }).collect();
    let owners = shown.iter().enumerate().filter(|(k, _)| whose[*k] == *k);
    let turns = if wires { turns(owners.map(|(_, s)| s.looks.len()).sum()) } else { 1 };
    let mut looks = vec![Look { tone: NOWHERE, hides: 0.0 }];
    let mut all: Vec<Own> = vec![];
    for (k, s) in shown.iter().enumerate() {
        let turns = turns.min(s.surface().tri.len()).max(1);
        let own = Own { first: looks.len() as u32, slots: s.looks.len() as u32, turns: turns as u32 };
        if whose[k] == k {
            (0..turns).for_each(|_| looks.extend(&s.looks));
        }
        all.push(*all.get(whose[k]).unwrap_or(&own));
    }
    looks.truncate(MOST + 1);
    (all, looks)
}

/// How many numbers there are for the triangles of each of so many surfaces.
fn turns(surfaces: usize) -> usize {
    TURNS.into_iter().find(|n| n * surfaces < MOST).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_more_there_is_the_fewer_numbers_each_has() {
        for (surfaces, n) in [(1, 16381), (4, 4093), (300, 61), (90000, 1)] {
            assert_eq!(turns(surfaces), n);
        }
    }
}
