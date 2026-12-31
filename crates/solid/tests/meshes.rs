//! Meshes as bodies: what they look like afterwards.

use em_base::{v3, V3};
use em_geo::Mesh;
use em_solid::Stock;
use std::ops::Range;

/// A box from corner to corner, every side of it with coordinates that run along it.
fn block(low: V3, high: V3) -> Mesh {
    let mut m = Mesh::default();
    for axis in 0..3 {
        for end in [low, high] {
            let out = if end == high { 1.0 } else { -1.0 };
            let mut n = V3::ZERO;
            n[axis] = out;
            let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
            let corners = [(low, low), (high, low), (high, high), (low, high)].map(|(a, b)| {
                let mut p = end;
                (p[i], p[j]) = (a[i], b[j]);
                m.push(p, n, [0.5 * p[i] + 3.0, p[j] - p[i]])
            });
            let [a, b, c, d] = if out > 0.0 { corners } else { [corners[0], corners[3], corners[2], corners[1]] };
            m.tri.extend([[a, b, c], [a, c, d]]);
        }
    }
    m
}

/// Two in one mesh, and the triangles of each.
fn two(a: Mesh, b: &Mesh) -> (Mesh, [Range<usize>; 2]) {
    let mut all = a;
    let end = all.tri.len();
    all.append(b);
    let both = [0..end, end..all.tri.len()];
    (all, both)
}

fn volume(m: &Mesh) -> f32 {
    m.tri.iter().map(|t| t.map(|i| m.p[i as usize])).map(|[a, b, c]| a.dot(b.cross(c)) / 6.0).sum()
}

#[test]
fn normals_and_coordinates_go_on_over_what_is_left() {
    let (m, [body, tool]) = two(block(v3(-2.0, 0.0, -2.0), v3(2.0, 1.0, 2.0)), &block(v3(-1.0, 0.5, -1.0), v3(1.0, 1.0, 1.0)));
    let stock = Stock::new(&m, |_| true);
    let (cut, of) = stock.mesh(&stock.solid(body.clone()).unwrap().cut(&stock.solid(tool).unwrap()).unwrap()).unwrap();
    assert!((volume(&cut) - 14.0).abs() < 1e-5);
    let mut walls = 0;
    for (t, from) in cut.tri.iter().zip(&of) {
        let [a, b, c] = t.map(|i| cut.p[i as usize]);
        let out = (b - a).cross(c - a).norm();
        let axis = (0..3).find(|k| out[*k].abs() > 0.5).unwrap();
        for i in t.map(|i| i as usize) {
            // Also those of the tool look out of what is left.
            assert!((cut.n[i] - out).len() < 1e-5, "{:?} and not {out:?}", cut.n[i]);
            let (p, q) = (cut.p[i][(axis + 1) % 3], cut.p[i][(axis + 2) % 3]);
            let [u, v] = cut.uv[i];
            assert!((u - 0.5 * p - 3.0).abs() + (v - q + p).abs() < 1e-5);
        }
        walls += !body.contains(&(*from as usize)) as usize;
    }
    assert_eq!(walls, 10);
}

#[test]
fn heights_that_were_meant_to_be_one_are() {
    // Seven tenths, worked out in two ways.
    let (a, b) = (0.7f32, 0.1f32 * 3.0 + 0.4);
    assert!(a != b);
    let (m, [body, tool]) = two(block(V3::ZERO, v3(2.0, a, 9.0)), &block(v3(0.5, 0.2, 1.0), v3(1.5, b, 2.0)));
    let stock = Stock::new(&m, |_| true);
    let solid = |r: &Range<usize>| stock.solid(r.clone()).unwrap();
    // Nothing stands out of the top, and no film stays over the hole.
    let joined = stock.mesh(&solid(&body).join(&solid(&tool)).unwrap()).unwrap().0;
    let top = joined.bounds().hi.y;
    assert!((top - a).abs() < 1e-6 && joined.p.iter().all(|p| p.y == top || p.y == 0.0), "{:?}", joined.p);
    let cut = stock.mesh(&solid(&body).cut(&solid(&tool)).unwrap()).unwrap().0;
    assert!((volume(&cut) - 12.1).abs() < 1e-4, "{}", volume(&cut));
}

#[test]
fn a_mesh_with_a_gap_is_no_body() {
    let mut m = block(V3::ZERO, v3(1.0, 1.0, 1.0));
    m.tri.pop();
    let stock = Stock::new(&m, |_| true);
    assert!(stock.solid(0..m.tri.len()).is_err());
}
