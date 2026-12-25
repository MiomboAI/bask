//! Where the time goes, in wall and processor seconds. Processor time is the
//! number to compare on a shared machine.

use std::time::Instant;

/// Processor seconds used by this process so far, all threads.
pub fn cpu() -> f32 {
    let s = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let after = s.rsplit(')').next().unwrap_or("");
    let f: Vec<f32> = after.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    // Fields 14 and 15 of the file, counted from after the name and state.
    if f.len() > 12 { (f[10] + f[11]) / 100.0 } else { 0.0 }
}

/// Accumulates time per named stage.
#[derive(Default)]
pub struct Clock {
    stages: Vec<(&'static str, f32, f32)>,
}

impl Clock {
    pub fn time<T>(&mut self, name: &'static str, f: impl FnOnce() -> T) -> T {
        let (w, c) = (Instant::now(), cpu());
        let out = f();
        let (w, c) = (w.elapsed().as_secs_f32(), cpu() - c);
        match self.stages.iter_mut().find(|s| s.0 == name) {
            Some(s) => (s.1, s.2) = (s.1 + w, s.2 + c),
            None => self.stages.push((name, w, c)),
        }
        out
    }
    /// `trace 0.41 s (3.2 cpu)` per stage, divided by `n` frames.
    pub fn summary(&self, n: usize) -> String {
        let n = n.max(1) as f32;
        let one = |s: &(&str, f32, f32)| format!("{} {:.3} s ({:.2} cpu)", s.0, s.1 / n, s.2 / n);
        self.stages.iter().map(one).collect::<Vec<_>>().join(", ")
    }
    pub fn cpu(&self, name: &str) -> f32 {
        self.stages.iter().find(|s| s.0 == name).map_or(0.0, |s| s.2)
    }
}
