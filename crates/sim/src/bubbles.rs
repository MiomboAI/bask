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

/// Those of `open` that do not cut into a larger one, by size: a ray can only
/// be inside of one at a time.
fn apart(open: &[Bubble]) -> Vec<&Bubble> {
    let mut order: Vec<&Bubble> = open.iter().collect();
    order.sort_by(|a, b| b.r.total_cmp(&a.r).then(a.id.cmp(&b.id)));
    let mut kept: Vec<&Bubble> = vec![];
    for b in order {
        if kept.iter().all(|k| (k.p - b.p).len2() > (k.r + b.r).powi(2)) {
            kept.push(b);
        }
    }
    kept
}

/// Copies of `ball`, of radius 1, at the place of every bubble that goes with
/// it, on the way to where it is at `close`.
fn copies(open: &[Bubble], close: &[Bubble], ball: impl Fn(&Bubble) -> usize, balls: &[Mesh]) -> Mesh {
    let mut m = Mesh::default();
    for b in apart(open) {
        let then = close.binary_search_by_key(&b.id, |c| c.id).map_or(b.p, |k| close[k].p);
        let (ball, first) = (&balls[ball(b)], m.p.len() as u32);
        for (p, n) in ball.p.iter().zip(&ball.n) {
            m.push(b.p + *p * b.r, *n, [0.0; 2]);
            m.motion.push(then - b.p);
        }
        m.tri.extend(ball.tri.iter().map(|t| t.map(|i| i + first)));
    }
    m
}

/// Bubbles as spheres.
pub fn spheres(open: &[Bubble], close: &[Bubble]) -> Mesh {
    copies(open, close, |_| 0, &[shapes::sphere(1.0, 16)])
}

/// Only the upper halves of them: those one can see through, and those so fine
/// that they only scatter light, as froth does.
pub fn domes(open: &[Bubble], close: &[Bubble]) -> [Mesh; 2] {
    let half = |sides| {
        let mut m = shapes::sphere(1.0, sides);
        let p = std::mem::take(&mut m.tri);
        m.tri = p.into_iter().filter(|t| t.iter().all(|&i| m.p[i as usize].y > -1e-3)).collect();
        m
    };
    let balls = [half(24), half(12), half(8)];
    [false, true].map(|fine| {
        let these: Vec<Bubble> = open.iter().filter(|b| (b.r < FINE) == fine).copied().collect();
        copies(&these, close, |b| if fine { 2 } else { (b.r < SMALL) as usize }, &balls)
    })
}

/// Up to these radii a bubble is small, and part of the froth, cm.
const SMALL: f32 = 0.08;
const FINE: f32 = 0.045;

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
