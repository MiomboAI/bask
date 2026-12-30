//! A body between outlines that lie one above the other.

use crate::fill::fill;
use crate::mesh::Mesh;
use crate::profile::{area, fewest, spline, CLOSEST, P2};
use crate::shapes::{distinct, CREASE};
use em_base::{v3, V3};

/// Points of a smooth body from one outline to the next, before those that
/// nobody would miss are left out.
const STEPS: usize = 12;
/// What it may turn by from one of them to the next, radians.
const BEND: f32 = 0.2;

/// What lies between these outlines, each at its height: straight from one to
/// the next, or in one sweep through all of them. An outline of one corner is a
/// tip, one of two a ridge. They need not go up all the way: up on the outside
/// and down on the inside makes a cup. If one of them crosses itself, its number.
pub fn loft(levels: &[(f32, Vec<P2>)], smooth: bool) -> Result<Mesh, usize> {
    let mut levels: Vec<(f32, Vec<P2>)> = levels.iter().map(|(y, o)| (*y, wound(o))).collect();
    // From the other end if it would be inside out.
    let size = |w: &[(f32, Vec<P2>)]| (w[1].0 - w[0].0) * (area(&w[0].1) + area(&w[1].1)).abs();
    let down = levels.windows(2).map(size).sum::<f32>() < 0.0;
    if down {
        levels.reverse();
    }
    let last = levels.len() - 1;
    let lid = |(k, (_, o)): (usize, &(f32, Vec<P2>))| match o.len() {
        1 | 2 => Ok(vec![]),
        _ => fill(std::slice::from_ref(o)).map_err(|_| if down { last - k } else { k }),
    };
    let lids: Vec<Vec<[u32; 3]>> = levels.iter().enumerate().map(lid).collect::<Result<_, _>>()?;
    let at = |level: usize, corner: usize| {
        let (x, z) = levels[level].1[corner];
        v3(x, levels[level].0, z)
    };
    let columns = columns(&levels);
    let rows: Vec<Vec<V3>> = columns.iter().enumerate().map(|(l, own)| own.iter().map(|&c| at(l, c)).collect()).collect();
    let mut m = side(&if smooth { rounded(&rows) } else { rows });
    for (level, up) in [(0, false), (last, true)] {
        let first = m.p.len() as u32;
        for c in 0..levels[level].1.len() {
            let p = at(level, c);
            m.push(p, if up { V3::Y } else { -V3::Y }, [p.x, p.z]);
        }
        m.tri.extend(lids[level].iter().map(|t| t.map(|i| i + first)).map(|[a, b, c]| if up { [a, c, b] } else { [a, b, c] }));
    }
    Ok(m)
}

/// An outline without corners that are there twice, going around the way that
/// has the body on its left.
fn wound(o: &[P2]) -> Vec<P2> {
    let mut all = distinct(o);
    if all.is_empty() {
        return o[..1].to_vec();
    }
    if area(&all) > 0.0 {
        all.reverse();
    }
    all
}

