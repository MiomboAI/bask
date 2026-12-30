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
                kept.push(a.mix(b, da / (da - db)));
            }
            if db >= 0.0 {
                kept.push(*b);
            }
        }
        all = kept;
    }
    all
}
