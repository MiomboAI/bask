//! Eddies finer than the flow they ride on.

use em_base::{v3, V3x8, V3};
use em_field::noise;

/// Which way eddies `size` cm wide move what is at these places, about 1 fast.
/// They are the curl of a noise, so they stir and do not gather, and neighbours
/// go along together. With `age` they become others: 1 is about a turn.
pub fn eddies(places: &[V3], size: f32, age: f32) -> Vec<V3> {
    let mut out = Vec::with_capacity(places.len() + 7);
    for part in places.chunks(8) {
        let p = V3x8::from_lanes(|l| part[l.min(part.len() - 1)] / size);
        let slope = |seed: f32| noise::gradient::<true>(p + V3x8::splat(v3(seed, age + seed, -seed))).1;
        let (a, b, c) = (slope(0.0), slope(31.7), slope(77.1));
        let curl = V3x8::new(c.y - b.z, a.z - c.x, b.x - a.y);
        out.extend((0..part.len()).map(|l| curl.lane(l)));
    }
    out
}
