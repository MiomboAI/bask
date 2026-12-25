//! Mesh generators. All sizes are centimetres; objects stand on y = 0 and are
//! centred in x and z unless stated otherwise.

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
/// to `h`, all edges rounded by `r`.
pub fn extrude(outline: &[P2], holes: &[Vec<P2>], h: f32, r: f32) -> Mesh {
    let mut m = Mesh::default();
    if outline.len() < 3 {
        return m;
    }
    // Counter-clockwise seen from above (+y towards the eye, z down the page),
    // holes the other way round, so that every edge has the solid on its left.
    let wound = |o: &[P2], solid: bool| -> Vec<P2> {
        if (area(o) > 0.0) == solid { o.iter().rev().copied().collect() } else { o.to_vec() }
    };
    let loops: Vec<Vec<P2>> = [wound(outline, true)].into_iter().chain(holes.iter().map(|o| wound(o, false))).collect();
    let r = r.clamp(0.0, h * 0.5);
    for o in &loops {
        wall(&mut m, o, h, r);
    }
    let rim: Vec<Vec<P2>> = loops.iter().map(|o| inset(o, r)).collect();
    let face = joined(&rim);
    let tris = triangulate(&face);
    for (y, up) in [(0.0, false), (h, true)] {
        let first = m.p.len() as u32;
        for p in &face {
            m.push(v3(p.0, y, p.1), if up { V3::Y } else { -V3::Y }, [p.0, p.1]);
        }
        m.tri.extend(tris.iter().map(|t| t.map(|i| i + first)).map(|[a, b, c]| if up { [a, b, c] } else { [a, c, b] }));
    }
    m.smooth(CREASE);
    m
}

/// The outline moved inwards by `d`, keeping its corners.
fn inset(o: &[P2], d: f32) -> Vec<P2> {
    let n = o.len();
    let outward = |a: P2, b: P2| {
        let (x, z) = (b.0 - a.0, b.1 - a.1);
        let l = x.hypot(z).max(1e-9);
        (z / l, -x / l)
    };
    (0..n)
        .map(|i| {
            let (a, p, b) = (o[(i + n - 1) % n], o[i], o[(i + 1) % n]);
            let (u, v) = (outward(a, p), outward(p, b));
            let k = d / (1.0 + u.0 * v.0 + u.1 * v.1).max(0.3);
            (p.0 - (u.0 + v.0) * k, p.1 - (u.1 + v.1) * k)
        })
        .collect()
}

/// The side of a prism with rounded edges.
fn wall(m: &mut Mesh, o: &[P2], h: f32, r: f32) {
    let n = o.len();
    let steps = if r > 0.0 { 4 } else { 0 };
    // Bottom edge from the inset underside out to the full outline; the top
    // edge is its mirror image.
    let edge: Vec<(f32, Vec<P2>)> = (0..=steps)
        .map(|k| {
            let a = FRAC_PI_2 * k as f32 / steps.max(1) as f32;
            (r * (1.0 - a.cos()), inset(o, r * (1.0 - a.sin())))
        })
        .collect();
    let mut all = edge.clone();
    all.extend(edge.into_iter().rev().map(|(y, o)| (h - y, o)));
    let first = m.p.len() as u32;
    let row = n as u32 + 1;
    for (y, o) in &all {
        let mut arc = 0.0;
        for i in 0..=n {
            let p = o[i % n];
            if i > 0 {
                let q = o[i - 1];
                arc += (p.0 - q.0).hypot(p.1 - q.1);
            }
            m.push(v3(p.0, *y, p.1), V3::Y, [arc, *y]);
        }
    }
    for k in 0..all.len() as u32 - 1 {
        for i in 0..n as u32 {
            let a = first + k * row + i;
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

    /// Signed volume; positive when faces point outwards.
    fn volume(m: &Mesh) -> f32 {
        m.tri
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| m.p[i as usize]);
                a.dot(b.cross(c)) / 6.0
            })
            .sum()
    }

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
}
