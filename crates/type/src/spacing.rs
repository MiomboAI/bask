//! Optical spacing: letters are set so that the white between them looks
//! even, judged from their outlines instead of from tables of pairs.

use crate::union::Loop;

/// Lines at which outlines are felt for.
const STEP: f64 = 20.0;
const LOW: f64 = -230.0;
const ROWS: usize = 50;
/// White between two upright stems for a share of one letter in it.
const WHITE: f64 = 82.0;
/// How deep the white of an open letter still counts as space around it, and
/// how much of it the eye takes into account.
const DEPTH: f64 = 180.0;
const SEEN: f64 = 0.8;
/// Closest that two letters may come.
const CLEAR: f64 = 48.0;

/// The sides of a glyph, line by line.
pub struct Sides {
    pub lo: f64,
    pub hi: f64,
    rows: [Option<(f64, f64)>; ROWS],
    white: f64,
}

impl Sides {
    pub fn new(loops: &[Loop], tall: bool) -> Sides {
        let mut rows = [None::<(f64, f64)>; ROWS];
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for l in loops {
            for (i, a) in l.iter().enumerate() {
                let b = l[(i + 1) % l.len()];
                (lo, hi) = (lo.min(a.0), hi.max(a.0));
                let (first, last) = (a.1.min(b.1), a.1.max(b.1));
                let from = ((first - LOW) / STEP).ceil().max(0.0) as usize;
                for (k, row) in rows.iter_mut().enumerate().skip(from) {
                    let y = LOW + k as f64 * STEP;
                    if y > last {
                        break;
                    }
                    let x = if last > first { a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0) } else { a.0 };
                    let e = row.get_or_insert((x, x));
                    *e = (e.0.min(x), e.1.max(x));
                }
            }
        }
        Sides { lo, hi, rows, white: if tall { WHITE * 1.15 } else { WHITE } }
    }

    /// Distance from the right extreme of this glyph to the left extreme of
    /// the next, in one word or across a space.
    pub fn gap(&self, next: &Sides, words: bool) -> f64 {
        // White between the extremes on both sides, where both have ink;
        // where they do not meet, as with a quote and a comma, everywhere.
        let inset = |k: usize| (self.rows[k].map(|r| self.hi - r.1), next.rows[k].map(|r| r.0 - next.lo));
        let shared: Vec<(f64, f64)> = (0..ROWS).filter_map(|k| match inset(k) { (Some(a), Some(b)) => Some((a, b)), _ => None }).collect();
        let either: Vec<(f64, f64)> =
            (0..ROWS).filter_map(|k| match inset(k) { (None, None) => None, (a, b) => Some((a.unwrap_or(DEPTH), b.unwrap_or(DEPTH))) }).collect();
        let rows = if shared.len() > 2 { &shared } else { &either };
        let white: f64 = rows.iter().map(|(a, b)| a.min(DEPTH) + b.min(DEPTH)).sum::<f64>() / rows.len().max(1) as f64;
        let even = self.white + next.white - white * if words { 0.5 * SEEN } else { SEEN };
        // Nearest approach, also between a line and the ones beside it.
        let mut near = f64::MAX;
        for k in 0..ROWS {
            for j in k.saturating_sub(3)..(k + 4).min(ROWS) {
                if let (Some(a), Some(b)) = (inset(k).0, inset(j).1) {
                    near = near.min(a + b);
                }
            }
        }
        if near < f64::MAX { even.max(CLEAR - near) } else { even }
    }
}
