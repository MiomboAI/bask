//! How high the lowest thing above every place of the ground is.

use em_base::{Fx8, Mx8, V3x8, Xf, LANES, V3};
use em_geo::Mesh;
use std::array::from_fn;

/// A net of places. Each of them stands for the square around it.
pub struct Lowest {
    pub wide: usize,
    pub high: usize,
    /// Row by row, with room for eight more in each: there is no end to it where nothing is above.
    heights: Vec<f32>,
    /// Where the corners of the mesh are that is being taken.
    corners: Vec<V3>,
}

impl Lowest {
    pub fn new(wide: usize, high: usize) -> Lowest {
        Lowest { wide, high, heights: vec![f32::INFINITY; (wide + LANES) * high], corners: vec![] }
    }

    pub fn row(&self, y: usize) -> &[f32] {
        &self.heights[y * (self.wide + LANES)..][..self.wide]
    }

    /// Take the surface of `mesh`. `place` tells of each point how many places it lies to the right, how high it is, and how many places it
    /// lies down.
    pub fn take(&mut self, mesh: &Mesh, place: &Xf) {
        let (axes, last) = ([place.x, place.y, place.z, place.o].map(V3x8::splat), mesh.p.len() - 1);
        let mut corners = std::mem::take(&mut self.corners);
        corners.clear();
        corners.extend((0..mesh.p.len()).step_by(LANES).flat_map(|first| {
            let p = V3x8::load_at(&mesh.p, &from_fn(|l| (first + l).min(last) as u32));
            (axes[0] * p.x + axes[1] * p.y + axes[2] * p.z + axes[3]).to_lanes()
        }));
        for t in &mesh.tri {
            self.cover(t.map(|k| corners[k as usize]));
        }
        self.corners = corners;
    }

    /// Have the places below a triangle know of it. Of a fine mesh most lie between all of them.
    #[inline(always)]
    fn cover(&mut self, [a, b, c]: [V3; 3]) {
        let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));
        let span = |lo: f32, hi: f32, end: usize| ((lo - 0.5).ceil().max(0.0), (hi - 0.5).floor().min(end as f32 - 1.0));
        let ((left, right), (top, low)) = (span(lo.x, hi.x, self.wide), span(lo.z, hi.z, self.high));
        let n = (b - a).cross(c - a);
        if left > right || top > low || n.y == 0.0 {
            return;
        }
        for y in top as usize..=low as usize {
            for x in (left as usize..=right as usize).step_by(LANES) {
                let (across, down) = (Fx8::from_array(from_fn(|l| l as f32)) + (x as f32 + 0.5), y as f32 + 0.5);
                // Left of all three sides, or right of all of them if it is seen from the other side.
                let within = |p: V3, q: V3| Fx8::zero().le(((across - p.x) * (q.z - p.z) - (q.x - p.x) * (down - p.z)) * n.y);
                let inside: Mx8 = within(a, b) & within(b, c) & within(c, a);
                let height = (across - a.x) * (-n.x / n.y) + (a.y - (down - a.z) * n.z / n.y);
                let there = &mut self.heights[y * (self.wide + LANES) + x..][..LANES];
                let least = Fx8::load(there);
                inside.select(least.min(height), least).store(there);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;
    use em_geo::shapes;

    #[test]
    fn every_place_knows_what_is_right_above_it() {
        // A slab that floats 3 high and reaches 10 places to the right and 6 down, below it a ball, and beside it a fine one.
        let mut net = Lowest::new(24, 16);
        net.take(&shapes::rounded_box(v3(10.0, 1.0, 6.0), 0.0, 1), &Xf::translate(v3(7.0, 3.0, 8.0)));
        for (y, x) in (0..16).flat_map(|y| (0..24).map(move |x| (y, x))) {
            let wanted = if (2..12).contains(&x) && (5..11).contains(&y) { 3.0 } else { f32::INFINITY };
            assert_eq!(net.row(y)[x], wanted, "place {x}, {y}");
        }
        net.take(&shapes::sphere(2.0, 24), &Xf::translate(v3(7.5, 2.5, 8.5)));
        net.take(&shapes::sphere(2.0, 400), &Xf::translate(v3(18.5, 7.0, 8.5)));
        assert!((net.row(8)[7] - 0.5).abs() < 0.02 && (net.row(8)[18] - 5.0).abs() < 1e-3, "{} {}", net.row(8)[7], net.row(8)[18]);
        // A place beside the middle of a ball is as much higher as it is round.
        assert!((net.row(9)[19] - (7.0 - 2f32.sqrt())).abs() < 1e-3 && net.row(8)[2] == 3.0 && net.row(8)[21] == f32::INFINITY, "{}", net.row(9)[19]);
    }
}