/// The surface over rows of points, each of which closes: a face between every
/// two that are next to each other and those above them.
fn side(rows: &[Vec<V3>]) -> Mesh {
    let (high, wide) = (rows.len() - 1, rows[0].len());
    let corners = |r: usize, c: usize| [(r, c), (r, c + 1), (r + 1, c + 1), (r + 1, c)];
    let at = |(r, c): (usize, usize)| rows[r][c % wide];
    // Where every face looks, as long as twice its size; one that has come down to a
    // line has nothing to say.
    let looks: Vec<V3> = (0..high * wide)
        .map(|k| {
            let [p, q, r, s] = corners(k / wide, k % wide).map(at);
            (r - p).cross(s - q)
        })
        .collect();
    let look = |r: usize, c: usize| looks[r * wide + c % wide];
    let mut m = Mesh::default();
    let along: Vec<Vec<f32>> = (0..=high)
        .map(|r| {
            let mut far = 0.0;
            (0..=wide)
                .map(|c| {
                    far += (at((r, c)) - at((r, c.max(1) - 1))).len();
                    far
                })
                .collect()
        })
        .collect();
    // Where the surface breaks a corner is there once for either side.
    let mut made: Vec<Vec<u32>> = vec![vec![]; (high + 1) * (wide + 1)];
    for r in 0..high {
        for c in 0..wide {
            let own = look(r, c);
            if own.len2() < 1e-20 {
                continue;
            }
            let four = corners(r, c).map(|(row, col)| {
                let beside = [(row, col), (row + 1, col), (row, col + wide - 1), (row + 1, col + wide - 1)];
                let around = beside.into_iter().filter(|b| (1..=high).contains(&b.0)).map(|(r, c)| look(r - 1, c));
                let n = around.filter(|n| n.dot(own) >= CREASE.cos() * n.len() * own.len()).fold(V3::ZERO, |sum, n| sum + n).norm();
                let same = made[row * (wide + 1) + col].iter().find(|&&i| m.n[i as usize].dot(n) > 0.99999).copied();
                same.unwrap_or_else(|| {
                    let i = m.push(at((row, col)), n, [along[row][col], at((row, col)).y]);
                    made[row * (wide + 1) + col].push(i);
                    i
                })
            });
            // Over the shorter way across; what has come down to a point is no
            // triangle.
            let [p, q, r, s] = four.map(|i| m.p[i as usize]);
            let [a, b, c, d] = four;
            let two = if (p - r).len2() <= (q - s).len2() { [[a, b, c], [a, c, d]] } else { [[a, b, d], [b, c, d]] };
            for t in two {
                let [p, q, r] = t.map(|i| m.p[i as usize]);
                if p != q && q != r && r != p {
                    m.tri.push(t);
                }
            }
        }
    }
    m
}

/// Lines from the first outline to the last: for each outline the corner that
/// every one of them goes through. All corners are on some of them, and none
/// crosses another.
fn columns(levels: &[(f32, Vec<P2>)]) -> Vec<Vec<usize>> {
    let mut all: Vec<Vec<usize>> = vec![(0..levels[0].1.len()).collect()];
    for two in levels.windows(2) {
        let to = partners(&two[0].1, &two[1].1);
        let last = &all[all.len() - 1];
        // Those through one corner stand side by side, but for the first few,
        // whose fellows may be at the end.
        let n = last.len();
        let first = (0..n).find(|&c| last[c] != last[(c + n - 1) % n]).unwrap_or(0);
        all.iter_mut().for_each(|l| l.rotate_left(first));
        let last = &all[all.len() - 1];
        let mut picks: Vec<(usize, usize)> = vec![];
        let mut c = 0;
        while c < n {
            let same = last[c..].iter().take_while(|i| **i == last[c]).count();
            let next = &to[last[c]];
            let k = same.max(next.len());
            picks.extend((0..k).map(|t| (c + t * same / k, next[t * next.len() / k])));
            c += same;
        }
        let next = picks.iter().map(|p| p.1).collect();
        all = all.iter().map(|l| picks.iter().map(|p| l[p.0]).collect()).chain([next]).collect();
    }
    all
}

