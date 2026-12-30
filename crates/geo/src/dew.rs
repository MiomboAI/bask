//! Dew on blades of grass.
//!
//! In the morning a row of beads stands along the edges of a blade, on its
//! teeth and hairs, shoulder to shoulder on the one that the air came from.
//! Finer ones cover its faces in patches, like a fur. The large drops the blade
//! has pressed out itself, at the tip and at the teeth below it: most are balls
//! that cling to an edge, some heavy ones are drawn out above. Leaves repel
//! water, so the small ones are round.

use crate::beads::{around, cap, Bead, Cap};
use crate::plants::{Clump, Course};
use crate::Mesh;
use em_base::hash::{combine, Rng};
use em_base::{v3, V3};
use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;

pub struct Dew {
    /// The grass that it lies on.
    pub on: Clump,
    /// Radius of most of the beads along the edges, cm, and how far apart they
    /// are.
    pub size: f32,
    pub every: f32,
    /// Fine beads for every square centimetre of a face, where it is covered.
    pub fine: f32,
    /// Large drops on a blade, on average.
    pub drops: f32,
}

/// Rings and corners of a ball up to that radius, cm.
const DETAIL: [(f32, (usize, usize)); 4] = [(0.012, (3, 6)), (0.04, (5, 10)), (0.08, (8, 16)), (f32::INFINITY, (16, 32))];
/// Bond number of a drop of 1 cm: weight against the pull of its surface.
const BOND: f32 = 13.5;

impl Dew {
    pub fn mesh(&self) -> Mesh {
        let mut m = Mesh::default();
        for (k, c) in self.on.courses().iter().enumerate() {
            let mut r = Rng::new(combine(self.on.seed ^ 0xde3, k as u32));
            // Some stand where the air is drier, and on all of them one side
            // is wetter than the other.
            let wet = r.range(0.6, 1.0);
            let from = if r.f() < 0.5 { 1.0 } else { -1.0 };
            for side in [-1.0, 1.0] {
                let wet = if side == from { wet } else { wet * r.range(0.2, 0.7) };
                self.edge(&mut m, c, side, wet, &mut r);
                self.face(&mut m, c, side, wet, &mut r);
            }
            // By chance there are none on one blade and several on the next.
            let next = |r: &mut Rng| -r.f().max(1e-6).ln() / self.drops.max(1e-6);
            let mut at = next(&mut r);
            while at < 1.0 && !m.is_full() {
                self.large(&mut m, c, &mut r);
                at += next(&mut r);
            }
            if m.is_full() {
                break;
            }
        }
        m
    }

    /// Stretches along a blade that carry more or less, and here and there
    /// nothing: something has brushed against it.
    fn stretches(r: &mut Rng) -> impl Fn(f32) -> f32 {
        let waves: [(f32, f32); 3] = std::array::from_fn(|k| (r.range(0.7, 2.0) * (k + 1) as f32, r.f() * TAU));
        move |s| 0.75 + 0.45 * waves.iter().map(|(often, at)| (often * s * TAU + at).sin()).sum::<f32>()
    }

    fn edge(&self, m: &mut Mesh, c: &Course, side: f32, wet: f32, r: &mut Rng) {
        let much = Dew::stretches(r);
        let mut s = 0.03;
        while s < 0.985 && !m.is_full() {
            let (at, much) = (c.at(s), (wet * much(s)).clamp(0.0, 1.0));
            // Now and then two have run together, and drunk what was near them.
            let run = r.f() < 0.05;
            let size = self.size * (0.28 * r.gauss()).exp().clamp(0.5, 1.8) * (0.55 + 0.45 * much) * if run { 1.6 } else { 1.0 };
            if much > 0.12 {
                let out = at.across * side;
                ball(m, at.place(side, self.on.fold) + out * (size * r.range(0.3, 0.8)) + at.face * (size * r.range(-0.4, 0.4)), size);
            }
            // The wetter, the closer: in the end they all but touch.
            let apart = self.every * (1.0 - much) * r.range(0.3, 2.2) + size * r.range(1.8, 4.5);
            s += apart / c.len;
        }
    }

