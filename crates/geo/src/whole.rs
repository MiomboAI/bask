//! Whether a mesh is the whole surface of a body.

use crate::mesh::Mesh;
use em_base::V3;

impl Mesh {
    /// Whether it encloses a body, or several, and faces out of each of them all around: then nobody who is outside sees its inner side.
    ///
    /// Each side of a triangle adds a number that depends on its two ends in turn, and takes away the one that belongs to the way back. Where
    /// every side is gone along as often one way as the other nothing is left; a single one that is not leaves something. Corners are told by where
    /// they are, so it does not matter whether triangles share them. Several bodies in one mesh come one after the other: as often as nothing is
    /// left one of them is complete. If one lies inside out the others do not make up for that.
    pub fn is_whole(&self) -> bool {
        let marks: Vec<u64> = self.p.iter().map(|p| mark(*p)).collect();
        // Seen from a corner of its own a small body is measured as well as a large one, however far it is from the others.
        let (mut left, mut volume, mut all, mut corner) = (0u64, 0.0, 0.0, None);
        for t in &self.tri {
            let [a, b, c] = t.map(|k| marks[k as usize]);
            for (a, b) in [(a, b), (b, c), (c, a)] {
                left = left.wrapping_add(mix(a, b)).wrapping_sub(mix(b, a));
            }
            let [a, b, c] = t.map(|k| self.p[k as usize]);
            let from = *corner.get_or_insert(a);
            volume += (a - from).dot((b - from).cross(c - from));
            if left == 0 {
                if volume < 0.0 {
                    return false;
                }
                all += volume;
                (volume, corner) = (0.0, None);
            }
        }
        left == 0 && all > 0.0
    }
}

/// A number that stands for a place. Those that are closer together than anybody could see are the same.
#[inline(always)]
fn mark(p: V3) -> u64 {
    const FINE: f32 = 4096.0;
    let [x, y, z] = [p.x, p.y, p.z].map(|c| (c * FINE).round_ties_even() as i32 as u32 as u64);
    mix(x << 32 | y, z)
}

/// A number that stands for both of these in turn.
#[inline(always)]
pub(crate) fn mix(a: u64, b: u64) -> u64 {
    let wide = (a ^ 0x9e37_79b9_7f4a_7c15) as u128 * (b ^ 0xd1b5_4a32_d192_ed03) as u128;
    (wide >> 64) as u64 ^ wide as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;
    use em_base::{v3, Xf};

    #[test]
    fn a_body_is_whole_until_a_piece_of_it_is_missing() {
        let bend = [(v3(0.0, 0.0, 0.0), 2.0), (v3(5.0, 3.0, 0.0), 1.0), (v3(9.0, 0.0, 4.0), 2.0)];
        let mut bodies = vec![
            shapes::rounded_box(v3(3.0, 4.0, 5.0), 0.0, 4),
            shapes::lathe(&[(0.0, 0.0), (3.0, 0.0), (2.0, 5.0), (0.0, 5.0)], 24),
            shapes::sphere(4.0, 32),
            shapes::tube(&bend, 0.5, 12, 0.0),
            shapes::extrude(&[(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)], &[vec![(1.0, 1.0), (2.0, 1.0), (1.5, 2.0)]], 2.0, 0.1),
        ];
        // Two in one, turned and moved.
        let mut both = bodies[0].clone();
        both.append(&bodies[1]);
        both.transform(&Xf::translate(v3(7.0, 0.3, -2.0)));
        bodies.push(both);
        for (k, m) in bodies.iter().enumerate() {
            assert!(m.is_whole(), "body {k}");
            let open = m.part(|t| t != m.tri.len() / 2);
            assert!(!open.is_whole(), "body {k} with a hole in it");
            let mut inside_out = m.clone();
            inside_out.tri.iter_mut().for_each(|t| t.swap(0, 1));
            assert!(!inside_out.is_whole(), "body {k} inside out");
            // Nor if there is something much larger in the same mesh, before it or after it.
            let large = shapes::sphere(90.0, 32);
            for (mut one, other) in [(inside_out.clone(), &large), (large.clone(), &inside_out)] {
                one.append(other);
                assert!(!one.is_whole(), "body {k} inside out beside a ball");
            }
            // Small ones far away from each other are bodies as well.
            let (mut small, mut both) = (m.clone(), m.clone());
            small.transform(&(Xf::translate(v3(900.0, 0.0, 700.0)) * Xf::scale(V3::splat(0.02))));
            both.append(&small);
            assert!(both.is_whole(), "body {k} with a small one far away");
        }
        assert!(!shapes::plane(3.0, 4.0).is_whole());
        assert!(!Mesh::default().is_whole());
    }
}
