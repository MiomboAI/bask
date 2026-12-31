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
/// Things that flow, smoke or hang in a shot, each a simulation of its own.
pub const STIRRED: usize = 100;
/// Triangles of all shapes of a shot, each counted once however many copies
/// there are of it.
pub const TRIANGLES: usize = 16_000_000;
/// Those of all bodies that one line joins or cuts: with so many on bent surfaces
/// it takes ten seconds, as every one of them is a plane of its own.
pub const UNITED: usize = 500_000;
/// Time that a formula takes at one point, in nanoseconds, and that of a noise,
/// for comparison.
pub const FORMULA: f32 = 9_000.0;
pub const NOISE: f32 = 45.0;
/// Values that are worked out for one solid, the time for all of them, and
/// heights for one field.
const VALUES: f32 = 2.56e8;
const SOLID: f32 = 1e10;
const HEIGHTS: f32 = 2e6;
/// Steps along a side of either.
const STEPS: f32 = 1024.0;
const RIDGES: f32 = 4096.0;
/// Sides of a cloth in cm, and cm² of it where it hangs and where it falls on
/// things.
pub const WIDE: f32 = 2_000.0;
pub const HUNG: f32 = 1e6;
pub const DRAPED: f32 = 4e5;
/// How rumpled a cloth can be: it is half as wide then. Five times as much
/// makes a ball of it, which takes long to come to rest.
pub const RUMPLED: f32 = 20.0;
/// How far a thing that flies or falls is followed, in cm.
pub const FLIGHT: f32 = 1e5;
/// Seconds for which a liquid is followed, and cm³ of it in one pour.
pub const FLOWS: f32 = 120.0;
pub const POURED: f32 = 5_000.0;
/// Seconds before the film from which on something may be under way.
pub const EARLY: f32 = 3_600.0;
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
/// `s`, at each of which so many `parts` have a value and all of them together
/// take so many nanoseconds.
pub fn net([x, y, z]: [f32; 3], parts: usize, time: f32) -> f32 {
    let each = (parts as f32 / VALUES).max(time / SOLID);
    (x.max(y).max(z) / STEPS).max((x * y * z * each).cbrt())
}

/// The same for the heights of a field, `x` by `z`.
pub fn ridges(x: f32, z: f32) -> f32 {
    (x.max(z) / RIDGES).max((x * z / HEIGHTS).sqrt())
}
