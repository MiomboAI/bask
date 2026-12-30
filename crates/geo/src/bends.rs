//! Bodies worked on as a whole: twisted, bent over, or narrower at the top.

use crate::mesh::Mesh;
use em_base::{v3, Xf, V3};

/// What is done to a body that stands on y = 0. Angles are in radians.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Bend {
    /// Its top turns by so much against its foot.
    Twist(f32),
    /// It leans over to the right along an arc that turns by so much, as long as it
    /// was high.
    Over(f32),
    /// Its top is so many times as wide as its foot.
    Taper(f32),
}

impl Bend {
    /// Where a point of a body goes that is so `high`.
    pub fn moved(self, p: V3, high: f32) -> V3 {
        self.at(p, high)[0]
    }

    /// The same, and how that changes along x, y and z.
    fn at(self, p: V3, high: f32) -> [V3; 4] {
        match self {
            Bend::Twist(by) => {
                let k = by / high;
                let (s, c) = (k * p.y).sin_cos();
                let (x, z) = (v3(c, 0.0, s), v3(-s, 0.0, c));
                let q = x * p.x + z * p.z;
                [q + V3::Y * p.y, x, v3(-q.z * k, 1.0, q.x * k), z]
            }
            // What is below the foot or above the top goes on straight.
            Bend::Over(by) if by.abs() > 1e-6 => {
                let k = by / high;
                let on = p.y.clamp(0.0, high);
                let (s, c) = (k * on).sin_cos();
                let (out, up) = (v3(c, -s, 0.0), v3(s, c, 0.0));
                let middle = v3((1.0 - c) / k, s / k, p.z);
                let long = if on == p.y { 1.0 - k * p.x } else { 1.0 };
                [middle + out * p.x + up * (p.y - on), out, up * long, V3::Z]
            }
            Bend::Over(_) => [p, V3::X, V3::Y, V3::Z],
            Bend::Taper(top) => {
                let slope = (top - 1.0) / high;
                // A tip keeps a width, or it would face nowhere.
                let k = (1.0 + slope * p.y).max(1e-4);
                [v3(p.x * k, p.y, p.z * k), V3::X * k, v3(p.x * slope, 1.0, p.z * slope), V3::Z * k]
            }
        }
    }

    /// Whether something between these two ends of its sides would come to lie the
    /// wrong way round: that is on the inside of an arc tighter than it is wide.
    pub fn folds(self, high: f32, sides: [f32; 2]) -> bool {
        matches!(self, Bend::Over(by) if sides.iter().any(|x| x * by >= high))
    }
}

impl Mesh {
    /// Work on it as part of a body so `high`, in whose space it lies as `xf` says,
    /// to within `leeway` in its own.
    pub fn bend(&mut self, how: Bend, high: f32, xf: &Xf, leeway: f32) {
        let back = xf.inverse();
        self.warp(leeway, |s| {
            let one = |p: &V3| {
                let [to, x, y, z] = how.at(xf.point(*p), high);
                let along = |v: V3| back.vector(x * v.x + y * v.y + z * v.z);
                [back.point(to), along(xf.x), along(xf.y), along(xf.z)]
            };
            s.p.iter().map(one).collect()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::{closed, volume};
    use crate::shapes::{lathe, rounded_box};
    use std::f32::consts::{FRAC_PI_2, PI};

    fn bent(m: &Mesh, how: Bend, high: f32) -> Mesh {
        let mut m = m.clone();
        m.bend(how, high, &Xf::ID, 0.0);
        assert!(closed(&m), "{how:?} leaves it open");
        for t in 0..m.tri.len() {
            let n = m.face_normal(t, 0.0);
            assert!(n.len() < 1e-6 || m.tri[t].iter().all(|&i| m.n[i as usize].dot(n.norm()) > 0.8), "{how:?}: triangle {t} does not look the way it lies");
        }
        m
    }

    #[test]
    fn what_is_twisted_or_bent_holds_as_much_and_what_tapers_as_it_should() {
        let post = rounded_box(v3(2.0, 10.0, 1.0), 0.0, 1);
        for (how, want) in [
            (Bend::Twist(PI), 20.0),
            (Bend::Over(FRAC_PI_2), 20.0),
            (Bend::Over(-2.0 * PI), 20.0),
            (Bend::Over(0.0), 20.0),
            (Bend::Taper(0.5), 20.0 * (1.0 + 0.5 + 0.25) / 3.0),
            (Bend::Taper(0.0), 20.0 / 3.0),
            (Bend::Taper(2.0), 20.0 * 7.0 / 3.0),
        ] {
            let m = bent(&post, how, 10.0);
            assert!((volume(&m) / want - 1.0).abs() < 4e-3, "{how:?}: {} instead of {want}", volume(&m));
        }
        // A quarter of a ring, whose middle line is as long as the post was high.
        let b = bent(&lathe(&[(0.0, 0.0), (1.0, 0.0), (1.0, 10.0), (0.0, 10.0)], 64), Bend::Over(FRAC_PI_2), 10.0).bounds();
        let r = 10.0 / FRAC_PI_2;
        assert!((b.hi - v3(r, r + 1.0, 1.0)).len() < 0.01 && (b.lo - v3(-1.0, 0.0, -1.0)).len() < 0.01, "{b:?}");
    }

    #[test]
    fn a_part_of_a_body_goes_with_the_whole() {
        // The upper half, lying on its side in a space of its own, twice as large.
        let xf = Xf::translate(v3(0.0, 5.0, 0.0)) * Xf::rotate(V3::X, FRAC_PI_2) * Xf::scale(V3::splat(0.5));
        let mut part = rounded_box(v3(2.0, 10.0, 1.0), 0.0, 1);
        part.transform(&Xf::translate(v3(0.0, 5.0, 0.0)));
        let mut own = part.clone();
        own.transform(&xf.inverse());
        for how in [Bend::Twist(2.0), Bend::Over(1.0), Bend::Taper(0.4)] {
            let (mut a, mut b) = (part.clone(), own.clone());
            a.bend(how, 15.0, &Xf::ID, 0.0);
            b.bend(how, 15.0, &xf, 0.0);
            b.transform(&xf);
            let (a, b) = (a.bounds(), b.bounds());
            assert!((a.lo - b.lo).len() < 0.02 && (a.hi - b.hi).len() < 0.02, "{how:?}: {a:?} {b:?}");
        }
        assert!(Bend::Over(PI).folds(10.0, [-1.0, 4.0]) && Bend::Over(-PI).folds(10.0, [-4.0, 1.0]));
        assert!(!Bend::Over(PI).folds(10.0, [-4.0, 3.0]) && !Bend::Twist(9.0).folds(1.0, [-5.0, 5.0]));
    }
}
