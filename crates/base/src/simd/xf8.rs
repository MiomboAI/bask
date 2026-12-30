//! Eight affine transforms side by side.

use super::*;
use crate::vec::Xf;

#[derive(Copy, Clone, Debug)]
pub struct Xf8 {
    pub x: V3x8,
    pub y: V3x8,
    pub z: V3x8,
    pub o: V3x8,
}

/// Turns object normals into world normals, eight transforms at a time.
#[derive(Copy, Clone, Debug)]
pub struct Normals8 {
    x: V3x8,
    y: V3x8,
    z: V3x8,
}

impl Xf8 {
    /// Transform `m[l]` in lane `l`.
    #[inline(always)]
    pub fn load(m: [&Xf; LANES]) -> Xf8 {
        let [xx, xy, xz, yx, yy, yz, zx, zy, zz, ox, oy, oz] = load12(m);
        Xf8 { x: V3x8::new(xx, xy, xz), y: V3x8::new(yx, yy, yz), z: V3x8::new(zx, zy, zz), o: V3x8::new(ox, oy, oz) }
    }
    /// The same transform in every lane.
    #[inline(always)]
    pub fn splat(m: &Xf) -> Xf8 {
        Xf8 { x: V3x8::splat(m.x), y: V3x8::splat(m.y), z: V3x8::splat(m.z), o: V3x8::splat(m.o) }
    }
    /// Same blend as `Xf::lerp`.
    #[inline(always)]
    pub fn mix(a: &Xf8, b: &Xf8, t: Fx8) -> Xf8 {
        let m = |a, b| V3x8::mix(a, b, t);
        Xf8 { x: m(a.x, b.x), y: m(a.y, b.y), z: m(a.z, b.z), o: m(a.o, b.o) }
    }
    #[inline(always)]
    pub fn vector(&self, v: V3x8) -> V3x8 {
        self.x * v.x + self.y * v.y + self.z * v.z
    }
    #[inline(always)]
    pub fn point(&self, p: V3x8) -> V3x8 {
        self.vector(p) + self.o
    }
    /// The inverse transpose up to a positive factor.
    #[inline(always)]
    pub fn normals(&self) -> Normals8 {
        let (x, y, z) = (self.y.cross(self.z), self.z.cross(self.x), self.x.cross(self.y));
        // Mirroring transforms flip the cofactors.
        let s = Fx8::one().copysign(self.x.dot(x));
        Normals8 { x: x * s, y: y * s, z: z * s }
    }
}

impl Normals8 {
    /// World direction of an object normal, unit length.
    #[inline(always)]
    pub fn apply(&self, n: V3x8) -> V3x8 {
        (self.x * n.x + self.y * n.y + self.z * n.z).norm()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{v3, V3};

    #[test]
    fn lanes_match_scalar_transforms() {
        let m: [Xf; 8] = std::array::from_fn(|i| {
            let f = i as f32;
            let s = if i % 3 == 0 { -1.0 } else { 1.0 };
            Xf::translate(v3(f, -f, 2.0)) * Xf::rotate(v3(1.0, f, -0.5).norm(), f * 0.7) * Xf::scale(v3(1.0 + f, s, 0.5))
        });
        let (p, n) = (v3(0.3, 4.0, -7.0), v3(0.2, -0.9, 0.4).norm());
        let x = Xf8::load(m.each_ref());
        let (q, w) = (x.point(V3x8::splat(p)), x.normals().apply(V3x8::splat(n)));
        for i in 0..8 {
            let want: V3 = m[i].inverse().normal_by_inverse(n).norm();
            assert!((q.lane(i) - m[i].point(p)).len() < 1e-4 && (w.lane(i) - want).len() < 1e-4, "lane {i}");
            assert_eq!(Xf8::splat(&m[i]).point(V3x8::splat(p)).to_lanes(), [m[i].point(p); 8], "to the last bit");
        }
    }
}
