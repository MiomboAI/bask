//! What a few numbers must be for many points to agree with them best.

use std::array::from_fn;

/// Sizes and ways of the axes of a symmetric matrix, the smallest first
/// [Jacobi 1846].
pub fn axes<const N: usize>(mut m: [[f64; N]; N]) -> ([f64; N], [[f64; N]; N]) {
    let mut ways: [[f64; N]; N] = from_fn(|i| from_fn(|k| f64::from(i == k)));
    let all: f64 = m.iter().flatten().map(|v| v * v).sum();
    for _ in 0..40 {
        let beside: f64 = (0..N).flat_map(|i| (0..i).map(move |k| (i, k))).map(|(i, k)| m[i][k] * m[i][k]).sum();
        if beside <= 1e-32 * all {
            break;
        }
        for i in 0..N {
            for j in i + 1..N {
                if m[i][j] == 0.0 {
                    continue;
                }
                // Turn the two so that nothing is left between them.
                let d = (m[j][j] - m[i][i]) / (2.0 * m[i][j]);
                let t = d.signum() / (d.abs() + (d * d + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let turned = |a: f64, b: f64| (c * (a - t * b), c * (t * a + b));
                (0..N).for_each(|k| (m[k][i], m[k][j]) = turned(m[k][i], m[k][j]));
                (0..N).for_each(|k| (m[i][k], m[j][k]) = turned(m[i][k], m[j][k]));
                (0..N).for_each(|k| (ways[i][k], ways[j][k]) = turned(ways[i][k], ways[j][k]));
                // But for rounding, which would never be done with.
                (m[i][j], m[j][i]) = (0.0, 0.0);
            }
        }
    }
    let mut order: [usize; N] = from_fn(|i| i);
    order.sort_by(|&a, &b| m[a][a].total_cmp(&m[b][b]));
    (order.map(|i| m[i][i]), order.map(|i| ways[i]))
}

/// The matrix of products of each of `all` with itself, summed up.
pub fn squares<const N: usize>(all: impl Iterator<Item = [f64; N]>) -> [[f64; N]; N] {
    all.fold([[0.0; N]; N], |m, v| from_fn(|i| from_fn(|k| m[i][k] + v[i] * v[k])))
}

/// What is off by less than this, all being about as large as 1, is as good as on
/// it: the places of a mesh are not told more exactly.
const EXACT: f64 = 1e-10;

/// How far all of some points are off, by the sum of the squares; and what that
/// makes of changes to `N` numbers: how it slopes with each, and how it bends.
struct Sum<const N: usize> {
    off: f64,
    slope: [f64; N],
    bend: [[f64; N]; N],
}

/// What `x` becomes when it is moved to where all of `points` are least off, by the
/// sum of the squares [Levenberg 1944]. `off` tells how far off one is, and how much
/// farther with each of the numbers by which `moved` changes `x`. All of them have to
/// be about as large as 1.
pub fn settled<const N: usize, P, X>(mut x: X, points: &[P], off: impl Fn(&X, &P) -> (f64, [f64; N]), moved: impl Fn(&X, &[f64; N]) -> X) -> X {
    let sum = |x: &X| {
        points.iter().fold(Sum { off: 0.0, slope: [0.0; N], bend: [[0.0; N]; N] }, |mut s, p| {
            let (r, d) = off(x, p);
            s.off += r * r;
            for i in 0..N {
                s.slope[i] += d[i] * r;
                (0..=i).for_each(|k| s.bend[i][k] += d[i] * d[k]);
            }
            s
        })
    };
    let many = points.len() as f64;
    let (mut now, mut damp) = (sum(&x), 1e-8);
    for _ in 0..40 {
        let mut bend = now.bend;
        (0..N).for_each(|k| bend[k][k] += damp * many);
        let by = solved(bend, now.slope).map(|v| -v);
        let next = moved(&x, &by);
        let then = sum(&next);
        let promised = -(0..N).map(|k| by[k] * now.slope[k]).sum::<f64>();
        // It is as good as there if this step has gained little, or should have.
        let done = then.off > 0.9 * now.off && promised < 0.1 * now.off || then.off <= EXACT * EXACT * many;
        if then.off < now.off {
            (x, now, damp) = (next, then, 0.1 * damp);
        } else {
            damp *= 10.0;
        }
        if done {
            break;
        }
    }
    x
}

/// What `m`, symmetric and with only positive axes, makes `g` of [Cholesky 1910].
/// Only what is on and below its diagonal is read.
fn solved<const N: usize>(mut m: [[f64; N]; N], mut g: [f64; N]) -> [f64; N] {
    for j in 0..N {
        for i in j..N {
            let sum: f64 = (0..j).map(|k| m[i][k] * m[j][k]).sum();
            let v = m[i][j] - sum;
            m[i][j] = if i == j { v.max(1e-300).sqrt() } else { v / m[j][j] };
        }
        g[j] = (g[j] - (0..j).map(|k| m[j][k] * g[k]).sum::<f64>()) / m[j][j];
    }
    for j in (0..N).rev() {
        g[j] = (g[j] - (j + 1..N).map(|k| m[k][j] * g[k]).sum::<f64>()) / m[j][j];
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matrix_comes_back_from_its_axes() {
        let m = [[4.0, 1.0, -2.0], [1.0, 3.0, 0.5], [-2.0, 0.5, 5.0]];
        let (sizes, ways) = axes(m);
        assert!(sizes[0] <= sizes[1] && sizes[1] <= sizes[2]);
        for i in 0..3 {
            for k in 0..3 {
                let v: f64 = (0..3).map(|a| sizes[a] * ways[a][i] * ways[a][k]).sum();
                assert!((v - m[i][k]).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn a_circle_is_found_from_a_poor_guess() {
        let points: Vec<[f64; 2]> = (0..9).map(|k| (0.2 * k as f64).sin_cos()).map(|(s, c)| [0.3 + 0.7 * c, -0.4 + 0.7 * s]).collect();
        let off = |x: &[f64; 3], p: &[f64; 2]| {
            let (a, b) = (p[0] - x[0], p[1] - x[1]);
            (a.hypot(b) - x[2], [-a / a.hypot(b), -b / a.hypot(b), -1.0])
        };
        let x = settled([0.0, 0.0, 1.0], &points, off, |x, by| from_fn(|k| x[k] + by[k]));
        assert!((x[0] - 0.3).abs() < 1e-9 && (x[1] + 0.4).abs() < 1e-9 && (x[2] - 0.7).abs() < 1e-9, "{x:?}");
    }
}
