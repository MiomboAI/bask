//! Bodies made hollow: under the surface a wall as thick as asked, and within that
//! nothing.
//!
//! What runs into each other is parted first (`bodies`), for each body has its own
//! within. Mostly its surface can go in by the wall as it is, corner by corner
//! (`moved`), and then that is all that one needs. Where it is too tight for that, what
//! lies deeper than the wall is a body itself, given by distances (`deep`).

mod bodies;
mod crossing;
mod deep;
mod half;
mod moved;
mod pieces;
mod skin;
mod strips;

use crate::mesh::Mesh;
use bodies::bodies;
use skin::{Skin, NONE};

pub use half::half;

/// Why something cannot be made hollow.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// It has a gap, so nothing is within it.
    Gap,
    /// It is thinner all over than two walls.
    Full,
    /// There is nothing level where it is to be open.
    Top,
    /// Its surface runs through itself, so nobody can tell what is within it.
    Knot,
}

/// What a wall leaves out of a body, with a surface that looks the way that of the
/// body does.
struct Room {
    m: Mesh,
    /// The triangle of the skin that each of its own lies under.
    under: Vec<u32>,
    /// Where it is open: the end of the wall.
    rim: Mesh,
}

/// What is closer together in a body of this size is in the same place.
fn slack(size: f32) -> f32 {
    (size * 2e-6).max(5e-5)
}

/// `m` with a wall this thick and nothing within, and if it is `open` at some height
/// without the faces that lie level there. Bodies that run into each other keep each
/// their own wall, and those that are too thin for it stay as they are, unless all are.
pub fn hollow(m: &Mesh, wall: f32, open: Option<f32>) -> Result<Mesh, Fault> {
    let size = m.bounds().size().len();
    let slack = slack(size);
    let lid = |skin: &Skin| -> Vec<bool> {
        let level = |t: usize| open.is_some_and(|y| skin.places(t).iter().all(|p| (p.y - y).abs() < 1e-5 * size));
        (0..skin.tri.len()).map(level).collect()
    };
    let skin = Skin::new(m, slack).ok_or(Fault::Gap)?;
    let whole = lid(&skin);
    if open.is_some() && !whole.contains(&true) {
        return Err(Fault::Top);
    }
    let (of, count) = bodies(&skin);
    if of.iter().all(|b| *b == 0) {
        return walls(&skin, &whole, wall, open);
    }
    let mut body = vec![NONE; m.tri.len()];
    skin.of.iter().zip(&of).for_each(|(t, b)| body[*t as usize] = *b);
    let (mut all, mut done, mut fault) = (m.part(|t| body[t] == NONE), false, Fault::Gap);
    for b in 0..count as u32 {
        let own = m.part(|t| body[t] == b);
        let hollow = Skin::new(&own, slack).ok_or(Fault::Gap).and_then(|skin| {
            let lid = lid(&skin);
            walls(&skin, &lid, wall, open.filter(|_| lid.contains(&true)))
        });
        match hollow {
            Ok(_) => done = true,
            Err(f) => fault = f,
        }
        all.append(hollow.as_ref().unwrap_or(&own));
    }
    if done { Ok(all) } else { Err(fault) }
}

