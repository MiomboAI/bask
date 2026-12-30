//! Screw threads: a ridge with flanks of 60 degrees that winds around a rod,
//! or around the hole of a nut, and rises like the thread of nearly every screw
//! when it is turned to the right.

use crate::mesh::Mesh;
use crate::profile::P2;
use crate::shapes::CREASE;
use em_base::{v3, V3};
use std::f32::consts::TAU;

/// A thread as wide as `r`, which rises by `pitch` in one turn.
#[derive(Copy, Clone, Debug)]
pub struct Thread {
    pub r: f32,
    pub h: f32,
    pub pitch: f32,
}

/// The groove of the rod from its bottom, in shares of the pitch: how far
/// along, and how deep. Its ground is an arc between the flanks, the ridge has
/// a flat top.
const ROD: [P2; 7] = [(-0.125, 0.5413), (-0.0722, 0.5941), (0.0, 0.6134), (0.0722, 0.5941), (0.125, 0.5413), (0.4375, 0.0), (0.5625, 0.0)];
/// What fills that groove in a nut, a little short of its ground.
const NUT: [P2; 4] = [(-0.125, 0.5413), (0.125, 0.5413), (0.4375, 0.0), (0.5625, 0.0)];
/// How deep the ends are slanted, in shares of the pitch.
const SLANT: f32 = 0.66;

impl Thread {
    /// A rod that stands on y = 0 with this thread around it.
    pub fn rod(&self) -> Mesh {
        let deep = |y: f32| (SLANT * self.pitch - y.min(self.h - y)).max(0.0);
        let (mut m, ends) = self.wound(&ROD, false, |y, groove| self.r - groove.max(deep(y)));
        for (ring, y, up) in [(&ends[0], 0.0, false), (&ends[1], self.h, true)] {
            fan(&mut m, ring, y, up);
        }
        m.smooth(CREASE);
        m
    }

    /// A tube with the thread inside for such a rod to turn in, `play` between
    /// their flanks, and a wall of `wall` around it.
    pub fn nut(&self, wall: f32, play: f32) -> Mesh {
        // Across the flanks it is half of what it is across the rod.
        let r = self.r + 2.0 * play;
        let wide = |y: f32| r + 0.1 * self.pitch - y.min(self.h - y);
        let (mut m, ends) = self.wound(&NUT, true, |y, ridge| (r - ridge).max(wide(y)));
        let far = r + 0.1 * self.pitch + wall;
        let n = ends[0].len();
        let out: Vec<P2> = (0..n).map(|i| turn(i, n - 1)).map(|(s, c)| (far * s, far * c)).collect();
        for i in 0..n - 1 {
            let j = i + 1;
            let at = |p: P2, y: f32| v3(p.0, y, p.1);
            four(&mut m, [at(out[i], 0.0), at(out[j], 0.0), at(out[j], self.h), at(out[i], self.h)]);
            four(&mut m, [at(ends[0][i], 0.0), at(ends[0][j], 0.0), at(out[j], 0.0), at(out[i], 0.0)]);
            four(&mut m, [at(out[i], self.h), at(out[j], self.h), at(ends[1][j], self.h), at(ends[1][i], self.h)]);
        }
        m.smooth(CREASE);
        m
    }

    /// The thread itself, and where it ends below and above. `r` tells the
    /// radius from the height and the depth of the profile there.
    fn wound(&self, profile: &[P2], inside: bool, r: impl Fn(f32, f32) -> f32) -> (Mesh, [Vec<P2>; 2]) {
        let sides = ((64.0 + 24.0 * self.r.sqrt()) as usize).min(256);
        let depth = |along: f32| {
            let x = along - (along - profile[0].0).floor();
            let k = profile.iter().rposition(|p| p.0 <= x).unwrap_or(0);
            let (a, b) = (profile[k], profile.get(k + 1).copied().unwrap_or((profile[0].0 + 1.0, profile[0].1)));
            self.pitch * (a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0))
        };
        let turns = (self.h / self.pitch).ceil() as i32;
        let rows: Vec<f32> = (-1..=turns).flat_map(|k| profile.iter().map(move |p| k as f32 + p.0)).collect();
        // Up along each side of the rod, from one line of the profile to the
        // next. What lies beyond an end is put on it.
        let column = |i: usize| -> Vec<V3> {
            let (round, (s, c)) = (i as f32 / sides as f32, turn(i, sides));
            let at = |y: f32| {
                let r = r(y, depth(y / self.pitch - round));
                v3(r * s, y, r * c)
            };
            rows.iter().map(|row| at((self.pitch * (row + round)).clamp(0.0, self.h))).chain([at(self.h)]).collect()
        };
        let all: Vec<Vec<V3>> = (0..=sides).map(column).collect();
        let mut m = Mesh::default();
        for (a, b) in all.windows(2).map(|w| (&w[0], &w[1])) {
            for j in 0..rows.len() {
                let face = [a[j], b[j], b[j + 1], a[j + 1]];
                four(&mut m, if inside { [face[1], face[0], face[3], face[2]] } else { face });
            }
        }
        let end = |j: usize| all.iter().map(|c| (c[j].x, c[j].z)).collect();
        (m, [end(0), end(rows.len())])
    }
}

