//! Outlines of toothed wheels. Their flanks are involutes, the line that the
//! end of a taut string draws while it is unwound from a circle: two of them
//! roll on each other at an even speed. At the foot a tooth is what the
//! straight teeth of a rack leave of it when the wheel rolls along them, so
//! that no other wheel runs into it there, however few teeth there are. A ring
//! for a wheel to run in is what that wheel leaves of it.

use crate::profile::P2;
use std::f32::consts::{PI, TAU};

/// How far the flanks lean against the line from the middle, radians: 20
/// degrees, as everywhere.
const LEAN: f32 = 0.349_065_85;
/// How far teeth reach out beyond the circle on which wheels roll, and how
/// deep the gaps between them are, by the width of a tooth and a gap over pi.
const HEAD: f32 = 1.0;
const FOOT: f32 = 1.25;
/// Straight pieces of a flank.
const FLANK: usize = 12;
/// Positions of a wheel that rolls through a ring.
const ROLLS: usize = 720;

/// A wheel that rolls on others of its kind as a circle of the radius `r`
/// would.
#[derive(Copy, Clone, Debug)]
pub struct Wheel {
    pub teeth: usize,
    pub r: f32,
    /// How far a tooth can move in the gap of another wheel, of which each of
    /// them leaves half.
    pub play: f32,
}

/// A flank, from the foot of the tooth to its head: radius and angle from the
/// middle of the tooth.
type Flank = Vec<P2>;

impl Wheel {
    /// The width of a tooth and a gap over pi.
    pub fn module(&self) -> f32 {
        2.0 * self.r / self.teeth as f32
    }

    /// Half the angle that a tooth and a gap take.
    fn half(&self) -> f32 {
        PI / self.teeth as f32
    }

    /// The most play there can be: it leaves half of each tooth.
    pub fn loosest(&self) -> f32 {
        self.half() * self.r
    }

    /// Radius of the ground between the teeth.
    pub fn ground(&self) -> f32 {
        self.r - FOOT * self.module()
    }

    /// The outline, seen from above, with a tooth towards z.
    pub fn outline(&self) -> Vec<P2> {
        let flank = self.flank(HEAD);
        // Up one side of each tooth, over its head and down the other.
        let tooth = |i: usize| {
            let at = 2.0 * self.half() * i as f32;
            let up = flank.iter().map(move |f| (f.0, at - f.1));
            up.chain(flank.iter().rev().map(move |f| (f.0, at + f.1)))
        };
        around((0..self.teeth).flat_map(tooth).collect())
    }

    /// The inside of a ring of so many `teeth` for this wheel to run in, its
    /// middle at a distance of the two radii from that of the ring. There is a
    /// gap towards z. `None` if the wheel is as large as the ring or larger.
    pub fn ring(&self, teeth: usize) -> Option<Vec<P2>> {
        if teeth <= self.teeth {
            return None;
        }
        let m = self.module();
        let ring = Wheel { teeth, r: 0.5 * m * teeth as f32, play: self.play };
        // What cuts it has teeth that are wider by the play instead of
        // narrower, and as long as the gaps of other wheels are deep.
        let mut cut = Wheel { play: -self.play, ..*self }.flank(FOOT);
        let (tip, side) = cut[cut.len() - 1];
        cut.extend((1..=4).rev().map(|k| (tip, side * (k - 1) as f32 / 4.0)));
        let away = ring.r - self.r;
        let (near, far) = (ring.r - HEAD * m, away + tip);
        // As far as it turns while a tooth of it is between those of the ring.
        let last = ((near * near - away * away - tip * tip) / (2.0 * away * tip)).clamp(-1.0, 1.0).acos() + side;
        // Half the gap at some radii, the farthest first.
        let at: Vec<f32> = (0..=FLANK).map(|k| k as f32 / FLANK as f32).map(|t| far - (far - near) * t * t).collect();
        let mut gap = vec![0.0f32; at.len()];
        for k in 0..=ROLLS {
            let turned = last * (2.0 * k as f32 / ROLLS as f32 - 1.0);
            let place = |&(r, a): &P2| {
                let (s, c) = (turned + a).sin_cos();
                let (x, z) = (r * s, away + r * c);
                (x.hypot(z), x.atan2(z) - turned * self.teeth as f32 / teeth as f32)
            };
            for w in cut.windows(2) {
                let (a, b) = (place(&w[0]), place(&w[1]));
                let (lo, hi) = (a.0.min(b.0), a.0.max(b.0));
                for (r, gap) in at.iter().zip(&mut gap).filter(|(r, _)| (lo..=hi).contains(r)) {
                    let t = if hi - lo > 1e-9 { (r - a.0) / (b.0 - a.0) } else { 0.0 };
                    *gap = gap.max(a.1 + (b.1 - a.1) * t);
                }
            }
        }
        // Where the gaps meet nothing is left of the teeth between them.
        let whole = gap.iter().take_while(|g| **g < 0.98 * ring.half()).count().max(2);
        let flank: Flank = at.into_iter().zip(gap).take(whole).collect();
        let hollow = |i: usize| {
            let at = 2.0 * ring.half() * i as f32;
            let out = flank.iter().rev().map(move |f| (f.0, at - f.1));
            out.chain(flank.iter().map(move |f| (f.0, at + f.1)))
        };
        Some(around((0..teeth).flat_map(hollow).collect()))
    }

