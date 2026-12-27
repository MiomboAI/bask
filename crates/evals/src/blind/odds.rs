//! What could be luck, and how far two groups of numbers lie apart.

/// So many standard deviations to either side hold 95 % of what is normally
/// distributed.
const SIGMAS: f64 = 1.959_964;

/// Between which shares the truth lies with 95 % certainty when `right` of `of`
/// tries came out right (Wilson's score interval).
pub fn interval(right: usize, of: usize) -> (f64, f64) {
    if of == 0 {
        return (0.0, 1.0);
    }
    let (n, zz) = (of as f64, SIGMAS * SIGMAS);
    let share = right as f64 / n;
    let middle = share + zz / (2.0 * n);
    let half = SIGMAS * (share * (1.0 - share) / n + zz / (4.0 * n * n)).sqrt();
    let edge = |v: f64| (v / (1.0 + zz / n)).clamp(0.0, 1.0);
    (edge(middle - half), edge(middle + half))
}

/// How likely at least `right` of `of` tries come out right if each does so
/// with the given `chance` (one-sided binomial test).
pub fn at_least(right: usize, of: usize, chance: f64) -> f64 {
    if right == 0 || chance >= 1.0 {
        return 1.0;
    }
    if right > of || chance <= 0.0 {
        return 0.0;
    }
    // By logarithms, as the single factors leave what a number can hold.
    let mut ways = 0.0;
    let mut sum = 0.0;
    for k in 0..=of {
        if k >= right {
            sum += (ways + k as f64 * chance.ln() + (of - k) as f64 * (1.0 - chance).ln()).exp();
        }
        ways += ((of - k) as f64 / (k + 1) as f64).ln();
    }
    sum.min(1.0)
}

/// Of all pairs of one from `high` and one from `low`: in how many the first is
/// larger, a tie counting half, and how many there are. Their ratio is .5 if
/// both are alike and 1 if they do not overlap.
pub fn above(high: &[f64], low: &[f64]) -> (f64, usize) {
    let half = |h: f64, l: f64| if h > l { 1.0 } else if h == l { 0.5 } else { 0.0 };
    let won = high.iter().flat_map(|h| low.iter().map(move |l| half(*h, *l))).sum();
    (won, high.len() * low.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interval_is_the_published_one() {
        // The first four are the examples of Newcombe, Statistics in Medicine
        // 17 (1998), method 3.
        for (right, of, lo, hi) in [
            (81, 263, 0.2553, 0.3662),
            (15, 148, 0.0624, 0.1605),
            (0, 20, 0.0, 0.1611),
            (1, 29, 0.0061, 0.1718),
            (15, 30, 0.3315, 0.6685),
            (120, 120, 0.9690, 1.0),
        ] {
            let (a, b) = interval(right, of);
            assert!((a - lo).abs() < 5e-5 && (b - hi).abs() < 5e-5, "{right} of {of}: {a} to {b}");
        }
        assert_eq!(interval(0, 0), (0.0, 1.0));
    }

    #[test]
    fn luck_is_as_likely_as_counted_by_hand() {
        let near = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 1e-8, "{a} is not {b}");
        near(at_least(5, 5, 0.5), 1.0 / 32.0);
        near(at_least(8, 10, 0.5), (45.0 + 10.0 + 1.0) / 1024.0);
        near(at_least(3, 10, 0.2), 0.322_200_473_6);
        near(at_least(120, 120, 0.5), 0.5f64.powi(120));
        // From 20 of 30 on it is better than guessing, 19 could be luck.
        near(at_least(20, 30, 0.5), 0.049_368_573_4);
        near(at_least(19, 30, 0.5), 0.100_244_211_3);
        near(at_least(1050, 2000, 0.5), 0.013_412_073_1);
        assert_eq!((at_least(0, 7, 0.5), at_least(8, 7, 0.5), at_least(3, 7, 0.0), at_least(3, 7, 1.0)), (1.0, 0.0, 0.0, 1.0));
    }

    #[test]
    fn pairs_are_compared_and_ties_count_half() {
        assert_eq!(above(&[60.0, 90.0], &[10.0, 60.0, 70.0]), (1.0 + 0.5 + 3.0, 6));
        assert_eq!(above(&[50.0; 4], &[50.0; 3]), (6.0, 12));
        assert_eq!(above(&[1.0], &[2.0, 3.0]), (0.0, 2));
        assert_eq!(above(&[], &[2.0]), (0.0, 0));
    }
}