/// The sine and cosine of side `i` of `n`; the last one is the first again.
fn turn(i: usize, n: usize) -> (f32, f32) {
    (TAU * (i % n) as f32 / n as f32).sin_cos()
}

/// A face with four corners, of which some may be in one place.
fn four(m: &mut Mesh, [a, b, c, d]: [V3; 4]) {
    for t in [[a, b, c], [a, c, d]] {
        if t[0] == t[1] || t[1] == t[2] || t[2] == t[0] {
            continue;
        }
        let first = m.p.len() as u32;
        for p in t {
            m.push(p, V3::Y, [p.x.atan2(p.z), p.y]);
        }
        m.tri.push([first, first + 1, first + 2]);
    }
}

fn fan(m: &mut Mesh, ring: &[P2], y: f32, up: bool) {
    for w in ring.windows(2) {
        let [a, b] = [w[0], w[1]].map(|p| v3(p.0, y, p.1));
        let c = v3(0.0, y, 0.0);
        four(m, if up { [c, a, b, b] } else { [c, b, a, a] });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Thread = Thread { r: 0.5, h: 2.0, pitch: 0.15 };

    fn volume(m: &Mesh) -> f32 {
        m.tri.iter().map(|t| t.map(|i| m.p[i as usize])).map(|[a, b, c]| a.dot(b.cross(c)) / 6.0).sum()
    }

    /// Every side of a face belongs to one other face, which goes along it the
    /// other way.
    fn is_closed(m: &Mesh) -> bool {
        let key = |i: u32| [m.p[i as usize].x, m.p[i as usize].y, m.p[i as usize].z].map(|c| (c * 1e5).round() as i32);
        let mut open = std::collections::HashMap::new();
        for t in &m.tri {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (a, b) = (key(a), key(b));
                *open.entry((a.min(b), a.max(b))).or_insert(0) += if a < b { 1 } else { -1 };
            }
        }
        open.values().all(|n| *n == 0)
    }

    #[test]
    fn rod_and_nut_are_closed_and_right_side_out() {
        let (rod, nut) = (T.rod(), T.nut(0.1, 0.004));
        assert!(is_closed(&rod) && is_closed(&nut));
        let round = |r: f32| std::f32::consts::PI * r * r * T.h;
        // Between a rod as wide as the ground of the thread and one as wide as
        // its ridge, by the share that the ridge takes.
        let (v, w) = (volume(&rod) / round(0.5), volume(&nut) / (round(0.623) - round(0.5)));
        assert!((0.80..0.88).contains(&v) && (1.2..1.6).contains(&w), "{v} {w}");
        let far = rod.p.iter().map(|p| p.x.hypot(p.z)).fold(0.0, f32::max);
        assert!((far - 0.5).abs() < 1e-3, "{far}");
    }

    #[test]
    fn it_rises_to_the_right() {
        // The highest ridge below the middle, seen from two sides.
        let ridge = |to: V3| {
            let near = |p: &&V3| (p.x * to.x + p.z * to.z) > 0.499 && p.y < 1.0;
            T.rod().p.iter().filter(near).map(|p| p.y).fold(0.0, f32::max)
        };
        // From z a quarter of a turn towards x: a quarter of the pitch.
        let rise = ridge(V3::X) - ridge(V3::Z);
        let quarter = (rise / T.pitch).rem_euclid(1.0);
        assert!((quarter - 0.25).abs() < 0.02, "{quarter}");
    }
}