/// For every corner of an outline those of the next one that it is joined to, so
/// that the lines between them are short and as few as may be. That goes by where
/// they lie around the middle: the next one may be somewhere else altogether.
fn partners(a: &[P2], b: &[P2]) -> Vec<Vec<usize>> {
    let centred = |o: &[P2]| -> Vec<P2> {
        let m = middle(o);
        o.iter().map(|p| (p.0 - m.0, p.1 - m.1)).collect()
    };
    let (from, to, n, m) = (centred(a), centred(b), a.len(), b.len());
    let gap = |i: usize, j: usize| {
        let (p, q) = (from[i % n], to[j % m]);
        (p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)
    };
    // One line is known, the shortest of all. From there it goes around both.
    let pairs = (0..n).flat_map(|i| (0..m).map(move |j| (i, j)));
    let (i0, j0) = pairs.min_by(|x, y| gap(x.0, x.1).total_cmp(&gap(y.0, y.1))).expect("both have corners");
    let place = |i: usize, j: usize| i * (m + 1) + j;
    let mut least = vec![f32::INFINITY; (n + 1) * (m + 1)];
    let mut before = vec![(0, 0); least.len()];
    least[0] = 0.0;
    for i in 0..=n {
        for j in 0..=m {
            for (di, dj) in [(1, 1), (1, 0), (0, 1)] {
                if i < di || j < dj {
                    continue;
                }
                let sum = least[place(i - di, j - dj)] + gap(i0 + i, j0 + j);
                if sum < least[place(i, j)] {
                    (least[place(i, j)], before[place(i, j)]) = (sum, (di, dj));
                }
            }
        }
    }
    let (mut i, mut j, mut out) = (n, m, vec![vec![]; n + 1]);
    while (i, j) != (0, 0) {
        let (di, dj) = before[place(i, j)];
        (i, j) = (i - di, j - dj);
        out[i].push((j0 + j) % m);
    }
    out.iter_mut().for_each(|l| l.reverse());
    // The corner it began at is the one it ends at.
    let end = out.pop().expect("it begins somewhere");
    out[0] = [end, std::mem::take(&mut out[0])].concat();
    out.rotate_right(i0);
    out
}

/// The middle of the area of an outline, or that of its corners if it has none.
fn middle(o: &[P2]) -> P2 {
    let twice = area(o);
    let sides = || (0..o.len()).map(|i| (o[i], o[(i + 1) % o.len()]));
    if twice.abs() < 1e-12 {
        let n = o.len() as f32;
        return (o.iter().map(|p| p.0).sum::<f32>() / n, o.iter().map(|p| p.1).sum::<f32>() / n);
    }
    let sum = sides().fold((0.0, 0.0), |s, (a, b)| {
        let k = a.0 * b.1 - b.0 * a.1;
        (s.0 + (a.0 + b.0) * k, s.1 + (a.1 + b.1) * k)
    });
    (sum.0 / (3.0 * twice), sum.1 / (3.0 * twice))
}

