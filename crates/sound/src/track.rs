//! The film's timeline of cues, assembled shot by shot.

use crate::space::{Space, CAFE, OPEN, ROOM};
use em_scene::sound::Voice;
use em_scene::Cue;

/// A lasting sound reaches this far over a cut, so scenes flow together.
const OVERLAP: f32 = 0.2;

#[derive(Default)]
pub struct Track {
    /// In film time.
    pub cues: Vec<Cue>,
    pub seconds: f32,
    /// Moments where one shot ends and the next begins.
    pub cuts: Vec<f32>,
    /// Seconds in which the whole comes out of silence, and goes back to it.
    pub fade: [f32; 2],
}

impl Track {
    /// Append a shot of `seconds` with its cues in shot time.
    pub fn shot(&mut self, seconds: f32, cues: Vec<Cue>) {
        let (start, end) = (self.seconds, self.seconds + seconds);
        if start > 0.0 {
            self.cuts.push(start);
        }
        for mut c in cues {
            let whole = c.from <= 0.0;
            c.from += start;
            if !c.voice.lasts() {
                self.cues.push(c);
                continue;
            }
            let to_end = c.until.is_none();
            c.until = Some(c.until.map_or(end + OVERLAP, |u| (start + u).min(end + OVERLAP)));
            if whole {
                // The same sound in the shot before simply goes on.
                let same = |o: &&mut Cue| o.id == c.id && o.voice == c.voice && o.until.is_some_and(|u| u >= start);
                if let Some(o) = self.cues.iter_mut().rev().find(same) {
                    o.until = c.until;
                    continue;
                }
                c.from = (start - OVERLAP).max(0.0);
            }
            if !to_end || c.until > Some(c.from + 0.05) {
                self.cues.push(c);
            }
        }
        self.seconds = end;
    }

    /// Close the timeline: nothing lasts beyond the picture.
    pub fn finish(mut self) -> Track {
        for c in &mut self.cues {
            c.until = c.until.map(|u| u.min(self.seconds));
        }
        self.cues.retain(|c| c.from < self.seconds);
        self
    }

    /// The space the sounds are in, judging by what can be heard.
    pub(crate) fn space(&self) -> &'static Space {
        if self.cues.iter().any(|c| c.voice == Voice::Cafe) {
            &CAFE
        } else if self.cues.iter().any(|c| c.voice.outdoors() && !c.muffled) {
            &OPEN
        } else {
            &ROOM
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_bed_runs_over_the_cut() {
        let bed = Cue { id: 7, ..Cue::new(Voice::Rain) };
        let hit = Cue { id: 8, from: 1.0, ..Cue::new(Voice::Drip) };
        let mut t = Track::default();
        t.shot(3.0, vec![bed.clone()]);
        t.shot(2.0, vec![bed, hit]);
        let t = t.finish();
        assert_eq!(t.cues.len(), 2);
        assert_eq!((t.cues[0].from, t.cues[0].until), (0.0, Some(5.0)));
        assert_eq!(t.cues[1].from, 4.0);
        assert_eq!(t.cuts, [3.0]);
    }
}
