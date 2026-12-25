//! Operations on 2D outlines used by lathes, extrusions and tubes.

use em_base::V3;

pub type P2 = (f32, f32);

fn sub(a: P2, b: P2) -> P2 {
    (a.0 - b.0, a.1 - b.1)
}
fn len(a: P2) -> f32 {
    a.0.hypot(a.1)
}
fn norm(a: P2) -> P2 {
    let l = len(a).max(1e-12);
    (a.0 / l, a.1 / l)
}

/// Centripetal Catmull-Rom curve through `pts`, `per` segments per span.
/// Works on any fixed number of coordinates.
pub fn spline<const D: usize>(pts: &[[f32; D]], per: usize) -> Vec<[f32; D]> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let dist = |a: &[f32; D], b: &[f32; D]| (0..D).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt().sqrt().max(1e-6);
    let lerp = |a: &[f32; D], b: &[f32; D], t: f32| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
    let n = pts.len();
    let get = |i: isize| -> [f32; D] {
        if i < 0 {
            lerp(&pts[1], &pts[0], 2.0) // reflect the end point
        } else if i as usize >= n {
            lerp(&pts[n - 2], &pts[n - 1], 2.0)
        } else {
            pts[i as usize]
        }
    };
    let mut out = vec![];
    for i in 0..n as isize - 1 {
        let (a, b, c, d) = (get(i - 1), get(i), get(i + 1), get(i + 2));
        let t1 = dist(&a, &b);
        let t2 = t1 + dist(&b, &c);
        let t3 = t2 + dist(&c, &d);
        for s in 0..per {
            let t = t1 + (t2 - t1) * s as f32 / per as f32;
            let a1: [f32; D] = lerp(&a, &b, t / t1);
            let a2: [f32; D] = lerp(&b, &c, (t - t1) / (t2 - t1));
            let a3: [f32; D] = lerp(&c, &d, (t - t2) / (t3 - t2));
            let b1: [f32; D] = lerp(&a1, &a2, t / t2);
            let b2: [f32; D] = lerp(&a2, &a3, (t - t1) / (t3 - t1));
            out.push(lerp(&b1, &b2, (t - t1) / (t2 - t1)));
        }
    }
    out.push(pts[n - 1]);
    out
}

/// Replace corners by arcs of radius up to `r`.
pub fn fillet(pts: &[P2], r: f32, closed: bool) -> Vec<P2> {
    let n = pts.len();
    if r <= 0.0 || n < 3 {
        return pts.to_vec();
    }
    let mut out = vec![];
    for i in 0..n {
        if !closed && (i == 0 || i == n - 1) {
            out.push(pts[i]);
            continue;
        }
        let (a, p, b) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let (u, v) = (sub(a, p), sub(b, p));
        let (lu, lv) = (len(u), len(v));
        let (u, v) = (norm(u), norm(v));
        let cos = (u.0 * v.0 + u.1 * v.1).clamp(-1.0, 1.0);
        let half = cos.acos() * 0.5;
        if half > 1.5 || lu < 1e-6 || lv < 1e-6 {
            out.push(p); // already straight
            continue;
        }
        let cut = (r / half.tan()).min(lu * 0.49).min(lv * 0.49);
        let steps = (6.0 * (std::f32::consts::FRAC_PI_2 - half) / 0.8).ceil().clamp(2.0, 12.0) as usize;
        for k in 0..=steps {
            // Quadratic arc through the cut points, tangent to both sides.
            let t = k as f32 / steps as f32;
            let (w0, w1, w2) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
            let q0 = (p.0 + u.0 * cut, p.1 + u.1 * cut);
            let q2 = (p.0 + v.0 * cut, p.1 + v.1 * cut);
            out.push((q0.0 * w0 + p.0 * w1 + q2.0 * w2, q0.1 * w0 + p.1 * w1 + q2.1 * w2));
        }
    }
    out
}

