//! Mesh generators. All sizes are centimetres; objects stand on y = 0 and are
//! centred in x and z unless stated otherwise.

use crate::fill::fill;
use crate::mesh::Mesh;
use crate::profile::{area, joined, triangulate, P2};
use em_base::{v3, Xf, V3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Default crease angle: edges sharper than this stay sharp.
pub const CREASE: f32 = 0.7;

/// Sine and cosine after `i` of `seg` steps around; the last step ends
/// exactly where the first began.
fn turn(i: usize, seg: usize) -> (f32, f32) {
    (TAU * (i % seg) as f32 / seg as f32).sin_cos()
}

/// Unit-topology sphere centred on the origin.
pub fn sphere(r: f32, seg: usize) -> Mesh {
    let rings = seg.max(4) / 2;
    let seg = seg.max(8);
    let mut m = Mesh::default();
    for j in 0..=rings {
        let th = PI * j as f32 / rings as f32;
        for i in 0..=seg {
            let (s, c) = turn(i, seg);
            let n = v3(th.sin() * c, th.cos(), th.sin() * s);
            m.push(n * r, n, [TAU * i as f32 / seg as f32 * r, (PI - th) * r]);
        }
    }
    let w = seg as u32 + 1;
    for j in 0..rings as u32 {
        for i in 0..seg as u32 {
            let a = j * w + i;
            if j > 0 {
                m.tri.push([a, a + 1, a + w + 1]);
            }
            if j + 1 < rings as u32 {
                m.tri.push([a, a + w + 1, a + w]);
            }
        }
    }
    m
}

/// Box of `size` standing on y = 0 with every edge rounded by `r`.
pub fn rounded_box(size: V3, r: f32, seg: usize) -> Mesh {
    let half = size * 0.5;
    let r = r.min(half.x.min(half.y).min(half.z)).max(0.0);
    let seg = if r > 0.0 { seg.max(1) } else { 0 };
    let inner = half - V3::splat(r);
    // Per axis: rounded strip, flat span, rounded strip.
    let steps: Vec<(f32, f32)> = {
        let arc = |i: usize| (FRAC_PI_2 * 0.5) * i as f32 / seg.max(1) as f32;
        let mut v: Vec<(f32, f32)> = (0..=seg).rev().map(|i| (-1.0, arc(i).tan())).collect();
        v.extend((0..=seg).map(|i| (1.0, arc(i).tan())));
        v
    };
    let mut m = Mesh::default();
    // Surface coordinates run along x (or z, on the ends) and up the walls.
    for (axis, ua, va) in [(0, 2, 1), (1, 0, 2), (2, 0, 1)] {
        let mirrored = axis < 2;
        for sign in [-1.0f32, 1.0] {
            let base = m.p.len() as u32;
            let w = steps.len() as u32;
            for &(sv, tv) in &steps {
                for &(su, tu) in &steps {
                    let mut dir = V3::ZERO;
                    dir[axis] = sign;
                    dir[ua] = su * tu;
                    dir[va] = sv * tv;
                    let dir = dir.norm();
                    let mut p = V3::ZERO;
                    p[axis] = sign * inner[axis];
                    p[ua] = su * inner[ua];
                    p[va] = sv * inner[va];
                    let p = p + dir * r;
                    m.push(p + v3(0.0, half.y, 0.0), dir, [p[ua] + half[ua], p[va] + half[va]]);
                }
            }
            for j in 0..w - 1 {
                for i in 0..w - 1 {
                    let a = base + j * w + i;
                    if (sign > 0.0) != mirrored {
                        m.quad(a, a + 1, a + w + 1, a + w);
                    } else {
                        m.quad(a, a + w, a + w + 1, a + 1);
                    }
                }
            }
        }
    }
    m
}

/// Flat rectangle in the xz plane, facing +y.
pub fn plane(w: f32, d: f32) -> Mesh {
    let mut m = Mesh::default();
    for (x, z) in [(-0.5, -0.5), (-0.5, 0.5), (0.5, 0.5), (0.5, -0.5)] {
        m.push(v3(x * w, 0.0, z * d), V3::Y, [(x + 0.5) * w, (z + 0.5) * d]);
    }
    m.quad(0, 1, 2, 3);
    m
}

/// Regular grid over `w` x `d`, facing +y. `h[j][i]` is the height at column
/// `i` of `nx + 1` (along x) and row `j` of `nz + 1` (along z).
pub fn height_grid(w: f32, d: f32, nx: usize, nz: usize, h: &[Vec<f32>]) -> Mesh {
    let mut m = Mesh::default();
    let (dx, dz) = (w / nx as f32, d / nz as f32);
    for j in 0..=nz {
        for i in 0..=nx {
            let g = |i: usize, j: usize| h[j.min(nz)][i.min(nx)];
            let sx = (g(i + 1, j) - g(i.saturating_sub(1), j)) / (dx * if i == 0 || i == nx { 1.0 } else { 2.0 });
            let sz = (g(i, j + 1) - g(i, j.saturating_sub(1))) / (dz * if j == 0 || j == nz { 1.0 } else { 2.0 });
            let (x, z) = ((i as f32 / nx as f32 - 0.5) * w, (j as f32 / nz as f32 - 0.5) * d);
            m.push(v3(x, h[j][i], z), v3(-sx, 1.0, -sz).norm(), [x, z]);
        }
    }
    let row = nx as u32 + 1;
    for j in 0..nz as u32 {
        for i in 0..nx as u32 {
            let a = j * row + i;
            m.quad(a, a + row, a + row + 1, a + 1);
        }
    }
    m
}

/// Surface of revolution around y. `profile` is a list of (radius, height)
/// points; consecutive points are joined by straight segments, and edges
/// flatter than the crease angle shade smooth. Traverse the profile so that
/// the solid lies to its left (bottom centre, outwards, up, back in).
pub fn lathe(profile: &[(f32, f32)], seg: usize) -> Mesh {
    let mut m = Mesh::default();
    let seg = seg.max(8);
    let mut arc = 0.0;
    for (k, &(r, y)) in profile.iter().enumerate() {
        if k > 0 {
            let (r0, y0) = profile[k - 1];
            arc += (r - r0).hypot(y - y0);
        }
        for i in 0..=seg {
            let (s, c) = turn(i, seg);
            m.push(v3(r * c, y, r * s), V3::Y, [TAU * i as f32 / seg as f32 * r, arc]);
        }
    }
    let w = seg as u32 + 1;
    for k in 0..profile.len() as u32 - 1 {
        for i in 0..seg as u32 {
            let a = k * w + i;
            if profile[k as usize + 1].0 > 1e-6 {
                m.tri.push([a, a + w, a + w + 1]);
            }
            if profile[k as usize].0 > 1e-6 {
                m.tri.push([a, a + w + 1, a + 1]);
            }
        }
    }
    m.smooth(CREASE);
    m
}

/// Tube of varying radius along a polyline, with rounded ends. `flat` is the
/// thickness of its section over the width; the wide side lies across the
/// plane the path bends in, as in the handle of a cup.
pub fn tube(path: &[(V3, f32)], flat: f32, seg: usize) -> Mesh {
    let mut m = Mesh::default();
    if path.len() < 2 {
        return m;
    }
    let seg = seg.max(5);
    let dir = |i: usize| (path[(i + 1).min(path.len() - 1)].0 - path[i.saturating_sub(1)].0).norm();
    let bend = (1..path.len()).fold(V3::ZERO, |s, i| s + dir(i - 1).cross(dir(i)));
    let across = [bend, dir(0).cross(V3::Y), V3::X].into_iter().find(|v| v.len2() > 1e-6);
    let mut side = across.expect("X is not zero");
    let mut rings: Vec<(V3, V3, V3, f32, f32)> = vec![]; // centre, side, tangent, radius, slope
    let caps = 6;
    let mut ring = |c: V3, side: V3, t: V3, r: f32, bend: f32| rings.push((c, side, t, r, bend));
    for (i, &(c, r)) in path.iter().enumerate() {
        let t = dir(i);
        side = (side - t * side.dot(t)).norm(); // parallel transport
        let reach = r * flat.min(1.0);
        if i == 0 {
            for k in 0..caps {
                let a = FRAC_PI_2 * (1.0 - k as f32 / caps as f32);
                ring(c - t * (reach * a.sin()), side, t, r * a.cos(), -a.sin());
            }
        }
        ring(c, side, t, r, 0.0);
        if i + 1 == path.len() {
            for k in 1..=caps {
                let a = FRAC_PI_2 * k as f32 / caps as f32;
                ring(c + t * (reach * a.sin()), side, t, r * a.cos(), a.sin());
            }
        }
    }
    let mut arc = 0.0;
    for (k, &(c, s, t, r, bend)) in rings.iter().enumerate() {
        if k > 0 {
            arc += (c - rings[k - 1].0).len();
        }
        let b = t.cross(s);
        for i in 0..=seg {
            let (sn, cs) = turn(i, seg);
            let out = (s * (cs * flat) + b * sn).norm();
            let n = (out * (1.0 - bend * bend).max(0.0).sqrt() + t * bend).norm();
            m.push(c + (s * cs + b * (sn * flat)) * r, n, [TAU * i as f32 / seg as f32 * r, arc]);
        }
    }
    let w = seg as u32 + 1;
    for k in 0..rings.len() as u32 - 1 {
        for i in 0..seg as u32 {
            let a = k * w + i;
            m.quad(a, a + 1, a + w + 1, a + w);
        }
    }
    m
}

/// Prism over a closed outline in the xz plane with holes in it, from y = 0
/// to `h`, all edges rounded by `r`, or by less where the outline is too narrow
/// for that. It is nowhere wider than its outline, and no hole is narrower.
pub fn extrude(outline: &[P2], holes: &[Vec<P2>], h: f32, r: f32) -> Mesh {
    pierced(outline, holes, h, r).0
}

/// The same, and which of its holes is none, if there is one, counted from 1:
/// it crosses the outline or another hole, or lies outside. 0 is an outline
/// that crosses or touches itself.
pub fn pierced(outline: &[P2], holes: &[Vec<P2>], h: f32, r: f32) -> (Mesh, Option<usize>) {
    let mut m = Mesh::default();
    let h = h.max(0.0);
    // Counter-clockwise seen from above (+y towards the eye, z down the page),
    // holes the other way round, so that every edge has the solid on its left.
    let wound = |o: &[P2], solid: bool| -> Vec<P2> {
        let mut o = distinct(o);
        if (area(&o) > 0.0) == solid {
            o.reverse();
        }
        o
    };
    let holes = holes.iter().map(|o| wound(o, false)).filter(|o| o.len() > 2);
    let loops: Vec<Vec<P2>> = [wound(outline, true)].into_iter().chain(holes).collect();
    if loops[0].len() < 3 {
        return (m, Some(0));
    }
    let r = room(&loops, r.min(h * 0.5).max(0.0));
    for o in &loops {
        wall(&mut m, o, h, r);
    }
    let mut rim: Vec<Vec<P2>> = loops.iter().map(|o| within(o, r)).collect();
    let filled = fill(&rim);
    let fault = filled.as_ref().err().copied();
    let (face, tris) = match filled {
        Ok(tris) => (rim.concat(), tris),
        // What crosses itself has no inside to speak of, but it can be cut up
        // corner by corner.
        Err(_) => {
            rim.iter_mut().for_each(|o| o.dedup());
            let face = joined(&rim);
            let tris = triangulate(&face).into_iter().map(|[a, b, c]| [a, c, b]).collect();
            (face, tris)
        }
    };
    for (y, up) in [(0.0, false), (h, true)] {
        let first = m.p.len() as u32;
        for p in &face {
            m.push(v3(p.0, y, p.1), if up { V3::Y } else { -V3::Y }, [p.0, p.1]);
        }
        m.tri.extend(tris.iter().map(|t| t.map(|i| i + first)).map(|[a, b, c]| if up { [a, c, b] } else { [a, b, c] }));
    }
    (m, fault)
}

/// An outline without the corners that stand where the next one does.
fn distinct(o: &[P2]) -> Vec<P2> {
    let apart = |i: &usize| {
        let (a, b) = (o[*i], o[(*i + 1) % o.len()]);
        (a.0 - b.0).hypot(a.1 - b.1) > 1e-7
    };
    (0..o.len()).filter(apart).map(|i| o[i]).collect()
}

/// The outline moved into the solid by `d`. Its sides stay parallel to what
/// they were; those that are too short for that vanish into the corner between
/// their neighbours. Point by point as before, and None if nothing is left.
fn inset(o: &[P2], d: f32) -> Option<Vec<P2>> {
    let n = o.len();
    let side = |i: usize| {
        let (a, b) = (o[i], o[(i + 1) % n]);
        let (x, z) = (b.0 - a.0, b.1 - a.1);
        let l = x.hypot(z);
        (l > 1e-7).then(|| Side { at: (a.0 + z / l * d, a.1 - x / l * d), way: (x / l, z / l) })
    };
    let sides: Vec<Option<Side>> = (0..n).map(side).collect();
    let mut left: Vec<usize> = (0..n).filter(|i| sides[*i].is_some()).collect();
    let line = |i: usize| sides[i].as_ref().expect("has a length");
    loop {
        let k = left.len();
        if k < 3 {
            return None;
        }
        let long = |j: &usize| {
            let (before, this, after) = (line(left[(*j + k - 1) % k]), line(left[*j]), line(left[(*j + 1) % k]));
            let (a, b) = (before.meets(this, d), this.meets(after, d));
            (b.0 - a.0) * this.way.0 + (b.1 - a.1) * this.way.1 > 0.0
        };
        let stay: Vec<usize> = (0..k).filter(long).map(|j| left[j]).collect();
        if stay.len() == k {
            break;
        }
        left = stay;
    }
    let corner = |i: usize| {
        // The sides next to it that are left.
        let next = left.partition_point(|&s| s < i);
        line(left[(next + left.len() - 1) % left.len()]).meets(line(left[next % left.len()]), d)
    };
    Some((0..n).map(corner).collect())
}

/// A side of an outline that has been moved: a point of it and its direction.
struct Side {
    at: P2,
    way: P2,
}

impl Side {
    /// The corner between it and the `next` one. One that points into the solid
    /// goes no farther ahead than twice the `d` that both have moved.
    fn meets(&self, next: &Side, d: f32) -> P2 {
        let (a, b) = (self.way, next.way);
        let turn = a.0 * b.1 - a.1 * b.0;
        let gap = (next.at.0 - self.at.0, next.at.1 - self.at.1);
        if turn.abs() < 1e-4 {
            // As good as one line.
            return next.at;
        }
        let k = (gap.0 * b.1 - gap.1 * b.0) / turn;
        let p = (self.at.0 + a.0 * k, self.at.1 + a.1 * k);
        // Where both sides began before they were moved.
        let from = (next.at.0 - b.1 * d, next.at.1 + b.0 * d);
        let (x, z) = (p.0 - from.0, p.1 - from.1);
        let far = x.hypot(z);
        let limit = if turn > 0.0 { 2.0 * d } else { f32::INFINITY };
        if far > limit { (from.0 + x * limit / far, from.1 + z * limit / far) } else { p }
    }
}

/// How far the outlines of a face can move into the solid, `r` at the most,
/// before they meet each other or themselves.
fn room(loops: &[Vec<P2>], r: f32) -> f32 {
    let fits = |d: f32| {
        let moved: Option<Vec<Vec<P2>>> = loops.iter().map(|o| inset(o, d)).collect();
        moved.is_some_and(|all| all.iter().zip(loops).all(|(m, o)| area(m) * area(o) > 0.0) && fill(&all).is_ok())
    };
    if r <= 0.0 || fits(r) {
        return r;
    }
    let (mut free, mut full) = (0.0, r);
    for _ in 0..10 {
        let d = (free + full) * 0.5;
        *(if fits(d) { &mut free } else { &mut full }) = d;
    }
    free * 0.95
}

/// The same where there is `room` for it.
fn within(o: &[P2], d: f32) -> Vec<P2> {
    if d > 0.0 { inset(o, d).unwrap_or_else(|| o.to_vec()) } else { o.to_vec() }
}

/// The side of a prism with rounded edges.
fn wall(m: &mut Mesh, o: &[P2], h: f32, r: f32) {
    let n = o.len();
    let looks = |i: usize| {
        let (a, b) = (o[i % n], o[(i + 1) % n]);
        let l = (b.0 - a.0).hypot(b.1 - a.1);
        ((a.1 - b.1) / l, (b.0 - a.0) / l)
    };
    let out: Vec<P2> = (0..n).map(looks).collect();
    // Where the outline hardly bends its sides look the same way at the corner
    // between them.
    let shared = |a: P2, b: P2| {
        let (x, z) = (a.0 + b.0, a.1 + b.1);
        (a.0 * b.0 + a.1 * b.1 >= CREASE.cos()).then(|| (x / x.hypot(z), z / x.hypot(z)))
    };
    // Every side stands between two columns, which are a corner of the outline
    // and where the surface looks there.
    let (mut columns, mut first) = (Vec::with_capacity(n + 1), Vec::with_capacity(n));
    for i in 0..n {
        let before = shared(out[(i + n - 1) % n], out[i]);
        if i == 0 || before.is_none() {
            columns.push((i, before.unwrap_or(out[i])));
        }
        first.push(columns.len() as u32 - 1);
        columns.push((i + 1, shared(out[i], out[(i + 1) % n]).unwrap_or(out[i])));
    }
    // Bottom edge from the inset underside out to the full outline; the top
    // edge is its mirror image.
    let steps: &[f32] = if r > 0.0 { &[0.0, 0.25, 0.5, 0.75, 1.0] } else { &[1.0] };
    let edge = steps.iter().map(|k| (FRAC_PI_2 * k).sin_cos()).map(|(s, c)| (r * (1.0 - c), within(o, r * (1.0 - s)), s, -c));
    let mut rings: Vec<(f32, Vec<P2>, f32, f32)> = edge.collect();
    rings.extend(rings.clone().into_iter().rev().map(|(y, o, side, up)| (h - y, o, side, -up)));
    let (base, row) = (m.p.len() as u32, columns.len() as u32);
    for (y, o, side, up) in &rings {
        let (mut arc, mut last) = (0.0, 0);
        for &(i, look) in &columns {
            let p = o[i % n];
            if i > last {
                arc += (p.0 - o[last].0).hypot(p.1 - o[last].1);
                last = i;
            }
            m.push(v3(p.0, *y, p.1), v3(look.0 * side, *up, look.1 * side), [arc, *y]);
        }
    }
    for (k, _) in rings.windows(2).enumerate().filter(|(_, w)| w[0].0 < w[1].0) {
        for i in &first {
            let a = base + k as u32 * row + i;
            m.quad(a, a + 1, a + row + 1, a + row);
        }
    }
}

/// A strip `t` thick and `width` wide: `path` is its course in the xy plane,
/// its width lies along z. Ends and edges are rounded. Surface coordinates run
/// along the course and across it, 0 on the middle line.
pub fn band(path: &[P2], width: f32, t: f32) -> Mesh {
    let n = path.len();
    let across = |i: usize| {
        let (a, b) = (path[i], path[i + 1]);
        let l = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
        ((a.1 - b.1) / l, (b.0 - a.0) / l)
    };
    // At a corner both strips keep their thickness.
    let left = |i: usize| {
        let (u, v) = (across(i.max(1) - 1), across(i.min(n - 2)));
        let k = 1.0 / (1.0 + u.0 * v.0 + u.1 * v.1).max(0.3);
        ((u.0 + v.0) * k, (u.1 + v.1) * k)
    };
    let side = |i: usize, s: f32| {
        let m = left(i);
        (path[i].0 + m.0 * s * t * 0.5, path[i].1 + m.1 * s * t * 0.5)
    };
    // Along one side, around the end, back along the other.
    let end = |i: usize, s: f32| {
        let m = left(i);
        (1..6).map(move |k| {
            let (sn, cs) = (PI * k as f32 / 6.0).sin_cos();
            let (a, b) = (cs * s * t * 0.5, sn * s * t * 0.5);
            (path[i].0 + m.0 * a + m.1 * b, path[i].1 + m.1 * a - m.0 * b)
        })
    };
    let mut outline: Vec<(f32, f32)> = (0..n).map(|i| side(i, 1.0)).collect();
    outline.extend(end(n - 1, 1.0));
    outline.extend((0..n).rev().map(|i| side(i, -1.0)));
    outline.extend(end(0, -1.0));
    let mut m = extrude(&outline, &[], width, t * 0.3);
    // The prism's outline lies in xz and its height along y: swap the two.
    m.transform(&Xf { x: V3::X, y: V3::Z, z: V3::Y, o: v3(0.0, 0.0, -width * 0.5) });
    for (uv, p) in m.uv.iter_mut().zip(&m.p) {
        uv[1] = p.z;
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::{closed, volume};

    fn normals_face_out(m: &Mesh) {
        for t in 0..m.tri.len() {
            let f = m.face_normal(t, 0.0);
            if f.len() > 1e-6 {
                for i in m.tri[t] {
                    assert!(f.norm().dot(m.n[i as usize]) > 0.0, "triangle {t}");
                }
            }
        }
    }

    #[test]
    fn closed_shapes_have_the_right_volume_and_orientation() {
        let cases = [
            ("sphere", sphere(2.0, 96), 4.0 / 3.0 * PI * 8.0),
            ("box", rounded_box(v3(2.0, 3.0, 4.0), 0.0, 1), 24.0),
            ("cylinder", lathe(&[(0.0, 0.0), (1.0, 0.0), (1.0, 2.0), (0.0, 2.0)], 96), 2.0 * PI),
            ("prism", extrude(&[(0.0, 0.0), (3.0, 0.0), (3.0, 1.0), (1.0, 1.0), (1.0, 3.0), (0.0, 3.0)], &[], 2.0, 0.0), 10.0),
            ("rounded prism", extrude(&[(0.0, 0.0), (0.0, 4.0), (4.0, 4.0), (4.0, 0.0)], &[], 2.0, 0.1), 32.0),
            (
                "plate with two holes",
                extrude(
                    &[(-3.0, -2.0), (3.0, -2.0), (3.0, 2.0), (-3.0, 2.0)],
                    &[vec![(-2.0, -1.0), (-1.0, -1.0), (-1.0, 1.0), (-2.0, 1.0)], vec![(1.0, -1.0), (1.0, 1.0), (2.0, 1.0), (2.0, -1.0)]],
                    0.5,
                    0.0,
                ),
                10.0,
            ),
            ("band", band(&[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0)], 3.0, 0.1), 15.0 * 3.0 * 0.1),
            ("strap", tube(&[(V3::ZERO, 0.5), (v3(0.0, 40.0, 0.0), 0.5)], 0.3, 64), PI * 0.25 * 0.3 * 40.2),
            ("tube", tube(&[(V3::ZERO, 0.5), (v3(0.0, 4.0, 0.0), 0.5)], 1.0, 64), PI * 0.25 * 4.0 + 4.0 / 3.0 * PI * 0.125),
        ];
        for (name, m, want) in cases {
            let v = volume(&m);
            assert!((v - want).abs() < want * 0.02, "{name}: {v} vs {want}");
            normals_face_out(&m);
        }
        let b = rounded_box(v3(2.0, 3.0, 4.0), 0.3, 4);
        normals_face_out(&b);
        assert!((b.bounds().size() - v3(2.0, 3.0, 4.0)).len() < 1e-4);
    }

    /// Points of a circle.
    fn round(r: f32, n: usize) -> Vec<P2> {
        (0..n).map(|i| turn(i, n)).map(|(s, c)| (r * c, r * s)).collect()
    }

    #[test]
    fn a_rounded_edge_takes_off_and_adds_nothing() {
        let square = [(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0)];
        for o in [square.to_vec(), square.iter().rev().copied().collect()] {
            let m = extrude(&o, &[round(2.0, 48)], 20.0, 3.0);
            assert!((m.bounds().size() - v3(20.0, 20.0, 20.0)).len() < 1e-3, "{:?}", m.bounds());
            // The faces are smaller by the rounding, the hole is wider there.
            let top = || m.p.iter().filter(|p| p.y > 19.999);
            assert!(top().all(|p| p.x.abs().max(p.z.abs()) < 7.001), "the rim goes outwards");
            assert!(m.p.iter().all(|p| p.x.hypot(p.z) > 1.99), "the hole is narrower than asked");
            assert!(top().all(|p| p.x.hypot(p.z) > 4.98), "its edge is not rounded");
            normals_face_out(&m);
        }
    }

    #[test]
    fn a_plate_has_as_many_holes_as_it_is_given() {
        let (plate, hole) = ([(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)], round(0.3, 24));
        let at = |k: usize, d: f32| hole.iter().map(|p| (p.0 + d * ((k % 20) as f32 + 0.5), p.1 + d * ((k / 20) as f32 + 0.5))).collect::<Vec<P2>>();
        let holes: Vec<Vec<P2>> = (0..400).map(|k| at(k, 1.0)).collect();
        let less = area(&hole).abs() * 0.5;
        for r in [0.0, 0.04] {
            let (m, fault) = pierced(&plate, &holes, 2.0, r);
            assert!(fault.is_none() && closed(&m));
            let want = 2.0 * (400.0 - 400.0 * less) - r * r * (1.0 - PI / 4.0) * 2.0 * (80.0 + 400.0 * TAU * 0.3);
            assert!((volume(&m) / want - 1.0).abs() < 1e-3, "{} of {want}", volume(&m));
            // Flat is flat up to the edge, and the walls stand upright.
            assert!(m.p.iter().zip(&m.n).filter(|(p, _)| p.y == 2.0).all(|(_, n)| n.y == 1.0 || r == 0.0 && n.y.abs() < 1e-6));
            normals_face_out(&m);
        }
        // The one that lies over its neighbour is told.
        let near = |k: usize| if k == 7 { hole.iter().map(|p| (p.0 + 7.0, p.1 + 0.5)).collect() } else { at(k, 1.0) };
        assert!(matches!(pierced(&plate, &(0..400).map(near).collect::<Vec<_>>(), 2.0, 0.0).1, Some(7 | 8)));
    }

    /// What is rounded by more than it has room for keeps its outline and does
    /// not turn inside out.
    #[test]
    fn a_narrow_shape_is_rounded_by_as_much_as_it_can_bear() {
        let stroke = [(0.0, 0.0), (10.0, 0.0), (10.0, 1.0), (1.0, 1.0), (1.0, 8.0), (0.0, 8.0)];
        let star: Vec<P2> = (0..10).map(|i| (turn(i, 10), if i % 2 == 0 { 5.0 } else { 2.0 })).map(|((s, c), r)| (r * c, r * s)).collect();
        // A corner in many short sides, as a curve has.
        let mut plate = vec![(0.0, 0.0), (8.0, 0.0), (8.0, 6.0)];
        plate.extend((0..=12).map(|i| turn(i, 48)).map(|(s, c)| (0.3 - 0.3 * s, 5.7 + 0.3 * c)));
        for (name, o) in [("stroke", stroke.to_vec()), ("star", star), ("plate", plate), ("disc", round(2.0, 64))] {
            let sharp = extrude(&o, &[], 4.0, 0.0);
            let m = extrude(&o, &[], 4.0, 2.0);
            let (b, s) = (m.bounds().size(), sharp.bounds().size());
            assert!((b - s).len() < 0.02 * s.len(), "{name}: {b:?} for {s:?}");
            let share = volume(&m) / volume(&sharp);
            assert!((0.5..0.995).contains(&share), "{name} keeps {share} of itself");
        }
    }
}