    /// One side of a tooth that reaches out by `head`.
    fn flank(&self, head: f32) -> Flank {
        let (m, r) = (self.module(), self.r);
        let wound = |a: f32| a.tan() - a;
        // The circle from which the string is unwound.
        let base = r * LEAN.cos();
        let thick = 0.5 * self.half() - 0.25 * self.play / r;
        let ground = self.ground();
        // A corner of the rack, across from the middle of its tooth, and from
        // where on its straight side has cut the flank.
        let corner = self.half() * r - thick * r - FOOT * m * LEAN.tan();
        let from = base.hypot((r * LEAN.sin() - FOOT * m / LEAN.sin()).max(0.0));
        let side = |at: f32| {
            let along = (at * at - ground * ground).max(0.0).sqrt();
            let foot = self.half() - (corner - along) / r - along.atan2(ground);
            if at < from {
                return foot;
            }
            foot.min(thick + wound(LEAN) - wound((base / at).min(1.0).acos()))
        };
        // Few teeth end in a point before they are as long as they should be.
        let tip = r + head * m;
        let point = 0.02 * self.half();
        let end = if side(tip) > point { tip } else { (0..=32).map(|k| tip - (tip - r) * k as f32 / 32.0).find(|at| side(*at) > point).unwrap_or(r) };
        (0..=FLANK).map(|k| k as f32 / FLANK as f32).map(|t| ground + (end - ground) * t * t).map(|at| (at, side(at))).collect()
    }
}

