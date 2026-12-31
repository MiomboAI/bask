//! Which corners of a mesh stand at one place. Faces that are shaded apart have corners of their own along the edge between
//! them, and whoever wants to go across such an edge has to know which of them belong together.

use em_base::hash::mix64;
use em_base::V3;

const NONE: u32 = u32::MAX;

/// For each of `p` the first that stands where it does, as `place` tells places apart.
pub(crate) fn firsts(p: &[V3], place: impl Fn(V3) -> [u32; 3]) -> Vec<u32> {
    let keys: Vec<[u32; 3]> = p.iter().map(|p| place(*p)).collect();
    // The first at each place stands in the box that its place leads to, or in the next one that is free.
    let boxes = (2 * p.len()).next_power_of_two().max(2);
    let mut known = vec![NONE; boxes];
    let first = |(i, &key): (usize, &[u32; 3])| {
        let mut at = mix64((key[0] as u64) << 32 | key[1] as u64, key[2] as u64) as usize;
        loop {
            at &= boxes - 1;
            if known[at] == NONE {
                known[at] = i as u32;
            }
            if keys[known[at] as usize] == key {
                return known[at];
            }
            at += 1;
        }
    };
    keys.iter().enumerate().map(first).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::nearly;
    use em_base::hash::Rng;
    use std::collections::HashMap;

    #[test]
    fn corners_at_one_place_go_by_the_first_of_them() {
        let mut rng = Rng::new(3);
        // Many at few places, and some a hair apart.
        let near = |rng: &mut Rng| [0.0, -0.0, 0.5, 0.50001, 0.5002, -7.25, 1e6][(rng.f() * 6.99) as usize];
        let p: Vec<V3> = (0..2000).map(|_| V3::new(near(&mut rng), near(&mut rng), near(&mut rng))).collect();
        let mut seen = HashMap::new();
        let all: Vec<u32> = p.iter().enumerate().map(|(i, p)| *seen.entry([p.x, p.y, p.z].map(|c| (c * 1e4).round() as i64)).or_insert(i as u32)).collect();
        assert!(firsts(&p, nearly) == all && seen.len() < 220);
        assert!(firsts(&[], nearly).is_empty());
    }
}
