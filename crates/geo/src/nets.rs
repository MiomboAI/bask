//! Meshes from implicit functions (surface nets with sharp edges).

use crate::mesh::Mesh;
use crate::relief::meet;
use em_base::{par, v3, Aabb, V3};
use std::array::from_fn;

/// Most functions one body can be made of, its bounds included.
pub const PARTS: usize = 8;

/// A grid cell the surface passes through, with its one vertex.
struct Cell {
    at: usize,
    p: V3,
    /// Functions that bound the body here, one bit each.
    parts: u8,
}

/// A vertex moved into place: up to three functions meet there, each with
/// its own normal.
type Corner = (V3, [V3; 3]);

/// The body inside `b` where all functions are negative. `f` evaluates them
/// at many points, one list per function. Vertices are moved onto the exact
/// surface and onto the edges where functions meet, so `res` sets the
/// smallest feature, not the smoothness. The bounds cut the body off cleanly.
/// Slots tell which function made each face; faces on the bounds count as the
/// first function's.
pub fn surface(b: Aabb, res: f32, f: &(impl Fn(&[V3]) -> Vec<Vec<f32>> + Sync)) -> Mesh {
    let s = b.size();
    // One spare cell all around lets the bounds be a surface like any other.
    let n = [s.x, s.y, s.z].map(|l| ((l / res).ceil() as usize).clamp(2, 1024) + 2);
    let h = v3(s.x / (n[0] - 2) as f32, s.y / (n[1] - 2) as f32, s.z / (n[2] - 2) as f32);
    let origin = b.lo - h;
    let (c, half) = (b.center(), s * 0.5);
    let field = |p: &[V3]| -> Vec<Vec<f32>> {
        let mut v = f(p);
        v.truncate(PARTS - 1);
        v.push(p.iter().map(|&p| ((p - c).map(f32::abs) - half).max_comp()).collect());
        v
    };
    let (px, py) = (n[0] + 1, n[1] + 1);
    let slices = par::map(n[2] + 1, |k| {
        let place = |i: usize| origin + v3((i % px) as f32, (i / px) as f32, k as f32) * h;
        field(&(0..px * py).map(place).collect::<Vec<_>>())
    });
    let count = slices[0].len();
    let bounds = count - 1;
    let inside = |i: usize, k: usize| slices[k].iter().all(|part| part[i] < 0.0);
    // Going from an inner to an outer grid point: which function is crossed
    // first, and where.
    let crossing = |(i, k): (usize, usize), (i2, k2): (usize, usize)| -> (usize, f32) {
        let mut first = (bounds, f32::INFINITY);
        for q in 0..count {
            let (a, b) = (slices[k][q][i], slices[k2][q][i2]);
            if b >= 0.0 && a / (a - b) < first.1 {
                first = (q, a / (a - b));
            }
        }
        first
    };

    let layers: Vec<(Vec<Cell>, Vec<Corner>)> = par::map(n[2], |k| {
        let mut cells = vec![];
        for j in 0..n[1] {
            for i in 0..n[0] {
                let at = |q: usize| (((j + (q >> 1 & 1)) * px + i + (q & 1)), k + (q >> 2));
                let c: [bool; 8] = from_fn(|q| inside(at(q).0, at(q).1));
                if c == [c[0]; 8] {
                    continue;
                }
                let unit = |q: usize| v3((q & 1) as f32, (q >> 1 & 1) as f32, (q >> 2) as f32);
                let (mut sum, mut m, mut parts) = (V3::ZERO, 0.0, 0u8);
                for a in 0..8usize {
                    for bit in [1usize, 2, 4] {
                        let e = a | bit;
                        if a & bit == 0 && c[a] != c[e] {
                            let (from, to) = if c[a] { (a, e) } else { (e, a) };
                            let (q, t) = crossing(at(from), at(to));
                            sum += unit(from).mix(unit(to), t);
                            m += 1.0;
                            parts |= 1 << q;
                        }
                    }
                }
                while parts.count_ones() > 3 {
                    parts &= parts - 1;
                }
                let p = origin + (v3(i as f32, j as f32, k as f32) + sum / m) * h;
                cells.push(Cell { at: j * n[0] + i, p, parts });
            }
        }
        let corners = settle(&cells, h.x.min(h.y).min(h.z), &field);
        (cells, corners)
    });

    let mut m = Mesh::default();
    // First vertex and functions of each cell, for the layers before and
    // after the grid plane being worked on.
    const NONE: (u32, u8) = (u32::MAX, 0);
    let mut near = [vec![NONE; n[0] * n[1]], vec![NONE; n[0] * n[1]]];
    for k in 0..=n[2] {
        near.swap(0, 1);
        near[1].fill(NONE);
        if let Some((cells, corners)) = layers.get(k) {
            for (cell, (p, normals)) in cells.iter().zip(corners) {
                near[1][cell.at] = (m.p.len() as u32, cell.parts);
                for normal in normals.iter().take(cell.parts.count_ones() as usize) {
                    m.push(*p, *normal, [p.x, p.z]);
                }
            }
        }
        for j in 0..=n[1] {
            for i in 0..=n[0] {
                let here = (j * px + i, k);
                let a = inside(here.0, k);
                // One quad around every grid edge the surface crosses.
                let mut face = |there: (usize, usize), cells: [(usize, usize, usize); 4]| {
                    if a == inside(there.0, there.1) {
                        return;
                    }
                    let (q, _) = if a { crossing(here, there) } else { crossing(there, here) };
                    let v = cells.map(|(i, j, side)| {
                        let (first, parts) = near[side][j * n[0] + i];
                        first + (parts & ((1u8 << q) - 1)).count_ones().min(parts.count_ones() - 1)
                    });
                    if a {
                        m.quad(v[0], v[1], v[2], v[3]);
                    } else {
                        m.quad(v[0], v[3], v[2], v[1]);
                    }
                    m.slot.extend([if q == bounds { 0 } else { q as u8 }; 2]);
                };
                if i < n[0] && j > 0 && k > 0 && j < n[1] && k < n[2] {
                    face((here.0 + 1, k), [(i, j - 1, 0), (i, j, 0), (i, j, 1), (i, j - 1, 1)]);
                }
                if j < n[1] && i > 0 && k > 0 && i < n[0] && k < n[2] {
                    face((here.0 + px, k), [(i - 1, j, 0), (i - 1, j, 1), (i, j, 1), (i, j, 0)]);
                }
                if k < n[2] && i > 0 && j > 0 && i < n[0] && j < n[1] {
                    face((here.0, k + 1), [(i - 1, j - 1, 1), (i, j - 1, 1), (i, j, 1), (i - 1, j, 1)]);
                }
            }
        }
    }
    if m.slot.iter().all(|&s| s == 0) {
        m.slot.clear();
    }
    m
}