/// Turn an open outer profile (axis at the bottom, out, up to the rim) into a
/// closed wall of thickness `t` with a rounded rim, ending back on the axis.
/// A profile that begins away from the axis has no floor: its wall is open at
/// both ends, with a second rim.
pub fn shell(outer: &[P2], t: f32) -> Vec<P2> {
    let mut outer = outer.to_vec();
    outer.dedup_by(|b, a| len(sub(*a, *b)) < 1e-5);
    let n = outer.len();
    if n < 2 {
        return outer;
    }
    // Left of travel: towards the inside.
    let normal = |i: usize| {
        let d = norm(sub(outer[i + 1], outer[i]));
        (-d.1, d.0)
    };
    let inner: Vec<P2> = (0..n)
        .map(|i| {
            let (a, b) = (normal(i.saturating_sub(1)), normal(i.min(n - 2)));
            // A mitre: as far from the wall before the corner as from the one
            // behind it.
            let m = norm((a.0 + b.0, a.1 + b.1));
            let k = t / (m.0 * a.0 + m.1 * a.1).max(0.35);
            ((outer[i].0 + m.0 * k).max(0.0), outer[i].1 + m.1 * k)
        })
        .collect();
    // Half circle from one side of the wall to the other.
    let rim = |from: P2, to: P2| {
        let c = ((from.0 + to.0) * 0.5, (from.1 + to.1) * 0.5);
        let r = (from.0 - c.0, from.1 - c.1);
        (1..8).map(move |k| {
            let (s, cs) = (std::f32::consts::PI * k as f32 / 8.0).sin_cos();
            (c.0 + r.0 * cs - r.1 * s, c.1 + r.1 * cs + r.0 * s)
        })
    };
    let mut out = outer.clone();
    out.extend(rim(outer[n - 1], inner[n - 1]));
    out.extend(inner.iter().rev());
    if outer[0].0 > 1e-3 {
        out.extend(rim(inner[0], outer[0]));
        out.push(outer[0]);
    } else if let Some(l) = out.last_mut() {
        l.0 = 0.0;
    }
    out
}

/// Twice the area enclosed, positive when x turns towards y.
pub fn area(p: &[P2]) -> f32 {
    (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum()
}

/// One outline running around the first loop and, over bridges of no width,
/// around each of the holes that follow.
pub fn joined(loops: &[Vec<P2>]) -> Vec<P2> {
    let mut out = loops[0].clone();
    for hole in &loops[1..] {
        let gap = |&(i, j): &(usize, usize)| (out[i].0 - hole[j].0).hypot(out[i].1 - hole[j].1);
        let pairs = (0..out.len()).flat_map(|i| (0..hole.len()).map(move |j| (i, j)));
        let Some((i, j)) = pairs.min_by(|a, b| gap(a).total_cmp(&gap(b))) else { continue };
        let around = (0..=hole.len()).map(|k| hole[(j + k) % hole.len()]);
        let path: Vec<P2> = around.chain([out[i]]).collect();
        out.splice(i + 1..i + 1, path);
    }
    out
}

/// Triangles covering a simple outline, by cutting off its ears.
pub fn triangulate(p: &[P2]) -> Vec<[u32; 3]> {
    let cross = |a: P2, b: P2, c: P2| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let s = area(p).signum();
    let mut idx: Vec<usize> = (0..p.len()).collect();
    let mut out = vec![];
    let (mut i, mut tried) = (0, 0);
    while idx.len() > 3 {
        let n = idx.len();
        let at = [(i + n - 1) % n, i % n, (i + 1) % n].map(|k| idx[k]);
        let [a, b, c] = at.map(|k| p[k]);
        let ear = cross(a, b, c) * s > 0.0
            && idx.iter().map(|&k| p[k]).all(|q| {
                q == a || q == b || q == c || cross(a, b, q) * s < 0.0 || cross(b, c, q) * s < 0.0 || cross(c, a, q) * s < 0.0
            });
        // Outlines that cross themselves may run out of ears.
        if ear || tried > n {
            out.push(at.map(|k| k as u32));
            idx.remove(i % n);
            tried = 0;
        } else {
            tried += 1;
        }
        // Moving on after a cut keeps the triangles from forming a fan.
        i = (i + 1) % idx.len();
    }
    if let [a, b, c] = idx[..] {
        out.push([a, b, c].map(|k| k as u32));
    }
    out
}

/// Convenience for tubes: spline through points with radii.
pub fn spline3(pts: &[(V3, f32)], per: usize) -> Vec<(V3, f32)> {
    let raw: Vec<[f32; 4]> = pts.iter().map(|(p, r)| [p.x, p.y, p.z, *r]).collect();
    spline(&raw, per).into_iter().map(|[x, y, z, r]| (V3::new(x, y, z), r)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangulation_covers_a_concave_outline() {
        let l = [(0.0, 0.0), (3.0, 0.0), (3.0, 1.0), (1.0, 1.0), (1.0, 3.0), (0.0, 3.0)];
        let t = triangulate(&l);
        let area: f32 = t
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| l[i as usize]);
                0.5 * ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0))
            })
            .sum();
        assert_eq!(t.len(), 4);
        assert!((area - 5.0).abs() < 1e-5);
    }

    #[test]
    fn spline_passes_through_its_points() {
        let p = [[0.0, 0.0], [1.0, 2.0], [3.0, 2.0], [4.0, 0.0]];
        let s = spline(&p, 8);
        assert_eq!(s.len(), 25);
        assert_eq!((s[0], s[24]), (p[0], p[3]));
        assert!((s[8][0] - 1.0).abs() < 1e-5 && (s[16][1] - 2.0).abs() < 1e-5);
    }
}