/// From radii and angles to points in the plane, with more of them where two
/// lie so far apart on one circle that one would see it.
fn around(polar: Vec<P2>) -> Vec<P2> {
    let mut out = vec![];
    for (i, &(r, a)) in polar.iter().enumerate() {
        out.push((r * a.sin(), r * a.cos()));
        let (next, b) = polar[(i + 1) % polar.len()];
        let b = if b < a - PI { b + TAU } else { b };
        if (next - r).abs() < 1e-6 * r {
            let steps = ((b - a).abs() / 0.03).ceil() as usize;
            out.extend((1..steps).map(|k| a + (b - a) * k as f32 / steps as f32).map(|a| (r * a.sin(), r * a.cos())));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned(o: &[P2], by: f32, z: f32) -> Vec<P2> {
        let (s, c) = by.sin_cos();
        o.iter().map(|p| (p.0 * c + p.1 * s, p.1 * c - p.0 * s + z)).collect()
    }

    /// The least distance between two outlines, less than nothing if they cut
    /// each other.
    fn gap(a: &[P2], b: &[P2]) -> f32 {
        let sides = |o: &[P2]| (0..o.len()).map(|i| (o[i], o[(i + 1) % o.len()])).collect::<Vec<_>>();
        let cross = |a: P2, b: P2, c: P2| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        let to = |p: P2, (a, b): (P2, P2)| {
            let (d, e) = ((b.0 - a.0, b.1 - a.1), (p.0 - a.0, p.1 - a.1));
            let t = ((d.0 * e.0 + d.1 * e.1) / (d.0 * d.0 + d.1 * d.1).max(1e-12)).clamp(0.0, 1.0);
            (e.0 - d.0 * t).hypot(e.1 - d.1 * t)
        };
        let mut least = f32::INFINITY;
        for (p, q) in sides(a) {
            for (r, s) in sides(b) {
                if (p.0 - r.0).abs() + (p.1 - r.1).abs() > 0.5 {
                    continue;
                }
                if cross(p, q, r) * cross(p, q, s) < 0.0 && cross(r, s, p) * cross(r, s, q) < 0.0 {
                    return -1.0;
                }
                least = least.min(to(p, (r, s))).min(to(r, (p, q)));
            }
        }
        least
    }

    #[test]
    fn wheels_run_in_each_other_with_the_play_they_should_have() {
        for (n, k) in [(20usize, 30usize), (12, 40), (8, 17), (32, 12), (60, 61)] {
            let (play, m) = (0.02, 0.2);
            let [a, b] = [n, k].map(|teeth| Wheel { teeth, r: 0.5 * m * teeth as f32, play });
            let (oa, ob) = (a.outline(), b.outline());
            for phase in 0..8 {
                let by = TAU / n as f32 * phase as f32 / 8.0;
                // The other one stands behind, a gap towards the first.
                let other = PI + PI / k as f32 - by * n as f32 / k as f32;
                let g = gap(&turned(&oa, by, 0.0), &turned(&ob, other, a.r + b.r));
                assert!(g > 0.3 * play && g < 0.9 * play, "{n} and {k} teeth in phase {phase}: {g}");
            }
        }
    }

    #[test]
    fn a_ring_leaves_room_for_the_wheel_that_runs_in_it() {
        for (n, k) in [(20usize, 60usize), (12, 40), (16, 48), (17, 25), (30, 36), (9, 90)] {
            let (play, m) = (0.02, 0.2);
            let a = Wheel { teeth: n, r: 0.5 * m * n as f32, play };
            let (oa, ring) = (a.outline(), a.ring(k).expect("it fits"));
            let r = 0.5 * m * k as f32;
            for phase in 0..8 {
                let by = TAU / n as f32 * phase as f32 / 8.0;
                let g = gap(&turned(&oa, by, r - a.r), &turned(&ring, by * n as f32 / k as f32, 0.0));
                assert!(g > 0.3 * play && g < 0.9 * play, "{n} in {k} teeth in phase {phase}: {g}");
            }
        }
        assert!(Wheel { teeth: 20, r: 2.0, play: 0.0 }.ring(20).is_none());
    }

    #[test]
    fn a_tooth_is_as_wide_as_a_gap_less_the_play() {
        let w = Wheel { teeth: 24, r: 3.0, play: 0.05 };
        let o = w.outline();
        let far = o.iter().map(|p| p.0.hypot(p.1)).fold((9.0f32, 0.0f32), |m, r| (m.0.min(r), m.1.max(r)));
        assert!((far.0 - (3.0 - 1.25 * 0.25)).abs() < 1e-3 && (far.1 - 3.25).abs() < 1e-3, "{far:?}");
        // Points of the first tooth on both sides of the pitch circle.
        let at = (1..FLANK + 1).find(|i| o[*i].0.hypot(o[*i].1) > 3.0).unwrap();
        let ([a, b], [ra, rb]) = ([o[at - 1], o[at]], [o[at - 1], o[at]].map(|p| p.0.hypot(p.1)));
        let t = (3.0 - ra) / (rb - ra);
        let half = (a.0 + (b.0 - a.0) * t).abs();
        assert!((2.0 * half - (PI * 0.25 / 2.0 - 0.025)).abs() < 1e-3, "{half}");
        // With all the play there can be half of it is left.
        let loose = Wheel { play: w.loosest(), ..w }.flank(HEAD);
        let side = loose.iter().min_by(|a, b| (a.0 - 3.0).abs().total_cmp(&(b.0 - 3.0).abs())).unwrap().1;
        assert!((side / w.half() - 0.25).abs() < 0.03, "{side}");
    }
}
