//! Numbers that follow a pattern of places. Any four by four neighbours, be
//! they side by side or that many times four apart, share out what there is to
//! look at evenly among them.

use em_base::sampler::plain;
use em_base::{Fx8, Ix8, LANES};
use std::array::from_fn;

/// Places along the side of a square that looks everywhere once, and squares
/// along the side of one in which no look is the same.
pub const SIDE: usize = 4;
/// Order in which the places of a square take their turns: whoever comes next
/// is far away.
const TURNS: [[u32; SIDE]; SIDE] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// The number of the look that the place `(x, y)` has.
fn turn(x: usize, y: usize) -> u32 {
    let of = |x: usize, y: usize| TURNS[y % SIDE][x % SIDE];
    of(x, y) + of(x / SIDE, y / SIDE) * (SIDE * SIDE) as u32
}

/// Three numbers in [0, 1) for each of eight places, in the way `use_` of several that
/// know nothing of each other.
pub fn numbers(at: impl Fn(usize) -> (usize, usize), way: u32) -> [Fx8; 3] {
    let turns: [i32; LANES] = from_fn(|l| {
        let (x, y) = at(l);
        turn(x, y) as i32
    });
    plain(Ix8::from_array(turns), way)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_share_out_all_looks() {
        for (x, y) in [(0, 0), (4, 8), (1, 2), (7, 3)] {
            // Of any four by four places each has a turn of its own, and so have four by four
            // squares of them.
            let mut turns: Vec<u32> = (0..16).map(|i| TURNS[(y + i / 4) % SIDE][(x + i % 4) % SIDE]).collect();
            turns.sort();
            assert!(turns.into_iter().eq(0..16));
        }
        let mut turns: Vec<u32> = (0..256).map(|i| turn(i % 16, i / 16)).collect();
        turns.sort();
        assert!(turns.into_iter().eq(0..256));
    }

    #[test]
    fn four_by_four_places_look_everywhere() {
        // In quarters of a unit square along both sides one place each looks.
        let mut found = [0; 16];
        for k in [0, 8] {
            let [u, v, _] = numbers(|l| ((k + l) % 4, (k + l) / 4), 3);
            for l in 0..LANES {
                found[(v.lane(l) * 4.0) as usize * 4 + (u.lane(l) * 4.0) as usize] += 1;
            }
        }
        assert!(found.iter().filter(|n| **n > 0).count() >= 12, "{found:?}");
    }
}
