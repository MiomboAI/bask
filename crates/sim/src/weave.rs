//! A simulated sheet as a piece of cloth to look at: a smooth surface through
//! its points, with a thickness and a hem.

use crate::grid::spline;
use crate::sheet::Sheet;
use crate::Grid;
use em_base::{par, V3};
use em_geo::Mesh;

/// How a cloth is made up.
#[derive(Copy, Clone, Debug)]
pub struct Make {
    /// Thickness in cm; 0 for a single surface that light passes through.
    pub thick: f32,
    /// Width of the border that is folded over twice and sewn.
    pub hem: f32,
    /// Greatest distance between the points of the mesh.
    pub fine: f32,
}

impl Make {
    /// The usual way to make up a sheet of a fabric so `thick`.
    pub fn of(sheet: &Sheet, thick: f32) -> Make {
        Make { thick, hem: (1.2f32).min(8.0 * sheet.h), fine: 0.55 * sheet.h }
    }
}

/// Room left between a cloth and what it lies on, in steps of the net that
/// this is known on: sharp corners stick out of it a little.
const GAP: f32 = 0.15;
/// Layers in a hem, less the wear and the iron.
const HEMMED: f32 = 2.2;

/// The cloth from the moment its points are at `open` until they are at
/// `close`, kept off `ground` between its points as well.
pub fn cloth(sheet: &Sheet, open: &[V3], close: &[V3], make: &Make, ground: Option<&Grid>) -> Mesh {
    let split = (sheet.h / make.fine).ceil().max(1.0) as usize;
    let [across, down] = sheet.n.map(|n| (n - 1) * split + 1);
    let surface = |p: &[V3]| {
        let mut p = refine(p, sheet.n, split);
        if let Some(g) = ground {
            let off = 0.5 * make.thick + GAP * g.h;
            par::chunks_mut(&mut p, across, |_, row| {
                for p in row {
                    let (d, n) = g.sample(*p);
                    if d < off {
                        *p += n.norm() * (off - d);
                    }
                }
            });
        }
        p
    };
    let still = open.as_ptr() == close.as_ptr() || open == close;
    let (from, to) = (surface(open), if still { vec![] } else { surface(close) });
    let step = sheet.h / split as f32;
    let hem = |k: usize| {
        let (i, j) = (k % across, k / across);
        let edge = i.min(across - 1 - i).min(j).min(down - 1 - j) as f32 * step;
        // The stitches pull its inner side down.
        let t = ((make.hem - edge) / step.min(0.5 * make.hem).max(1e-3)).clamp(0.0, 1.0);
        make.thick * (1.0 + (HEMMED - 1.0) * t * t * (3.0 - 2.0 * t))
    };
    // Outer side, then inner side, then the rounded edge between them.
    let sides: &[f32] = if make.thick > 0.0 { &[0.5, -0.5] } else { &[0.0] };
    let rim: Vec<usize> = (0..across)
        .chain((1..down).map(|j| j * across + across - 1))
        .chain((0..across - 1).rev().map(|i| (down - 1) * across + i))
        .chain((1..down - 1).rev().map(|j| j * across))
        .collect();
    let mut m = Mesh::default();
    let place = |p: &[V3]| {
        let n = normals(p, across, down);
        let mut out: Vec<V3> = vec![];
        for s in sides {
            out.extend(p.iter().zip(&n).enumerate().map(|(k, (p, n))| *p + *n * (s * hem(k))));
        }
        if make.thick > 0.0 {
            out.extend(rim.iter().map(|&k| p[k] + outward(p, k, across, down) * (0.5 * hem(k))));
        }
        (out, n)
    };
    let (p, n) = place(&from);
    if !still {
        m.motion = place(&to).0.iter().zip(&p).map(|(b, a)| *b - *a).collect();
    }
    m.p = p;
    let uv = |k: usize| [(k % across) as f32 * step, (k / across) as f32 * step];
    for s in sides {
        m.n.extend(n.iter().map(|n| if *s < 0.0 { -*n } else { *n }));
        m.uv.extend((0..n.len()).map(uv));
    }
    for j in 0..down - 1 {
        for i in 0..across - 1 {
            let k = (j * across + i) as u32;
            let (r, b) = (k + 1, k + across as u32);
            m.quad(k, b, b + 1, r);
        }
    }
    if make.thick > 0.0 {
        let count = n.len() as u32;
        let inner: Vec<[u32; 3]> = m.tri.iter().map(|t| [t[0] + count, t[2] + count, t[1] + count]).collect();
        m.tri.extend(inner);
        m.n.extend(rim.iter().map(|&k| outward(&from, k, across, down)));
        m.uv.extend(rim.iter().map(|&k| uv(k)));
        let around = rim.len() as u32;
        for e in 0..around {
            let f = (e + 1) % around;
            let (a, b) = (rim[e as usize] as u32, rim[f as usize] as u32);
            m.quad(a, b, 2 * count + f, 2 * count + e);
            m.quad(2 * count + e, 2 * count + f, b + count, a + count);
        }
    }
    m
}

