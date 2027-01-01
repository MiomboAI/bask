//! Where the time goes, in wall and processor seconds. Processor time is the
//! number to compare on a shared machine.

use std::sync::Mutex;
use std::time::Instant;

/// Processor seconds used by this process so far, all threads, where the system
/// has a file that tells; zero where it has none.
pub fn cpu() -> f32 {
    let s = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let after = s.rsplit(')').next().unwrap_or("");
    let f: Vec<f32> = after.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    // Fields 14 and 15 of the file, counted from after the name and state.
    if f.len() > 12 { (f[10] + f[11]) / 100.0 } else { 0.0 }
}

/// Tells now and then how far a render is and how long the rest takes, going by the frames
/// before. All times are seconds since it began.
#[derive(Default)]
pub struct Pace {
    /// When the first frame was there. What is made once for all of them is not counted after it.
    first: f32,
    told: Option<f32>,
}

impl Pace {
    /// From the third frame on, and then twice a minute.
    pub fn after(&mut self, done: usize, all: usize, now: f32) -> Option<String> {
        if done <= 1 {
            self.first = now;
        }
        if done < 3 || done >= all || self.told.is_some_and(|t| now - t < 30.0) {
            return None;
        }
        self.told = Some(now);
        let left = (now - self.first) / (done - 1) as f32 * (all - done) as f32;
        let left = match left {
            s if s < 95.0 => format!("{:.0} seconds", (s / 10.0).ceil() * 10.0),
            s if s < 5700.0 => format!("{:.0} minutes", (s / 60.0).round().max(2.0)),
            s => format!("{:.1} hours", s / 3600.0),
        };
        Some(format!("frame {done} of {all}, about {left} left"))
    }
}

/// Accumulates time per named stage, from any thread.
#[derive(Default)]
pub struct Clock {
    stages: Mutex<Vec<(&'static str, f32, f32)>>,
    /// Held during a stage when no other may run beside it.
    turn: Option<Mutex<()>>,
}

impl Clock {
    /// Stages wait for one another, so that the processor time of each can be
    /// told.
    pub fn apart() -> Clock {
        Clock { turn: Some(Mutex::default()), ..Clock::default() }
    }

    pub fn time<T>(&self, name: &'static str, f: impl FnOnce() -> T) -> T {
        let turn = self.turn.as_ref().map(|t| t.lock().unwrap());
        let (w, c) = (Instant::now(), cpu());
        let out = f();
        let (w, c) = (w.elapsed().as_secs_f32(), cpu() - c);
        drop(turn);
        let mut stages = self.stages.lock().unwrap();
        match stages.iter_mut().find(|s| s.0 == name) {
            Some(s) => (s.1, s.2) = (s.1 + w, s.2 + c),
            None => stages.push((name, w, c)),
        }
        out
    }

    /// `trace 0.41 s` per stage, divided by `n` frames; with processor time
    /// where it can be told.
    pub fn summary(&self, n: usize) -> String {
        let n = n.max(1) as f32;
        let whole = cpu();
        let own = |c: f32| if self.turn.is_some() && whole > 0.0 { format!(" ({:.2} cpu)", c / n) } else { String::new() };
        let stages = self.stages.lock().unwrap();
        let mut all: Vec<String> = stages.iter().map(|s| format!("{} {:.3} s{}", s.0, s.1 / n, own(s.2))).collect();
        if whole > 0.0 {
            all.push(format!("{:.2} processor seconds in all", whole / n));
        }
        all.join(", ")
    }

    pub fn cpu(&self, name: &str) -> f32 {
        self.stages.lock().unwrap().iter().find(|s| s.0 == name).map_or(0.0, |s| s.2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first frame has the making of the scene in it, here 60 s of it.
    #[test]
    fn a_render_says_how_long_the_rest_takes() {
        let mut pace = Pace::default();
        let told: Vec<_> = (1..=144).filter_map(|n| pace.after(n, 144, 60.0 + 5.0 * n as f32)).collect();
        assert_eq!(told[0], "frame 3 of 144, about 12 minutes left");
        assert_eq!(told[1], "frame 9 of 144, about 11 minutes left");
        assert_eq!(told.last().unwrap(), "frame 141 of 144, about 20 seconds left");
        assert!(told.len() < 26, "{}", told.len());
        assert_eq!(Pace::default().after(1, 2, 9.0).or(Pace::default().after(2, 2, 9.0)), None);
    }
}