    /// Fine dew in patches on the half of a blade towards an edge.
    fn face(&self, m: &mut Mesh, c: &Course, side: f32, wet: f32, r: &mut Rng) {
        let much = Dew::stretches(r);
        let area = c.len * self.on.width * 0.5;
        for _ in 0..(area * self.fine * wet) as usize {
            if m.is_full() {
                break;
            }
            let (s, x) = (r.range(0.03, 0.97), r.f().sqrt());
            if r.f() > much(s) * (0.35 + 0.65 * x) {
                continue;
            }
            let at = c.at(s);
            let size = self.size * r.range(0.35, 0.9) * (1.0 + 1.2 * r.f().powi(12));
            let up = if at.face.y >= 0.0 { at.face } else { at.face * -1.0 };
            ball(m, at.place(side * x, self.on.fold) + up * (0.55 * size), size);
        }
    }

    /// A large drop, the likelier the closer to the tip.
    fn large(&self, m: &mut Mesh, c: &Course, r: &mut Rng) {
        let size = (0.08 * (0.42 * r.gauss()).exp()).clamp(0.03, 0.16);
        let at = c.at(1.0 - 0.02 - 0.4 * r.f().powi(2));
        // Upside down, a blade still sheds it downwards.
        let down = if at.along.y > 0.0 { at.along * -1.0 } else { at.along };
        let side = if (at.across.y < 0.0) ^ (r.f() < 0.3) { 1.0 } else { -1.0 };
        let shape = &DROPS[r.u32() as usize % DROPS.len()];
        let kind = r.f();
        if size < 0.07 || kind < 0.55 {
            // It has a blade's edge in it, and sits on one of its faces.
            let out = at.across * side * r.range(0.45, 0.85) + at.face * r.range(-0.45, 0.45);
            ball(m, at.place(side, self.on.fold) + out * size, size);
        } else if kind < 0.85 {
            shape.0.put(m, at.place(side * (1.0 - 0.3 * size / at.w.max(size)), self.on.fold), at.across * side, down, size);
        } else {
            // Two halves about the blade make one drop that it runs through.
            let turn = r.range(-0.4, 0.4);
            let out = (at.face * turn.cos() + at.across * turn.sin()).norm();
            let across = [size * r.range(0.95, 1.15), size * r.range(0.75, 1.0)];
            [1.0, -1.0].iter().zip(across).for_each(|(way, size)| shape.1.put(m, at.p, out * *way, down, size));
        }
    }
}

/// Shapes of large drops for a radius of 1: on an edge, and one half of those
/// that clasp a blade.
static DROPS: LazyLock<Vec<(Half, Half)>> = LazyLock::new(|| {
    let make = |k: u32| {
        let mut r = Rng::new(combine(0xd7e, k));
        let odd: [(f32, f32); 3] = std::array::from_fn(|_| (0.05 * r.gauss(), r.f() * TAU));
        let line = around(|a| 1.0 + odd.iter().enumerate().map(|(i, (w, at))| w * ((i + 1) as f32 * a + at).cos()).sum::<f32>());
        let mut half = |long: f32, wide: f32, high: f32| {
            let b = Bead { foot: [long * SOLVED, wide * SOLVED], high: high * SOLVED, slope: 90.0, deep: 0.0, tail: r.range(0.6, 1.0), line: line.clone() };
            Half((0..8).find_map(|k| cap(&Bead { high: b.high * em_base::power(0.85, k), ..b.clone() }, 48)).expect("so little water holds anywhere"))
        };
        (half(2.9, 0.75, 1.15), half(3.3, 1.9, 0.95))
    };
    (0..8).map(make).collect()
});
/// Radius for which they were worked out, cm: weight tells at that size.
const SOLVED: f32 = 0.12;

struct Half(Cap);

