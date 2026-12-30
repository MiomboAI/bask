//! Triangles cut at planes.

use em_base::V3;

/// A corner in the space of the eye, and how far the surface faces to the right and up there.
#[derive(Copy, Clone, Debug)]
pub struct Point {
    pub p: V3,
    pub right: f32,
    pub up: f32,
}

impl Point {
    fn mix(&self, o: &Point, t: f32) -> Point {
        Point { p: self.p.mix(o.p, t), right: self.right + (o.right - self.right) * t, up: self.up + (o.up - self.up) * t }
    }
}

/// What of a flat piece lies on the inner side of all `planes`, each given by the way inwards and its distance.
pub fn clipped(piece: &[Point], planes: &[(V3, f32)]) -> Vec<Point> {
    let mut all = piece.to_vec();
    for (way, far) in planes {
        let side = |q: &Point| way.dot(q.p) + far;
        let mut kept = Vec::with_capacity(all.len() + 1);
        for (k, b) in all.iter().enumerate() {
            let a = &all[(k + all.len() - 1) % all.len()];
            let (da, db) = (side(a), side(b));
            if (da < 0.0) != (db < 0.0) {
                // The side that two pieces share is cut at the very same place, whichever way round they have it.
                let forth = a.p.to_array() < b.p.to_array();
                kept.push(if forth { a.mix(b, da / (da - db)) } else { b.mix(a, db / (db - da)) });
            }
            if db >= 0.0 {
                kept.push(*b);
            }
        }
        all = kept;
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    /// Two pieces with a side in common, which each of them has the other way round: if it were cut in two places, however near,
    /// one would see through between them.
    #[test]
    fn pieces_that_share_a_side_are_cut_in_the_same_place() {
        let mut rng = Rng::new(3);
        let (way, far) = (V3::new(0.36, -0.48, 0.8), 71.0);
        let mut cut = 0;
        for _ in 0..200 {
            let [a, b, c, d] = std::array::from_fn(|_| Point { p: V3::new(rng.f(), rng.f(), rng.f()) * 2000.0 - V3::splat(1000.0), right: rng.f(), up: rng.f() });
            let off = |p: V3| (p - a.p).cross((c.p - a.p).norm()).len();
            let on_it = [[a, b, c], [a, c, d]].map(|piece| {
                let there = clipped(&piece, &[(way, far)]).into_iter().filter(|q| (way.dot(q.p) + far).abs() < 0.01);
                there.map(|q| (q.p, q.right, q.up)).min_by(|p, q| off(p.0).total_cmp(&off(q.0)))
            });
            if (way.dot(a.p) + far < 0.0) != (way.dot(c.p) + far < 0.0) {
                assert_eq!(on_it[0], on_it[1]);
                cut += 1;
            }
        }
        assert!(cut > 50, "{cut}");
    }
}
