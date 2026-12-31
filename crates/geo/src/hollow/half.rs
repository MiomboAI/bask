//! Bodies cut in two by a plane: the half behind it, closed again where it was cut.

use super::bodies::bodies;
use super::skin::{borders, joined, Skin, NONE};
use super::slack;
use super::strips::strips;
use crate::fill::fill_turned;
use crate::mesh::Mesh;
use crate::profile::P2;
use em_base::V3;
use std::collections::HashMap;

/// How far behind the plane the cut lies, against the size of the whole. Many bodies
/// have corners just in the plane, which would belong to neither half.
const BEHIND: f32 = 1e-5;

/// What is left of a body, and where it comes from.
#[derive(Default)]
struct Left {
    m: Mesh,
    /// The triangle of the body that each one was or is a piece of.
    from: Vec<u32>,
    /// The spot at which each corner lies. Corners that meet have one in common.
    spot: Vec<u32>,
}

/// What of `m` lies behind the plane through `at` that faces `way`. Bodies that run
/// into each other get a face each, and a mere sheet gets none.
pub fn half(m: &Mesh, at: V3, way: V3) -> Mesh {
    let size = m.bounds().size().len();
    let (mut spots, spot) = joined(&m.p, slack(size));
    let off: Vec<f32> = spots.iter().map(|&p| (p - at).dot(way) + BEHIND * size).collect();
    if off.iter().all(|&d| d <= 0.0) {
        return m.clone();
    }
    let mut left = behind(m, &spot, &off, &mut spots);
    if let Some(skin) = Skin::new(m, slack(size)) {
        close(&mut left, &skin, way, &mut spots);
    }
    left.m.p.iter_mut().zip(&left.spot).for_each(|(p, &i)| *p = spots[i as usize]);
    left.m
}

/// `m` without what is `off` by more than 0. The spots where sides are cut are new.
fn behind(m: &Mesh, spot: &[u32], off: &[f32], spots: &mut Vec<V3>) -> Left {
    let mut left = Left::default();
    let (mut kept, mut cuts, mut ends) = (vec![NONE; m.p.len()], HashMap::new(), HashMap::new());
    for (t, tri) in m.tri.iter().enumerate() {
        let (mut v, mut n) = ([0; 4], 0);
        for k in 0..3 {
            let [i, j] = [tri[k], tri[(k + 1) % 3]].map(|i| i as usize);
            let [stays, next] = [i, j].map(|i| off[spot[i] as usize] <= 0.0);
            if stays {
                if kept[i] == NONE {
                    kept[i] = left.m.push(m.p[i], m.n[i], m.uv[i]);
                    left.spot.push(spot[i]);
                }
                (v[n], n) = (kept[i], n + 1);
            }
            if stays != next {
                // Always from the end that stays, so that faces side by side agree.
                let [i, j] = if stays { [i, j] } else { [j, i] };
                let corner = || {
                    let [a, b] = [i, j].map(|i| spot[i] as usize);
                    let k = off[a] / (off[a] - off[b]);
                    left.spot.push(*ends.entry([a, b]).or_insert_with(|| {
                        spots.push(spots[a].mix(spots[b], k));
                        spots.len() as u32 - 1
                    }));
                    left.m.push(V3::ZERO, m.n[i].mix(m.n[j], k).norm(), [0, 1].map(|a| m.uv[i][a] + (m.uv[j][a] - m.uv[i][a]) * k))
                };
                (v[n], n) = (*cuts.entry([i, j]).or_insert_with(corner), n + 1);
            }
        }
        for piece in [[v[0], v[1], v[2]], [v[0], v[2], v[3]]].into_iter().take(n.saturating_sub(2)) {
            left.m.tri.push(piece);
            left.m.slot.extend(m.slot.get(t));
            left.from.push(t as u32);
        }
    }
    left
}

