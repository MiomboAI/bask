//! How close two triangles come to each other.

use super::form::Form;
use crate::wide::{cross, dot, far, sub, wide, W3};
use std::array::from_fn;

/// How far two faces of a form are from each other, by their numbers, that are `seen` so far
/// apart on one of the lines that go through it. If they are much closer elsewhere that is not
/// where the line sees them: they may go on into other solids.
pub fn measured(form: &Form, faces: [u32; 2], seen: f64) -> f64 {
    let [a, b] = faces.map(|t| form.body.tri[t as usize].map(|i| wide(form.body.p[i as usize])));
    let (p, q) = nearest(a, b);
    Some(far(p, q)).filter(|d| *d > seen - 0.3 * form.grain).unwrap_or(seen)
}

/// Of places that are as good as each other the one nearest to the middle of them all.
pub fn central(all: &[W3]) -> W3 {
    let middle: W3 = from_fn(|k| all.iter().map(|p| p[k]).sum::<f64>() / all.len() as f64);
    all.iter().copied().min_by(|a, b| far(*a, middle).total_cmp(&far(*b, middle))).unwrap_or_default()
}

/// The points of two triangles that are nearest to each other.
fn nearest(a: [W3; 3], b: [W3; 3]) -> (W3, W3) {
    let sides = |t: [W3; 3]| (0..3).map(move |k| [t[k], t[(k + 1) % 3]]);
    let edges = sides(a).flat_map(|s| sides(b).map(move |t| between(s, t)));
    let corners = a.into_iter().map(|p| (p, onto(p, b))).chain(b.into_iter().map(|p| (onto(p, a), p)));
    edges.chain(corners).min_by(|x, y| far(x.0, x.1).total_cmp(&far(y.0, y.1))).expect("there are fifteen pairs")
}

/// The point of a triangle over which `p` is, or `p` itself moved to its first corner if it is
/// over none: then an edge is nearer.
fn onto(p: W3, [a, b, c]: [W3; 3]) -> W3 {
    let n = cross(sub(b, a), sub(c, a));
    let within = [(a, b), (b, c), (c, a)].iter().all(|(x, y)| dot(cross(sub(*y, *x), sub(p, *x)), n) >= 0.0);
    let size = dot(n, n);
    if !within || size == 0.0 {
        return a;
    }
    let high = dot(sub(p, a), n) / size;
    from_fn(|k| p[k] - high * n[k])
}

/// The nearest points of two straight lines from one end to the other.
fn between([a, b]: [W3; 2], [c, d]: [W3; 2]) -> (W3, W3) {
    let (u, v, w) = (sub(b, a), sub(d, c), sub(a, c));
    let (uu, uv, vv, uw, vw) = (dot(u, u), dot(u, v), dot(v, v), dot(u, w), dot(v, w));
    let clamped = |x: f64, over: f64| if over > 0.0 { (x / over).clamp(0.0, 1.0) } else { 0.0 };
    // The best on the first if both went on for ever, then the best on the other for that, and
    // once more the best on the first.
    let s = clamped(uv * vw - vv * uw, uu * vv - uv * uv);
    let t = clamped(uv * s + vw, vv);
    let s = clamped(uv * t - uw, uu);
    (from_fn(|k| a[k] + s * u[k]), from_fn(|k| c[k] + t * v[k]))
}

/// Is there more than this between two triangles, seen from any side? Seen from their faces, and
/// along an edge of each, they are apart if they are at all.
pub fn are_apart(two: [[W3; 3]; 2], near: f64) -> bool {
    let edges = two.map(|t| from_fn::<W3, 3, _>(|k| sub(t[(k + 1) % 3], t[k])));
    let ups = edges.map(|e| cross(e[0], e[1]));
    let apart = |way: W3| {
        let [a, b] = two.map(|t| t.map(|p| dot(p, way))).map(|[a, b, c]| (a.min(b).min(c), a.max(b).max(c)));
        (b.0 - a.1).max(a.0 - b.1) > near * dot(way, way).sqrt()
    };
    // Those that lie in one plane are seen from the edges of both.
    let within = (0..2).flat_map(|k| edges[k].map(|e| cross(e, ups[k])));
    let across = edges[0].iter().flat_map(|a| edges[1].map(|b| cross(*a, b)));
    ups.into_iter().chain(within).chain(across).any(apart)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangles_are_as_far_apart_as_their_nearest_points() {
        let flat = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 0.0, 4.0]];
        let of = |b| {
            let (p, q) = nearest(flat, b);
            (far(p, q) * 1e6).round() / 1e6
        };
        let above = |y: f64| flat.map(|[x, _, z]| [x + 0.5, y, z + 0.5]);
        assert_eq!((of(above(0.3)), of(above(0.0))), (0.3, 0.0));
        // A corner over the face, an edge across an edge, and one far beside it.
        assert_eq!(of([[1.0, 0.2, 1.0], [1.0, 3.0, 1.0], [2.0, 3.0, 1.0]]), 0.2);
        assert_eq!(of([[1.0, -1.0, -0.25], [1.0, 1.0, -0.25], [1.0, 0.0, -9.0]]), 0.25);
        assert_eq!(of(flat.map(|[x, y, z]| [x + 7.0, y, z])), 3.0);
    }

    #[test]
    fn triangles_are_apart_if_they_are_so_from_some_side() {
        let flat = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 0.0, 4.0]];
        let apart = |b: [W3; 3], near: f64| are_apart([flat, b], near);
        // Over each other, side by side in one plane though the boxes around them meet, and one
        // through the other.
        let above = flat.map(|[x, _, z]| [x, 0.3, z]);
        assert_eq!([0.29, 0.31].map(|near| apart(above, near)), [true, false]);
        let beside = [[4.1, 0.0, 4.1], [0.1, 0.0, 4.1], [4.1, 0.0, 0.1]];
        assert_eq!([0.14, 0.15].map(|near| apart(beside, near)), [true, false]);
        assert!(!apart([[1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [2.0, 0.0, 9.0]], 0.0));
        // An edge that goes by another.
        assert_eq!([0.24, 0.26].map(|near| apart([[1.0, -1.0, -0.25], [1.0, 1.0, -0.25], [1.0, 0.0, -9.0]], near)), [true, false]);
    }
}