/// Newton steps that put each vertex on every function that bounds its cell;
/// the gradients double as normals.
fn settle(cells: &[Cell], h: f32, field: &impl Fn(&[V3]) -> Vec<Vec<f32>>) -> Vec<Corner> {
    let e = h * 0.25;
    let mut out: Vec<Corner> = cells.iter().map(|c| (c.p, [V3::Y; 3])).collect();
    for step in 0..4 {
        let mut q = Vec::with_capacity(out.len() * 7);
        for &(x, _) in &out {
            q.extend([x, x + V3::X * e, x - V3::X * e, x + V3::Y * e, x - V3::Y * e, x + V3::Z * e, x - V3::Z * e]);
        }
        let v = field(&q);
        for (i, (x, normals)) in out.iter_mut().enumerate() {
            let slope = |part: usize| {
                let w = &v[part][i * 7..][..7];
                (w[0], v3(w[1] - w[2], w[3] - w[4], w[5] - w[6]) / (2.0 * e))
            };
            let bounding = (0..v.len()).filter(|part| cells[i].parts >> part & 1 == 1);
            if step == 3 {
                bounding.zip(normals).for_each(|(part, n)| *n = slope(part).1.norm());
                continue;
            }
            // Another function may cut in where no grid edge showed it.
            let over = (0..v.len()).filter(|&part| cells[i].parts >> part & 1 == 0 && v[part][i * 7] > 0.0);
            let planes = bounding.chain(over).map(|part| {
                let (value, g) = slope(part);
                let l = g.len().max(1e-6);
                (g / l, -value / l)
            });
            let shift = meet(planes);
            *x += if shift.len() > h { shift.norm() * h } else { shift };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ball(p: &[V3]) -> Vec<f32> {
        p.iter().map(|p| p.len() - 1.0).collect()
    }

    fn volume(m: &Mesh) -> f32 {
        let one = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|i| m.p[i as usize]);
            a.dot(b.cross(c)) / 6.0
        };
        m.tri.iter().map(one).sum()
    }

    #[test]
    fn implicit_sphere_is_exact_and_faces_out() {
        let b = Aabb::new(V3::splat(-1.3), V3::splat(1.3));
        let m = surface(b, 0.1, &|p: &[V3]| vec![ball(p)]);
        assert!(m.tri.len() > 1000);
        for (p, n) in m.p.iter().zip(&m.n) {
            assert!((p.len() - 1.0).abs() < 1e-3 && n.dot(p.norm()) > 0.999);
        }
        for t in 0..m.tri.len() {
            assert!(m.face_normal(t, 0.0).dot(m.p[m.tri[t][0] as usize]) > 0.0);
        }
    }

    #[test]
    fn cuts_are_flat_with_a_sharp_edge_and_their_own_slot() {
        let b = Aabb::new(V3::splat(-1.3), V3::splat(1.3));
        let m = surface(b, 0.1, &|p: &[V3]| vec![ball(p), p.iter().map(|p| p.y - 0.3).collect()]);
        for (t, tri) in m.tri.iter().enumerate() {
            for p in tri.map(|i| m.p[i as usize]) {
                match m.slot_of(t) {
                    0 => assert!((p.len() - 1.0).abs() < 2e-3 && p.y < 0.301),
                    _ => assert!((p.y - 0.3).abs() < 1e-3 && p.len() < 1.002),
                }
            }
        }
        // Volume of a ball below a plane 0.3 above its centre.
        let cap = std::f32::consts::PI * 0.49 * (3.0 - 0.7) / 3.0;
        let want = 4.0 / 3.0 * std::f32::consts::PI - cap;
        assert!((volume(&m) - want).abs() < 0.02 * want, "{} vs {want}", volume(&m));
    }

    #[test]
    fn bounds_close_a_body_that_reaches_them() {
        let b = Aabb::new(v3(-1.3, 0.0, -1.3), V3::splat(1.3));
        let m = surface(b, 0.1, &|p: &[V3]| vec![ball(p)]);
        let want = 2.0 / 3.0 * std::f32::consts::PI;
        assert!((volume(&m) - want).abs() < 0.02 * want, "{} vs {want}", volume(&m));
        assert!(m.slot.is_empty());
    }
}
