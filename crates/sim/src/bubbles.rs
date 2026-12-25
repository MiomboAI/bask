//! Bubbles as something to look at, whatever carries them.

use em_base::V3;
use em_geo::{shapes, Mesh};

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Bubble {
    /// Counts up, and with it the order they are kept in.
    pub id: u32,
    pub p: V3,
    pub r: f32,
}

/// Bubbles between two ticks. One that is there at only one of them counts
/// for the half next to it.
pub fn between(a: &[Bubble], b: &[Bubble], f: f32) -> Vec<Bubble> {
    let mut out = vec![];
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let (x, y) = (a.get(i), b.get(j));
        match (x, y) {
            (Some(x), Some(y)) if x.id == y.id => {
                out.push(Bubble { p: x.p.mix(y.p, f), r: x.r + (y.r - x.r) * f, ..*x });
                (i, j) = (i + 1, j + 1);
            }
            (Some(x), y) if y.is_none_or(|y| x.id < y.id) => {
                if f < 0.5 {
                    out.push(*x);
                }
                i += 1;
            }
            (_, Some(y)) => {
                if f >= 0.5 {
                    out.push(*y);
                }
                j += 1;
            }
            _ => unreachable!(),
        }
    }
    out
}

/// Bubbles as spheres. Those that would cut into a larger one are left out:
/// a ray can only be inside of one at a time.
pub fn spheres(open: &[Bubble], close: &[Bubble]) -> Mesh {
    let mut order: Vec<&Bubble> = open.iter().collect();
    order.sort_by(|a, b| b.r.total_cmp(&a.r).then(a.id.cmp(&b.id)));
    let mut kept: Vec<&Bubble> = vec![];
    for b in order {
        if kept.iter().all(|k| (k.p - b.p).len2() > (k.r + b.r).powi(2)) {
            kept.push(b);
        }
    }
    let ball = shapes::sphere(1.0, 16);
    let mut m = Mesh::default();
    for b in kept {
        let then = close.binary_search_by_key(&b.id, |c| c.id).map_or(b.p, |k| close[k].p);
        let first = m.p.len() as u32;
        for (p, n) in ball.p.iter().zip(&ball.n) {
            m.push(b.p + *p * b.r, *n, [0.0; 2]);
            m.motion.push(then - b.p);
        }
        m.tri.extend(ball.tri.iter().map(|t| t.map(|i| i + first)));
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    #[test]
    fn a_bubble_that_bursts_is_there_for_half_a_tick() {
        let b = |id: u32, x: f32| Bubble { id, p: v3(x, 0.0, 0.0), r: 0.1 };
        let (a, z) = ([b(1, 0.0), b(2, 1.0)], [b(2, 2.0), b(5, 4.0)]);
        assert_eq!(between(&a, &z, 0.25), [b(1, 0.0), b(2, 1.25)]);
        assert_eq!(between(&a, &z, 0.75), [b(2, 1.75), b(5, 4.0)]);
    }
}