/// More rows between these, so that every column is a smooth curve through
/// them.
fn rounded(rows: &[Vec<V3>]) -> Vec<Vec<V3>> {
    let curves: Vec<Vec<V3>> = (0..rows[0].len())
        .map(|c| {
            let through: Vec<[f32; 3]> = rows.iter().map(|r| [r[c].x, r[c].y, r[c].z]).collect();
            let mut line: Vec<V3> = spline(&through, STEPS).into_iter().map(|[x, y, z]| v3(x, y, z)).collect();
            // Columns that meet there do so to the last digit.
            line.iter_mut().step_by(STEPS).zip(rows).for_each(|(p, row)| *p = row[c]);
            line
        })
        .collect();
    let straight = |a: usize, b: usize| {
        curves.iter().all(|l| {
            let (way, off) = ((l[b] - l[a]).norm(), |k: usize| (l[k] - l[a]).cross((l[b] - l[a]).norm()).len());
            let turned = |k: usize| (l[k + 1] - l[k]).norm().dot(way) < (0.5 * BEND).cos() && l[k + 1] != l[k];
            (a + 1..b).all(|k| off(k) <= 4.0 * CLOSEST) && !(a..b).any(turned)
        })
    };
    let kept = fewest(curves[0].len(), straight);
    kept.iter().map(|&r| curves.iter().map(|l| l[r]).collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::{closed, volume};
    use std::f32::consts::{PI, TAU};

    fn block(w: f32, d: f32) -> Vec<P2> {
        vec![(-w, -d), (w, -d), (w, d), (-w, d)]
    }
    fn round(r: f32, sides: usize) -> Vec<P2> {
        (0..sides).map(|k| (TAU * k as f32 / sides as f32).sin_cos()).map(|(s, c)| (r * c, r * s)).collect()
    }

    #[test]
    fn what_lies_between_two_outlines_has_the_volume_it_should() {
        let moved = |o: Vec<P2>, x: f32| o.into_iter().map(|p| (p.0 + x, p.1)).collect::<Vec<_>>();
        // Between a square and a circle there are four triangles and four pieces of cones.
        let (s, r, h) = (4.0, 1.5, 3.0);
        for (name, levels, want) in [
            ("a frustum", vec![(0.0, block(2.0, 2.0)), (3.0, block(1.0, 1.0))], 28.0),
            ("a tip", vec![(0.0, block(2.0, 2.0)), (3.0, vec![(1.0, 0.0)])], 16.0),
            ("a roof", vec![(0.0, block(2.0, 1.0)), (3.0, vec![(-1.0, 0.0), (1.0, 0.0)])], 10.0),
            ("an hourglass", vec![(0.0, block(2.0, 2.0)), (3.0, vec![(0.0, 0.0)]), (6.0, round(2.0, 96))], 16.0 + 4.0 * PI),
            ("a slanted rod", vec![(0.0, round(1.0, 128)), (5.0, moved(round(1.0, 64), 9.0))], 5.0 * PI),
            ("a square that becomes round", vec![(0.0, block(0.5 * s, 0.5 * s)), (h, round(r, 128))], h / 3.0 * (s * s + PI * r * r + 2.0 * s * r)),
            ("the same from above", vec![(h, round(r, 128)), (0.0, block(0.5 * s, 0.5 * s))], h / 3.0 * (s * s + PI * r * r + 2.0 * s * r)),
            ("a cup", vec![(0.0, block(2.0, 2.0)), (5.0, block(2.0, 2.0)), (5.0, block(1.8, 1.8)), (0.2, block(1.8, 1.8))], 80.0 - 4.8 * 3.6 * 3.6),
        ] {
            let m = loft(&levels, false).unwrap();
            assert!(closed(&m), "{name} is open");
            assert!((volume(&m) / want - 1.0).abs() < 3e-3, "{name}: {} instead of {want}", volume(&m));
        }
    }

    /// As many sides as the outlines have between them, and flat ones flat.
    #[test]
    fn corners_go_to_corners() {
        let m = loft(&[(0.0, block(4.0, 2.0)), (3.0, block(2.0, 4.0))], false).unwrap();
        assert_eq!(m.tri.len(), 12);
        let m = loft(&[(0.0, block(2.0, 2.0)), (3.0, round(1.0, 64))], false).unwrap();
        assert_eq!(m.tri.len(), 2 + 62 + 64 + 4);
        for t in 0..m.tri.len() {
            let n = m.face_normal(t, 0.0).norm();
            assert!(m.tri[t].iter().all(|&i| m.n[i as usize].dot(n) > 0.95), "triangle {t} does not look the way it lies");
        }
    }

    #[test]
    fn a_smooth_one_bends_gently_through_all_of_them() {
        // A ball by its sections.
        let levels: Vec<(f32, Vec<P2>)> = (0..=8).map(|k| (PI * k as f32 / 8.0).sin_cos()).map(|(s, c)| (-2.0 * c, if s < 1e-3 { vec![(0.0, 0.0)] } else { round(2.0 * s, 72) })).collect();
        let m = loft(&levels, true).unwrap();
        assert!(closed(&m) && (volume(&m) / (4.0 / 3.0 * PI * 8.0) - 1.0).abs() < 0.02, "{}", volume(&m));
        assert!(m.p.iter().zip(&m.n).all(|(p, n)| p.norm().dot(*n) > 0.97));
        // Between two alone there is nothing to bend.
        let two = [(0.0, block(2.0, 2.0)), (3.0, block(1.0, 1.0))];
        assert_eq!(loft(&two, true).unwrap().tri.len(), 12);
        assert_eq!(loft(&[(0.0, block(2.0, 2.0)), (1.0, vec![(0.0, 0.0), (2.0, 2.0), (2.0, 0.0), (0.0, 2.0)])], false).err(), Some(1));
    }
}