impl Half {
    /// On a place whose surface looks `out`, with its belly `down`, of radius
    /// `r`.
    fn put(&self, m: &mut Mesh, at: V3, out: V3, down: V3, r: f32) {
        let down = (down - out * down.dot(out)).norm();
        let side = down.cross(out);
        let turn = |p: V3| down * p.x + out * p.y + side * p.z;
        let (cap, scale) = (&self.0, r / SOLVED);
        let base = m.p.len() as u32;
        for (p, n) in cap.p.iter().zip(&cap.n) {
            m.push(at + turn(*p) * scale, turn(*n), [0.0; 2]);
        }
        let (seg, rings) = (cap.seg as u32, cap.rings as u32);
        let ring = |i: u32, j: u32| base + 1 + (i - 1) * seg + j % seg;
        for j in 0..seg {
            m.tri.push([base, ring(1, j + 1), ring(1, j)]);
            (1..rings).for_each(|i| m.quad(ring(i, j), ring(i, j + 1), ring(i + 1, j + 1), ring(i + 1, j)));
        }
        let floor = m.push(at, out * -1.0, [0.0; 2]);
        for j in 0..seg {
            let p = m.p[ring(rings, j) as usize];
            m.push(p, out * -1.0, [0.0; 2]);
        }
        (0..seg).for_each(|j| m.tri.push([floor, floor + 1 + j, floor + 1 + (j + 1) % seg]));
    }
}

/// A bead of radius `r` about `at`. Its weight draws it out downwards.
fn ball(m: &mut Mesh, at: V3, r: f32) {
    let (rings, seg) = DETAIL.iter().find(|d| r <= d.0).expect("the last holds for all").1;
    let sag = (BOND * r * r).min(0.6);
    let base = m.p.len() as u32;
    let mut put = |i: usize, j: usize| {
        let (sin, cos) = (PI * i as f32 / rings as f32).sin_cos();
        let (s, c) = (TAU * j as f32 / seg as f32).sin_cos();
        // Narrower above, broader below.
        let wide = r * (1.0 - 0.10 * sag) * (1.0 - 0.45 * sag * cos);
        let tall = r * (1.0 + 0.20 * sag);
        let slope = 0.45 * sag * r * (1.0 - 0.10 * sag) * sin;
        let out = v3(sin * c / wide, cos / tall, sin * s / wide) + V3::Y * (slope * sin / (wide * tall));
        m.push(at + v3(wide * sin * c, tall * cos, wide * sin * s), out.norm(), [0.0; 2])
    };
    put(0, 0);
    (1..rings).for_each(|i| (0..seg).for_each(|j| {
        put(i, j);
    }));
    let last = put(rings, 0);
    let (seg, rings) = (seg as u32, rings as u32);
    let ring = |i: u32, j: u32| base + 1 + (i - 1) * seg + j % seg;
    for j in 0..seg {
        m.tri.push([base, ring(1, j + 1), ring(1, j)]);
        (1..rings - 1).for_each(|i| m.quad(ring(i, j), ring(i, j + 1), ring(i + 1, j + 1), ring(i + 1, j)));
        m.tri.push([last, ring(rings - 1, j), ring(rings - 1, j + 1)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grass() -> Clump {
        Clump { count: 6, radius: 2.0, height: 12.0, width: 0.5, lean: 10.0, curl: 30.0, fold: 0.3, seg: 24, seed: 4 }
    }

    /// Every bead is closed, and its corners know what is out.
    #[test]
    fn beads_are_closed() {
        for r in [0.01, 0.03, 0.06, 0.15] {
            let mut m = Mesh::default();
            ball(&mut m, V3::ZERO, r);
            let (volume, _) = m.measure(&em_base::Xf::ID);
            let whole = 4.0 / 3.0 * PI * r * r * r;
            assert!((0.6..1.15).contains(&(volume / whole)), "{r}: {} of a ball", volume / whole);
            for t in 0..m.tri.len() {
                let [a, b, c] = m.corners(t, 0.0);
                let n = (b - a).cross(c - a);
                assert!(m.tri[t].iter().all(|i| m.n[*i as usize].dot(n) > 0.0), "{r}: a normal looks in");
            }
        }
    }

    /// The beads touch the blades that were made from the same numbers.
    #[test]
    fn dew_lies_on_its_grass() {
        let leaf = grass().mesh();
        let dew = Dew { on: grass(), size: 0.018, every: 0.1, fine: 60.0, drops: 0.6 }.mesh();
        assert!(dew.tri.len() > 10_000);
        let far = dew.p.iter().step_by(97).map(|p| leaf.p.iter().map(|q| (*q - *p).len()).fold(f32::MAX, f32::min)).fold(0.0, f32::max);
        // Corners of the blades are half a centimetre apart.
        assert!(far < 0.45, "{far} cm from any blade");
    }
}
