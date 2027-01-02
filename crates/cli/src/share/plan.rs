//! Piece splitting, progress pacing across several machines, and end-of-run speed estimates.

use std::ops::Range;

/// Minimum frames per split piece (smaller pieces pay too much in run-up frames).
const MIN_PIECE: usize = 16;
/// Default maximum frames per piece; grows only for long films.
const BASE_PIECE: usize = 24;
/// Above roughly this many pieces, let pieces grow so per-piece overhead stays small.
const MAX_PIECES: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub index: usize,
    pub shot: usize,
    pub frames: Range<usize>,
}

impl Piece {
    pub fn len(&self) -> usize {
        self.frames.end.saturating_sub(self.frames.start)
    }

    pub fn file_name(&self, deep: bool) -> String {
        let ext = if deep { "em16" } else { "em8" };
        format!("s{:03}_{:06}_{:06}.{ext}", self.shot + 1, self.frames.start, self.frames.end)
    }
}

/// Split a single shot into pieces, given total frames of the film.
pub fn split_one(shot: usize, range: Range<usize>, is_flight: bool, total: usize) -> Vec<Piece> {
    let max_chunk = (total / MAX_PIECES).max(BASE_PIECE);
    let n = range.end.saturating_sub(range.start);
    if n == 0 {
        return vec![];
    }
    let k = if is_flight || n < MIN_PIECE * 2 {
        1
    } else {
        (n / MIN_PIECE).min(n.div_ceil(max_chunk)).max(1)
    };
    let (base, rem) = (n / k, n % k);
    let mut at = range.start;
    (0..k)
        .map(|i| {
            let len = base + usize::from(i < rem);
            let p = Piece { index: i, shot, frames: at..at + len };
            at += len;
            p
        })
        .collect()
}

/// Split requested shots into pieces: by shot, then 16 to 24 frames (larger only for long films).
/// A `flight` shot stays in one piece because all its frames share one trace.
pub fn split(shots: &[(usize, Range<usize>, bool)]) -> Vec<Piece> {
    let total: usize = shots.iter().map(|(_, r, _)| r.end.saturating_sub(r.start)).sum();
    let mut out = vec![];
    for (shot, range, is_flight) in shots {
        for mut p in split_one(*shot, range.clone(), *is_flight, total) {
            p.index = out.len();
            out.push(p);
        }
    }
    out
}

/// Multi-machine progress reporter matching `clock::Pace` wording and cadence.
pub struct Progress {
    resumed: usize,
    all: usize,
    first: Option<(usize, f32)>,
    told: Option<f32>,
}

impl Progress {
    pub fn new(resumed: usize, all: usize) -> Progress {
        Progress { resumed, all, first: None, told: None }
    }

    /// Returns a progress line from the third newly-rendered frame on, then every 30 s.
    pub fn after(&mut self, done: usize, now: f32, hosts: &[&str]) -> Option<String> {
        let newly = done.saturating_sub(self.resumed);
        if newly >= 1 && self.first.is_none() {
            self.first = Some((newly, now));
        }
        if done < 3 || done >= self.all || newly < 2 || self.told.is_some_and(|t| now - t < 30.0) {
            return None;
        }
        let (f0, t0) = self.first?;
        let elapsed = if newly > f0 && now > t0 { now - t0 } else { now };
        let rate_frames = if newly > f0 && now > t0 { newly - f0 } else { newly };
        if elapsed <= 0.0 || rate_frames == 0 {
            return None;
        }
        self.told = Some(now);
        let left = elapsed / rate_frames as f32 * (self.all - done) as f32;
        let left = match left {
            s if s < 95.0 => format!("{:.0} seconds", (s / 10.0).ceil() * 10.0),
            s if s < 5700.0 => format!("{:.0} minutes", (s / 60.0).round().max(2.0)),
            s => format!("{:.1} hours", s / 3600.0),
        };
        let on = if hosts.is_empty() { String::new() } else { format!(", on {}", hosts.join(", ")) };
        Some(format!("frame {done} of {}, about {left} left{on}", self.all))
    }
}

#[derive(Clone, Debug)]
pub struct MachineStat {
    pub name: String,
    pub frames: usize,
    pub seconds: f32,
    pub alive: bool,
}

/// Estimated speedup compared with the quickest participating machine rendering alone.
pub fn estimated_quicker(stats: &[MachineStat], wall: f32) -> Option<f32> {
    if wall <= 0.0 {
        return None;
    }
    let rendered: usize = stats.iter().map(|m| m.frames).sum();
    if rendered == 0 {
        return None;
    }
    let best_spf = stats
        .iter()
        .filter(|m| m.frames > 0 && m.seconds > 0.0)
        .map(|m| m.seconds / m.frames as f32)
        .fold(f32::INFINITY, f32::min);
    if !best_spf.is_finite() {
        return None;
    }
    Some(best_spf * rendered as f32 / wall)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_stay_between_16_and_24_unless_film_is_long() {
        for n in [32, 33, 47, 48, 49, 64, 72, 73, 96, 120, 240, 480] {
            let ps = split(&[(0, 0..n, false)]);
            assert_eq!(ps.iter().map(Piece::len).sum::<usize>(), n);
            assert!(ps.iter().all(|p| (16..=24).contains(&p.len())), "n={n}: {:?}", ps.iter().map(Piece::len).collect::<Vec<_>>());
        }
        // Short shots stay whole so they do not pay run-up overhead on tiny pieces.
        for n in [1, 10, 16, 24, 31] {
            let ps = split(&[(0, 0..n, false)]);
            assert_eq!(ps.len(), 1, "n={n}");
            assert_eq!(ps[0].frames, 0..n);
        }
        // 96 frames splits into four even pieces of 24.
        let p96 = split(&[(0, 0..96, false)]);
        assert_eq!(p96.iter().map(Piece::len).collect::<Vec<_>>(), [24, 24, 24, 24]);
        // Long films allow larger pieces.
        let long = split(&[(0, 0..2400, false)]);
        assert_eq!(long.len(), 40);
        assert!(long.iter().all(|p| p.len() == 60));
        // Flight shots stay in one piece.
        assert_eq!(split(&[(0, 0..96, true)]).len(), 1);
    }

    #[test]
    fn progress_and_speedup_format_cleanly() {
        let mut p = Progress::new(0, 480);
        assert_eq!(p.after(1, 5.0, &["studio", "here"]), None);
        assert_eq!(p.after(2, 10.0, &["studio", "here"]), None);
        let msg = p.after(96, 180.0, &["studio", "attic", "here"]).unwrap();
        assert_eq!(msg, "frame 96 of 480, about 12 minutes left, on studio, attic, here");
        // Suppressed within 30 s.
        assert_eq!(p.after(100, 195.0, &["studio", "attic", "here"]), None);

        let stats = vec![
            MachineStat { name: "studio".into(), frames: 48, seconds: 10.0, alive: true },
            MachineStat { name: "attic".into(), frames: 48, seconds: 10.0, alive: true },
        ];
        let q = estimated_quicker(&stats, 10.5).unwrap();
        assert!((q - 20.0 / 10.5).abs() < 1e-4, "{q}");
    }
}
