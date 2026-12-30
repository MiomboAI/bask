//! The most that a film may ask for. A slip such as `res .0001`, or a loop in
//! a loop, would fill the memory of any machine for minutes and then end the
//! program. So there are limits, the same everywhere and far above what films
//! need, and whoever goes past one is told at once which it is.

use std::ops::RangeInclusive;

/// Things laid out one by one in a shot: copies, and the parts of things too.
pub const THINGS: usize = 200_000;
/// Rounds of all its loops.
pub const ROUNDS: usize = 2_000_000;
/// Things that run into each other, each to be followed on its way or laid in
/// a heap, and those that lie on one another.
pub const LOOSE: usize = 1_000;
pub const STACKED: usize = 5_000;
/// Triangles of all shapes of a shot, each counted once however many copies
/// there are of it.
pub const TRIANGLES: usize = 16_000_000;
/// Values that are worked out for one solid, and heights for one field.
const VALUES: f32 = 2.56e8;
const HEIGHTS: f32 = 2e6;
/// Steps along a side of either.
const STEPS: f32 = 1024.0;
const RIDGES: f32 = 4096.0;
/// Sides of a cloth in cm, and cm² of it where it hangs and where it falls on
/// things.
pub const WIDE: f32 = 2_000.0;
pub const HUNG: f32 = 1e6;
pub const DRAPED: f32 = 4e5;
/// Letters of one text.
pub const LETTERS: usize = 2_000;
/// Signs in a row in one expression, and brackets, branches and blocks inside
/// each other. With every one the program that reads them takes a step down.
pub const SIGNS: usize = 2_000;
pub const BRACKETS: usize = 200;
pub const BLOCKS: usize = 100;
/// Pixels along a side of the picture, and pictures in a second.
pub const SIDE: RangeInclusive<usize> = 16..=8_192;
pub const RATE: RangeInclusive<f32> = 1.0..=1_000.0;

/// The least distance between the points of a net through a box of the size
/// `s`, at each of which so many `parts` have a value.
pub fn net([x, y, z]: [f32; 3], parts: usize) -> f32 {
    (x.max(y).max(z) / STEPS).max((x * y * z * parts as f32 / VALUES).cbrt())
}

/// The same for the heights of a field, `x` by `z`.
pub fn ridges(x: f32, z: f32) -> f32 {
    (x.max(z) / RIDGES).max((x * z / HEIGHTS).sqrt())
}