/// Put a flat face that looks `way` into the hole of each body that `skin` goes around.
fn close(left: &mut Left, skin: &Skin, way: V3, spots: &mut Vec<V3>) {
    let (of, count) = bodies(skin);
    let mut body = vec![NONE; skin.m.tri.len()];
    skin.of.iter().zip(&of).for_each(|(t, b)| body[*t as usize] = *b);
    let mut own: Vec<Vec<usize>> = vec![vec![]; count];
    for (t, from) in left.from.iter().enumerate() {
        own.get_mut(body[*from as usize] as usize).into_iter().for_each(|o| o.push(t));
    }
    let (across, up) = way.basis();
    for own in own {
        let tri: Vec<[u32; 3]> = own.iter().map(|&t| left.m.tri[t].map(|i| left.spot[i as usize])).collect();
        // The new face goes around its border the other way than the faces beside it.
        let rings: Vec<Vec<u32>> = borders(&tri).into_iter().map(|r| r.into_iter().rev().collect()).collect();
        let Some(first) = rings.first() else { continue };
        let beside = tri.iter().position(|t| t.contains(&first[0])).expect("a border is that of some face");
        let slot = left.m.slot.get(own[beside]).copied();
        // Around a corner that lies almost in the plane the spots are too close together
        // to be told apart.
        for ring in &rings {
            for k in 1..ring.len() {
                let [last, this] = [ring[k - 1], ring[k]].map(|i| i as usize);
                if (spots[this] - spots[last]).len() < skin.slack {
                    spots[this] = spots[last];
                }
            }
        }
        let flat = |i: u32| -> P2 { (spots[i as usize].dot(across), spots[i as usize].dot(up)) };
        let loops: Vec<Vec<P2>> = rings.iter().map(|r| r.iter().map(|&i| flat(i)).collect()).collect();
        let (corners, face) = fill_turned(&loops).map(|face| (rings.concat(), face)).unwrap_or_else(|_| {
            let (corners, face) = strips(&loops);
            let high = way * spots[first[0] as usize].dot(way);
            let from = spots.len() as u32;
            spots.extend(corners.iter().map(|p| across * p.0 + up * p.1 + high));
            ((from..spots.len() as u32).collect(), face)
        });
        let from = left.m.p.len() as u32;
        for i in corners {
            let p = spots[i as usize];
            left.m.push(p, way, [p.dot(across), p.dot(up)]);
            left.spot.push(i);
        }
        left.m.slot.extend(face.iter().filter_map(|_| slot));
        left.m.tri.extend(face.into_iter().map(|t| t.map(|i| from + i)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::{closed, volume};
    use crate::shapes::{extrude, lathe, rounded_box, sphere};
    use em_base::{hash::Rng, v3};
    use std::f32::consts::TAU;

    #[test]
    fn both_halves_are_closed_and_make_the_whole() {
        let ball = |x: f32, r: f32| {
            let mut m = sphere(r, 32);
            m.p.iter_mut().for_each(|p| p.x += x);
            m
        };
        let all = |some: &[Mesh]| {
            let mut m = Mesh::default();
            some.iter().for_each(|o| m.append(o));
            m
        };
        let inside_out = |mut m: Mesh| {
            m.tri.iter_mut().for_each(|t| t.swap(1, 2));
            m
        };
        let hole = |x: f32| (0..48).map(|k| (TAU * k as f32 / 48.0).sin_cos()).map(|(s, c)| (x + c, s)).collect::<Vec<_>>();
        let plate = extrude(&[(-5.0, -3.0), (5.0, -3.0), (5.0, 3.0), (-5.0, 3.0)], &[hole(-3.0), hole(2.0)], 1.0, 0.2);
        let cup = lathe(&[(0.0, 0.0), (2.0, 0.0), (2.0, 5.0), (1.7, 5.0), (1.7, 0.3), (0.0, 0.3)], 64);
        let mut rng = Rng::new(5);
        for (name, m) in [
            ("a block", rounded_box(v3(4.0, 2.0, 3.0), 0.0, 1)),
            ("a rounded block", rounded_box(v3(4.0, 2.0, 3.0), 0.4, 4)),
            ("a ball", ball(0.0, 2.0)),
            ("a hollow ball", all(&[ball(0.0, 2.0), inside_out(ball(0.0, 1.8))])),
            ("two that run into each other", all(&[ball(0.0, 2.0), ball(1.5, 1.6)])),
            ("a plate with holes", plate),
            ("a cup", cup),
        ] {
            for k in 0..15 {
                // First through the middle, where there are corners.
                let any = v3(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)).norm();
                let (way, off) = [(V3::Z, 0.0), (V3::X, 0.0), (V3::Y, 0.0)].get(k).copied().unwrap_or((any, rng.range(-0.8, 0.8)));
                let at = m.bounds().center() + way * off;
                let two = [way, -way].map(|w| half(&m, at, w));
                assert!(two.iter().all(closed), "{name} by {way:?} is open");
                let (sum, whole) = (volume(&two[0]) + volume(&two[1]), volume(&m));
                assert!((sum / whole - 1.0).abs() < 4e-4, "{name} by {way:?}: {sum} of {whole}");
                assert!(two[0].p.iter().all(|p| (*p - at).dot(way) < 1e-6), "{name}: something stands out");
            }
        }
    }

    #[test]
    fn a_wall_that_runs_through_itself_is_seen_once() {
        // Where wall and floor of this pot meet, its inside turns back within them.
        let pot = lathe(&[(0.0, 0.0), (2.0, 0.0), (2.0, 3.0), (1.4, 3.0), (1.4, 0.2), (1.8, 0.6), (0.0, 0.6)], 32);
        for way in [V3::X, -V3::Z] {
            let h = half(&pot, V3::ZERO, way);
            let cut = (0..h.tri.len()).map(|t| h.face_normal(t, 0.0)).filter(|n| n.norm().dot(way) > 0.9999);
            let area = cut.map(|n| n.len() * 0.5).sum::<f32>();
            assert!((area - 2.0 * (2.0 * 3.0 - 1.4 * 2.4)).abs() < 1e-3, "{way:?}: {area}");
        }
    }
}
