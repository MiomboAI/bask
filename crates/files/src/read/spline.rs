//! Curves and surfaces that poles pull into their shape, as records tell them
//! [ISO 10303-42].

use super::records::{Records, Told};
use em_body::wide::{far, W3};
use std::array::from_fn;
use std::iter::repeat_n;

/// Of what degree a curve is, and its knots, each as often as it counts.
struct Knots(usize, Vec<f64>);

impl Knots {
    /// The degree is told at `k` of record `n`, how often each counts and where it is by two
    /// others.
    fn new(r: &Records, n: usize, [k, often, at]: [usize; 3], poles: usize) -> Knots {
        let told = r.told(n);
        let (Told::Count(degree), Told::Many(often), Told::Many(at)) = (&told[k], &told[often], &told[at]) else { panic!("{told:?}") };
        assert!(often.len() == at.len() && at.windows(2).all(|w| w[0].number() < w[1].number()));
        let many = |t: &Told| if let Told::Count(n) = t { *n } else { panic!("{t:?}") };
        let all: Vec<f64> = often.iter().zip(at).flat_map(|(n, k)| repeat_n(k.number(), many(n))).collect();
        assert_eq!(all.len(), poles + degree + 1);
        Knots(*degree, all)
    }

    /// The first and the last place that it has.
    fn ends(&self) -> [f64; 2] {
        [self.1[self.0], self.1[self.1.len() - 1 - self.0]]
    }

    /// So many places from end to end.
    fn places(&self, many: usize) -> impl Iterator<Item = f64> + '_ {
        let [a, b] = self.ends();
        (0..=many).map(move |k| a + (b - a) * k as f64 / many as f64)
    }

    /// Where the poles have it at one of them [de Boor 1972].
    fn pulled(&self, pole: impl Fn(usize) -> W3, at: f64) -> W3 {
        let Knots(degree, all) = self;
        let k = (*degree..all.len() - degree - 1).rev().find(|k| all[*k] <= at).unwrap_or(*degree);
        let mut p: Vec<W3> = (k - degree..=k).map(pole).collect();
        for turn in 1..=*degree {
            for j in (turn..=*degree).rev() {
                let i = j + k - degree;
                let part = (at - all[i]) / (all[i + degree + 1 - turn] - all[i]);
                p[j] = from_fn(|c| (1.0 - part) * p[j - 1][c] + part * p[j][c]);
            }
        }
        p[*degree]
    }
}

/// Points on a curve: its ends and one between them.
pub fn points(r: &Records, n: usize) -> [W3; 3] {
    let poles: Vec<W3> = r.many(n, 2).into_iter().map(|p| r.triple(p)).collect();
    let knots = Knots::new(r, n, [1, 6, 7], poles.len());
    let [a, b] = knots.ends();
    [a, 0.5 * (a + b), b].map(|at| knots.pulled(|k| poles[k], at))
}

/// How far `p` is from a surface.
pub fn off(r: &Records, n: usize, p: W3) -> f64 {
    let Told::Many(rows) = &r.told(n)[3] else { panic!("{:?}", r.told(n)) };
    let row = |t: &Told| if let Told::Many(all) = t { all.iter().map(|p| r.triple(p.of())).collect() } else { panic!("{t:?}") };
    let poles: Vec<Vec<W3>> = rows.iter().map(row).collect();
    assert!(poles.iter().all(|row| row.len() == poles[0].len()));
    let knots = [Knots::new(r, n, [1, 8, 10], poles.len()), Knots::new(r, n, [2, 9, 11], poles[0].len())];
    let away = |[u, v]: [f64; 2]| far(p, knots[0].pulled(|i| knots[1].pulled(|j| poles[i][j], v), u));
    // The nearest of many places, and what is nearer beside it.
    let many = [2 * poles.len(), 2 * poles[0].len()];
    let all = knots[0].places(many[0]).flat_map(|u| knots[1].places(many[1]).map(move |v| [u, v]));
    let mut best = all.map(|at| (away(at), at)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    let ends = [0, 1].map(|k| knots[k].ends());
    let mut step: [f64; 2] = from_fn(|k| (ends[k][1] - ends[k][0]) / many[k] as f64);
    for _ in 0..200 {
        let beside = (0..9).map(|k| [k / 3, k % 3]).map(|k| from_fn(|i| (best.1[i] + step[i] * (k[i] as f64 - 1.0)).clamp(ends[i][0], ends[i][1])));
        let nearer = beside.map(|at| (away(at), at)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        if nearer.0 < best.0 { best = nearer } else { step = step.map(|s| 0.5 * s) }
    }
    best.0
}
