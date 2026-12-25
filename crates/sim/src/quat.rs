//! Unit quaternions for orientations that change in small steps.

use em_base::{Xf, V3};

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Quat {
    pub v: V3,
    pub w: f32,
}

impl std::ops::Mul for Quat {
    type Output = Quat;
    /// Turn by `o` first, then by `self`.
    fn mul(self, o: Quat) -> Quat {
        Quat { v: o.v * self.w + self.v * o.w + self.v.cross(o.v), w: self.w * o.w - self.v.dot(o.v) }
    }
}

impl Quat {
    pub const ID: Quat = Quat { v: V3::ZERO, w: 1.0 };

    pub fn about(axis: V3, angle: f32) -> Quat {
        let (s, c) = (angle * 0.5).sin_cos();
        Quat { v: axis.norm() * s, w: c }
    }

    /// Orientation of a rotation matrix.
    pub fn of(m: &Xf) -> Quat {
        let t = m.x.x + m.y.y + m.z.z;
        let q = if t > 0.0 {
            Quat { v: V3::new(m.y.z - m.z.y, m.z.x - m.x.z, m.x.y - m.y.x), w: 1.0 + t }
        } else if m.x.x > m.y.y && m.x.x > m.z.z {
            Quat { v: V3::new(1.0 + m.x.x - m.y.y - m.z.z, m.y.x + m.x.y, m.z.x + m.x.z), w: m.y.z - m.z.y }
        } else if m.y.y > m.z.z {
            Quat { v: V3::new(m.y.x + m.x.y, 1.0 + m.y.y - m.x.x - m.z.z, m.z.y + m.y.z), w: m.z.x - m.x.z }
        } else {
            Quat { v: V3::new(m.z.x + m.x.z, m.z.y + m.y.z, 1.0 + m.z.z - m.x.x - m.y.y), w: m.x.y - m.y.x }
        };
        q.unit()
    }

    pub fn unit(self) -> Quat {
        let k = 1.0 / (self.v.len2() + self.w * self.w).sqrt();
        Quat { v: self.v * k, w: self.w * k }
    }
    pub fn back(self) -> Quat {
        Quat { v: -self.v, w: self.w }
    }
    #[inline(always)]
    pub fn turn(self, p: V3) -> V3 {
        let c = self.v.cross(p) * 2.0;
        p + c * self.w + self.v.cross(c)
    }
    /// After a further small rotation `r` (axis times angle, world space).
    pub fn nudged(self, r: V3) -> Quat {
        (Quat { v: r * 0.5, w: 1.0 } * self).unit()
    }
    /// Rotation that leads from `o` to `self`, as axis times angle.
    pub fn since(self, o: Quat) -> V3 {
        let d = self * o.back();
        d.v * 2f32.copysign(d.w)
    }
    pub fn mix(self, o: Quat, t: f32) -> Quat {
        let s = if self.v.dot(o.v) + self.w * o.w < 0.0 { -t } else { t };
        Quat { v: self.v * (1.0 - t) + o.v * s, w: self.w * (1.0 - t) + o.w * s }.unit()
    }
    pub fn matrix(self) -> Xf {
        Xf { x: self.turn(V3::X), y: self.turn(V3::Y), z: self.turn(V3::Z), o: V3::ZERO }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    #[test]
    fn agrees_with_matrices() {
        let axes = [v3(0.3, -0.5, 0.8), V3::X, V3::Y, v3(-0.2, 0.1, -1.0)];
        for (i, a) in axes.iter().enumerate() {
            let angle = 0.4 + 1.4 * i as f32;
            let (m, q) = (Xf::rotate(a.norm(), angle), Quat::about(*a, angle));
            let p = v3(1.0, 2.0, -0.7);
            assert!((m.point(p) - q.turn(p)).len() < 1e-5);
            assert!((Quat::of(&m).turn(p) - q.turn(p)).len() < 1e-5);
            assert!((q.back().turn(q.turn(p)) - p).len() < 1e-5);
            let r = v3(0.01, -0.02, 0.005);
            assert!((q.nudged(r).since(q) - r).len() < 1e-4);
        }
    }
}