/// `split` times as many points along both ways, on the smooth surface that
/// follows the given ones and ends where they end.
fn refine(p: &[V3], n: [usize; 2], split: usize) -> Vec<V3> {
    let [across, down] = n;
    // Along one line, given by a function of the point's number.
    let line = |at: &dyn Fn(usize) -> V3, n: usize, k: usize| {
        let (i, w) = ((k / split).min(n - 2), spline((k - (k / split).min(n - 2) * split) as f32 / split as f32));
        let get = |i: isize| match i {
            -1 => at(0) * 2.0 - at(1),
            i if i as usize == n => at(n - 1) * 2.0 - at(n - 2),
            i => at(i as usize),
        };
        (0..4).fold(V3::ZERO, |s, q| s + get(i as isize + q as isize - 1) * w[q].0)
    };
    let wide = (across - 1) * split + 1;
    let rows: Vec<V3> = (0..down * wide).map(|k| line(&|i| p[k / wide * across + i], across, k % wide)).collect();
    let tall = (down - 1) * split + 1;
    let mut out = vec![V3::ZERO; wide * tall];
    par::chunks_mut(&mut out, wide, |j, row| {
        for (i, o) in row.iter_mut().enumerate() {
            *o = line(&|k| rows[k * wide + i], down, j);
        }
    });
    out
}

/// Steps along both ways at a point, one-sided at the border.
fn slopes(p: &[V3], k: usize, across: usize, down: usize) -> (V3, V3) {
    let (i, j) = (k % across, k / across);
    let u = p[k + (i + 1 < across) as usize] - p[k - (i > 0) as usize];
    let v = p[k + across * (j + 1 < down) as usize] - p[k - across * (j > 0) as usize];
    (u, v)
}

fn normals(p: &[V3], across: usize, down: usize) -> Vec<V3> {
    let one = |k: usize| {
        let (u, v) = slopes(p, k, across, down);
        v.cross(u).norm()
    };
    (0..p.len()).map(one).collect()
}

/// The way off the cloth from a point of its border.
fn outward(p: &[V3], k: usize, across: usize, down: usize) -> V3 {
    let (u, v) = slopes(p, k, across, down);
    let (i, j) = (k % across, k / across);
    let side = |at: usize, n: usize| (at + 1 == n) as i32 as f32 - (at == 0) as i32 as f32;
    (u.norm() * side(i, across) + v.norm() * side(j, down)).norm()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::Fabric;
    use em_base::v3;

    #[test]
    fn a_wavy_sheet_becomes_a_closed_body_as_thick_as_asked() {
        let n = [16, 32];
        let start: Vec<V3> = (0..n[0] * n[1])
            .map(|k| ((k % n[0]) as f32, (k / n[0]) as f32))
            .map(|(x, z)| v3(x, 0.4 * (x * 0.5).sin(), z))
            .collect();
        let sheet = Sheet { start, ..Sheet::flat(Fabric { weight: 0.02, stiff: 50.0 }, n, 1.0) };
        let make = Make { thick: 0.1, hem: 0.0, fine: 0.5 };
        let m = cloth(&sheet, &sheet.start, &sheet.start, &make, None);
        assert!(m.uv.len() == m.p.len() && m.n.len() == m.p.len() && m.motion.is_empty());
        // Every edge belongs to two triangles that run along it both ways.
        let mut edges = std::collections::HashMap::new();
        for t in &m.tri {
            for k in 0..3 {
                *edges.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
            }
        }
        assert!(edges.iter().all(|((a, b), n)| *n == 1 && edges.contains_key(&(*b, *a))));
        let volume: f32 = m.tri.iter().map(|t| t.map(|i| m.p[i as usize])).map(|[a, b, c]| a.dot(b.cross(c)) / 6.0).sum();
        let area = 31.0 * (0..1000).map(|i| (1.0 + (0.2 * (i as f32 * 0.0075).cos()).powi(2)).sqrt()).sum::<f32>() * 0.015;
        assert!((volume / (area * 0.1) - 1.0).abs() < 0.03, "{volume} for {area} cm^2");
        // Faces and shading agree on what is outside.
        assert!(m.tri.iter().enumerate().all(|(t, i)| m.face_normal(t, 0.0).dot(m.n[i[0] as usize]) > -0.3));
    }
}