/// The same for a single body, which may have holes in it.
fn walls(skin: &Skin, lid: &[bool], wall: f32, open: Option<f32>) -> Result<Mesh, Fault> {
    let m = skin.m;
    let room = moved::room(skin, lid, wall).map_or_else(|| deep::room(skin, lid, wall, open), Ok)?;
    let mut within = room.m.part(|_| true);
    within.tri.iter_mut().for_each(|t| t.swap(1, 2));
    within.n.iter_mut().for_each(|n| *n = -*n);
    if !m.slot.is_empty() {
        within.slot = room.under.iter().map(|&t| m.slot_of(skin.of[t as usize] as usize)).collect();
    }
    let lost: Vec<u32> = skin.of.iter().zip(lid).filter(|(_, lid)| **lid).map(|(t, _)| *t).collect();
    let mut all = m.part(|t| lost.binary_search(&(t as u32)).is_err());
    all.append(&within);
    all.append(&room.rim);
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::{closed, volume};
    use crate::shapes::{extrude, lathe, rounded_box, sphere};
    use em_base::{v3, V3};
    use std::collections::HashSet;
    use std::f32::consts::{PI, TAU};

    /// How far a place is from a surface.
    fn away(m: &Mesh, p: V3) -> f32 {
        let side = |a: V3, b: V3| (p - a - (b - a) * ((p - a).dot(b - a) / (b - a).len2().max(1e-12)).clamp(0.0, 1.0)).len();
        let from = |t: usize| {
            let [a, b, c] = m.corners(t, 0.0);
            let n = (b - a).cross(c - a).norm();
            let over = [(a, b), (b, c), (c, a)].iter().all(|(a, b)| n.cross(*b - *a).dot(p - *a) >= 0.0);
            if over { n.dot(p - a).abs() } else { side(a, b).min(side(b, c)).min(side(c, a)) }
        };
        (0..m.tri.len()).map(from).fold(f32::MAX, f32::min)
    }

    /// The places of what is within `h`, which was made of `m`, below a height.
    fn within(m: &Mesh, h: &Mesh, top: f32) -> Vec<V3> {
        let own: HashSet<[u32; 3]> = m.p.iter().map(|p| p.to_array().map(f32::to_bits)).collect();
        h.p.iter().filter(|p| p.y < top && !own.contains(&p.to_array().map(f32::to_bits))).copied().collect()
    }

    /// Two round holes in a plate, this far from its middle.
    fn plate(x: f32) -> Mesh {
        let hole = |x: f32| (0..64).map(|k| (TAU * k as f32 / 64.0).sin_cos()).map(|(s, c)| (x + c, s)).collect::<Vec<_>>();
        extrude(&[(-5.0, -3.0), (5.0, -3.0), (5.0, 3.0), (-5.0, 3.0)], &[hole(-x), hole(x)], 3.0, 0.0)
    }

    #[test]
    fn a_wall_is_as_thick_as_asked() {
        let block = rounded_box(v3(6.0, 4.0, 5.0), 0.0, 1);
        let round = |r: f32| rounded_box(v3(6.0, 4.0, 5.0), r, 4);
        let can = lathe(&[(0.0, 0.0), (2.0, 0.0), (2.0, 5.0), (0.0, 5.0)], 128);
        let cone = lathe(&[(0.0, 0.0), (3.0, 0.0), (0.0, 4.0)], 128);
        let angle = extrude(&[(0.0, 0.0), (6.0, 0.0), (6.0, 2.0), (2.0, 2.0), (2.0, 6.0), (0.0, 6.0)], &[], 4.0, 0.0);
        let block_within = |w: f32, h: f32| (6.0 - 2.0 * w) * h * (5.0 - 2.0 * w);
        let angle_within = |w: f32| 2.0 * (6.0 - 2.0 * w) * (2.0 - 2.0 * w) - (2.0 - 2.0 * w).powi(2);
        // A block with round edges and corners, by what these are moved along.
        let round_within = |r: f32| 24.0 + 52.0 * r + 9.0 * PI * r * r + 4.0 / 3.0 * PI * r.powi(3);
        // Two holes with their walls, which run into each other if there is less than
        // twice a wall between them.
        let holes = |x: f32| 2.0 * PI * 1.69 - if x > 1.3 { 0.0 } else { 3.38 * (x / 1.3).acos() - 2.0 * x * (1.69 - x * x).sqrt() };
        let plate_within = |x: f32| 9.4 * 5.4 - holes(x);
        for (name, m, wall, open, left_out, off, most) in [
            ("a block", &block, 0.3, false, block_within(0.3, 3.4), 1e-4, 1.0),
            ("a tray", &block, 0.3, true, block_within(0.3, 3.7), 1e-4, 1.0),
            ("a thin tray", &block, 0.02, true, block_within(0.02, 3.98), 1e-4, 1.0),
            // Its edges are rounder than the wall, and what is within has sharp ones.
            ("a rounded block", &round(0.2), 0.3, false, block_within(0.3, 3.4), 1e-4, 1.0),
            ("a rounded tray", &round(0.2), 0.3, true, block_within(0.3, 3.7), 1e-4, 1.0),
            ("a soft block", &round(1.0), 0.3, false, round_within(0.7), 3e-3, 1.0),
            // The wall ends straight under the outline of the top.
            ("a soft tray", &round(1.0), 0.3, true, round_within(0.7) + 12.0 * 0.3, 3e-3, 1.0),
            // Along its inner edge the wall has an edge of its own.
            ("an angle", &angle, 0.4, false, angle_within(0.4) * 3.2, 1e-4, 1.415),
            ("an open angle", &angle, 0.4, true, angle_within(0.4) * 3.6, 1e-4, 1.415),
            ("a ball", &sphere(2.0, 64), 0.5, false, 4.0 / 3.0 * PI * 1.5f32.powi(3), 5e-3, 1.0),
            ("a cup", &can, 0.25, true, PI * 1.75f32.powi(2) * 4.75, 1e-3, 1.0),
            ("a cone", &cone, 0.5, false, 12.0 * PI * (1.0 - 0.5 / 1.5f32).powi(3), 1e-3, 1.0),
            ("a plate with holes", &plate(2.0), 0.3, false, plate_within(2.0) * 2.4, 1e-3, 1.0),
            ("one with holes that are close", &plate(1.2), 0.3, false, plate_within(1.2) * 2.4, 1e-3, 1.0),
            ("the same, open", &plate(1.2), 0.3, true, plate_within(1.2) * 2.7, 1e-3, 1.0),
        ] {
            let high = m.bounds().hi.y;
            let h = hollow(m, wall, open.then_some(high)).unwrap();
            assert!(closed(&h), "{name} is open");
            let got = volume(m) - volume(&h);
            assert!((got / left_out - 1.0).abs() < off, "{name}: {got} instead of {left_out} with {} triangles", h.tri.len());
            // Where something round ends at the top the wall gets thinner.
            let top = if open { high - 0.5 } else { f32::MAX };
            let outside = m.part(|t| !open || m.corners(t, 0.0).iter().any(|p| p.y < high - 1e-3));
            let thick = within(m, &h, top).iter().step_by(7).map(|p| away(&outside, *p) / wall).fold((f32::MAX, 0.0), |t, d| (d.min(t.0), d.max(t.1)));
            assert!(thick.0 > 0.984 && thick.1 < most + 1e-3, "{name}: its wall is {thick:?} times as thick as asked");
        }
    }

    #[test]
    fn bodies_that_run_into_each_other_keep_their_own_walls() {
        let at = |size: V3, by: V3| {
            let mut m = rounded_box(size, 0.0, 1);
            m.p.iter_mut().for_each(|p| *p += by);
            m
        };
        let mut m = at(v3(6.0, 4.0, 5.0), V3::ZERO);
        m.append(&at(v3(6.0, 4.0, 5.0), v3(4.0, 2.0, 1.0)));
        let whole = volume(&m);
        let within = 5.4 * 4.4;
        let left_out = |h: Mesh| {
            assert!(closed(&h));
            whole - volume(&h)
        };
        assert!((left_out(hollow(&m, 0.3, None).unwrap()) / (2.0 * within * 3.4) - 1.0).abs() < 1e-4);
        // Only one of them reaches up to where it is to be open.
        assert!((left_out(hollow(&m, 0.3, Some(6.0)).unwrap()) / (within * (3.4 + 3.7)) - 1.0).abs() < 1e-4);
        // What is too thin for a wall stays as it is.
        let thin = at(v3(9.0, 0.5, 9.0), v3(0.0, 1.0, 0.0));
        m.append(&thin);
        assert!((left_out(hollow(&m, 0.3, None).unwrap()) / (2.0 * within * 3.4 - volume(&thin)) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn a_wall_is_made_of_what_is_over_it() {
        let mut m = rounded_box(v3(6.0, 4.0, 5.0), 0.0, 1);
        m.slot = (0..m.tri.len()).map(|t| if m.face_normal(t, 0.0).x > 1.0 { 3 } else { 1 }).collect();
        let h = hollow(&m, 0.3, None).unwrap();
        for t in 0..h.tri.len() {
            let right = h.corners(t, 0.0).iter().all(|p| p.x > 2.6);
            assert_eq!(h.slot_of(t), if right { 3 } else { 1 });
        }
    }

    #[test]
    fn what_was_hollow_before_gets_two_walls() {
        let mut m = rounded_box(v3(6.0, 6.0, 6.0), 0.0, 1);
        let mut within = rounded_box(v3(4.0, 4.0, 4.0), 0.0, 1);
        within.p.iter_mut().for_each(|p| p.y += 1.0);
        within.n.iter_mut().for_each(|n| *n = -*n);
        within.tri.iter_mut().for_each(|t| t.swap(1, 2));
        m.append(&within);
        let h = hollow(&m, 0.2, None).unwrap();
        assert!(closed(&h));
        let got = volume(&m) - volume(&h);
        assert!((got / (5.6f32.powi(3) - 4.4f32.powi(3)) - 1.0).abs() < 1e-4, "{got}");
    }

    #[test]
    fn what_cannot_be_hollow_is_told() {
        let block = rounded_box(v3(6.0, 4.0, 5.0), 0.0, 1);
        assert_eq!(hollow(&block.part(|t| t > 0), 0.1, None).err(), Some(Fault::Gap));
        assert_eq!(hollow(&block, 2.1, None).err(), Some(Fault::Full));
        assert_eq!(hollow(&block, 0.1, Some(3.0)).err(), Some(Fault::Top));
        assert_eq!(hollow(&sphere(2.0, 32), 0.1, Some(4.0)).err(), Some(Fault::Top));
    }
}
