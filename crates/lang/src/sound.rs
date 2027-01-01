//! `sound` and `music`: what is heard. Sounds stand among objects and move
//! with them; an object that makes a noise says so in its own definition.

use crate::args::Cursor;
use crate::ast::{Cmd, Expr, Span, Unit};
use crate::build::Builder;
use crate::error::{err, Result};
use crate::meant::unknown;
use crate::sizes::{self, Measure};
use crate::vista::Wind;
use em_base::V3;
use em_scene::sound::{Chord, Cue, Music, Voice, MOODS, PLAYERS, STUFF, VOICES};

pub const SOUND: &[&str] = &["sound", "music"];

/// Words both statements understand.
const COMMON: &[&str] = &["every", "from", "until", "soft", "loud", "near", "far", "left", "right", "muffled", "outside"];

/// What `sound` can be the sound of.
pub(crate) fn voices() -> impl Iterator<Item = &'static str> {
    VOICES.iter().map(|v| v.0)
}

/// Who plays, and how.
pub(crate) fn music() -> impl Iterator<Item = &'static str> {
    PLAYERS.iter().map(|p| p.0).chain(MOODS.iter().map(|m| m.0)).chain(["tempo"])
}

/// `sound none`: only what the film asks for is heard, not what follows from
/// the things that happen in it.
pub fn silences(c: &Cmd) -> bool {
    c.head == "sound" && matches!(c.args.as_slice(), [a] if matches!(&a.e, Expr::Name(w) if w == "none"))
}

/// What a place sounds like when nothing happens: a room, or the open with its
/// wind, and the sea if there is one.
pub fn air(wind: Option<&Wind>, sea: bool) -> Vec<Cue> {
    let quiet = |voice: Voice, force: f32| Cue { gain: -10.0, force, id: 0x61_6972, ..Cue::new(voice) };
    let Some(wind) = wind else { return vec![quiet(Voice::Room, 0.5)] };
    let mut all = vec![quiet(Voice::Wind, (wind.over_land() / 14.0).min(1.0))];
    if sea {
        let force = (wind.over_land() / 12.0).clamp(0.2, 1.0);
        all.push(Cue { gain: -2.0, id: 0x73_6561, ..quiet(Voice::Sea, force) });
    }
    all
}

fn lookup<T: Clone>(table: &[(&str, T)], w: &str) -> Option<T> {
    table.iter().find(|e| e.0 == w).map(|e| e.1.clone())
}

impl Builder<'_> {
    /// One statement; several times give several cues.
    pub(crate) fn cues(&mut self, c: &Cmd, at: Span, id: u64) -> Result<Vec<Cue>> {
        let mut args = Cursor::new(&c.args);
        let mut voice = (c.head == "music").then(|| Voice::Music(Music::default()));
        let mut cue = Cue::new(Voice::Room);
        let (mut times, mut every) = (vec![], None);
        while let Some(a) = args.next() {
            let w = match &a.e {
                Expr::Name(w) => w,
                Expr::Range(x, y) => {
                    let mut ends = [x, y].map(|e| self.env.value(e, a.span).map(|v| v.num().unwrap_or(0.0)));
                    times.push(std::mem::replace(&mut ends[0], Ok(0.0))?);
                    cue.until = Some(std::mem::replace(&mut ends[1], Ok(0.0))?);
                    continue;
                }
                Expr::Str(s) => {
                    let Some(Voice::Music(m)) = &mut voice else {
                        return err(a.span, "only music takes chords");
                    };
                    for s in s.split_whitespace() {
                        let Some(c) = Chord::parse(s) else {
                            return err(a.span, format!("unknown chord '{s}' (as in Cmaj9, Dm7, F#7sus4, C/E)"));
                        };
                        m.chords.push(c);
                    }
                    continue;
                }
                e => {
                    let v = self.env.value(e, a.span)?;
                    match (v.unit(), v.num()) {
                        (Unit::Time, Some(t)) => times.push(t),
                        (Unit::Percent, Some(p)) => {
                            sizes::check(&c.head, &[p], Measure::PART, None, a.span, false)?;
                            cue.force = p;
                        }
                        (_, Some(db)) => {
                            sizes::check(&c.head, &[db], Measure::LOUDNESS, None, a.span, false)?;
                            cue.gain = db;
                        }
                        _ => return err(a.span, format!("{} takes a time (2s), an amount (60%) or a change of level (-6)", c.head)),
                    }
                    continue;
                }
            };
            if let Some(v) = lookup(VOICES, w).filter(|_| voice.is_none()) {
                voice = Some(v);
                continue;
            }
            match &mut voice {
                Some(Voice::Steps(s) | Voice::Clink(s)) => {
                    if let Some(stuff) = lookup(STUFF, w) {
                        *s = stuff;
                        continue;
                    }
                }
                Some(Voice::Music(m)) => {
                    if let Some(p) = lookup(PLAYERS, w) {
                        m.players.push(p);
                        continue;
                    }
                    if let Some(mood) = lookup(MOODS, w) {
                        m.moods.push(mood);
                        continue;
                    }
                    if w == "tempo" {
                        m.tempo = Some(args.numbers(self, w, a.span)?[0].clamp(30.0, 220.0));
                        continue;
                    }
                }
                _ => {}
            }
            let timed = matches!(args.peek(), Some(Expr::Num(..)));
            match w.as_str() {
                "every" => {
                    let n = args.numbers(self, w, a.span)?[0];
                    sizes::check(w, &[n], Measure::Share, None, a.span, false)?;
                    every = Some(n.max(0.02));
                }
                "tempo" => every = Some(60.0 / args.numbers(self, w, a.span)?[0].max(1.0)),
                "from" if timed => times.push(args.numbers(self, w, a.span)?[0]),
                "to" | "until" if timed => cue.until = Some(args.numbers(self, w, a.span)?[0]),
                // `rain from left`
                "from" => {}
                "soft" => cue.gain -= 7.0,
                "loud" => cue.gain += 6.0,
                "near" => cue.far = 0.0,
                "far" => cue.far = 0.6,
                "left" => cue.pan = -0.7,
                "right" => cue.pan = 0.7,
                "muffled" | "outside" => cue.muffled = true,
                _ => {
                    let own: Vec<&str> = match &voice {
                        Some(Voice::Music(_)) => music().collect(),
                        Some(Voice::Steps(_) | Voice::Clink(_)) => STUFF.iter().map(|s| s.0).collect(),
                        Some(_) => vec![],
                        None => voices().collect(),
                    };
                    return err(a.span, unknown(&c.head, w, own, COMMON.iter().copied()));
                }
            }
        }
        let Some(voice) = voice else {
            let all: Vec<&str> = VOICES.iter().map(|v| v.0).collect();
            return err(at, format!("sound needs a voice: {}", all.join(" ")));
        };
        cue.far = if voice.surrounds() { 0.0f32.max(cue.far - 0.15) } else { cue.far };
        // Part of an object: it sounds from where the object is.
        cue.at = (self.depth > 0 && !voice.surrounds()).then_some(V3::ZERO);
        cue.voice = voice;
        if times.is_empty() {
            times.push(0.0);
        }
        if let Some(step) = every {
            if cue.voice.beats() {
                cue.every = Some(step);
            } else if cue.voice.lasts() {
                return err(at, "every is for clock, steps and what happens once, like drip");
            } else {
                let end = cue.until.take().unwrap_or(self.env.clock.dur);
                let first = times[0];
                times.extend((1..500).map(|k| first + k as f32 * step).take_while(|t| *t < end));
            }
        }
        Ok(times.iter().enumerate().map(|(k, t)| Cue { from: *t, id: id ^ k as u64, ..cue.clone() }).collect())
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_scene::sound::{Cue, Player, Stuff, Voice};

    fn cues(src: &str) -> Vec<Cue> {
        let f = Film::compile(src).unwrap();
        let s = f.stage(0, Cache::default()).unwrap();
        s.sounds()
    }

    #[test]
    fn words_become_cues() {
        let c = cues("shot 4s\n  sound rain 50% -6\n  sound clink glass 1.5s 2s\n  sound pour 1..3s");
        assert_eq!(c.len(), 4);
        assert_eq!((c[0].force, c[0].gain, c[0].from), (0.5, -6.0, 0.0));
        assert_eq!((&c[1].voice, c[1].from, c[2].from), (&Voice::Clink(Stuff::Glass), 1.5, 2.0));
        assert_eq!((c[3].from, c[3].until), (1.0, Some(3.0)));
    }

    #[test]
    fn what_repeats_says_how_often() {
        let c = cues("shot 2s\n  sound drip every .5s from .3s\n  sound clock tempo 120 quiet");
        let drips: Vec<f32> = c.iter().filter(|c| c.voice == Voice::Drip).map(|c| c.from).collect();
        assert!(drips.iter().zip([0.3, 0.8, 1.3, 1.8]).all(|(a, b)| (a - b).abs() < 1e-4) && drips.len() == 4, "{drips:?}");
        let clock = c.iter().find(|c| c.voice == Voice::Clock).unwrap();
        assert_eq!((clock.every, clock.gain), (Some(0.5), -7.0));
        assert!(Film::compile("sound rain every 1s").unwrap().stage(0, Cache::default()).is_err());
    }

    #[test]
    fn music_takes_players_mood_and_chords() {
        let c = cues("music bells sad tempo 80 \"Am F C/E G\"\nball 3");
        let Voice::Music(m) = &c[0].voice else { panic!() };
        assert_eq!((m.players.as_slice(), m.tempo, m.chords.len()), ([Player::Bells].as_slice(), Some(80.0), 4));
        assert!(Film::compile("music \"Hx\"").unwrap().stage(0, Cache::default()).is_err());
    }

    #[test]
    fn objects_carry_their_sounds() {
        // To the left of a camera that looks at the origin from the front.
        let c = cues("def hearth\n  box 20\n  sound fire\nshot 2s\n  hearth at -300,0\n  camera from 0,20,200 to 0,0,0");
        assert!(c[0].voice == Voice::Fire && c[0].pan < -0.4 && c[0].far > 0.15, "{:?}", c[0]);
    }

    #[test]
    fn a_place_is_never_quite_silent_unless_told_to_be() {
        let voices = |src: &str| cues(src).into_iter().map(|c| c.voice).collect::<Vec<_>>();
        assert_eq!(voices("ball 3"), [Voice::Room]);
        assert_eq!(voices("sun golden\nball 3"), [Voice::Wind]);
        assert_eq!(voices("sea\nsun golden\nball 3"), [Voice::Wind, Voice::Sea]);
        assert_eq!(voices("ground grass lake\nsun golden\nball 3"), [Voice::Wind], "surf on a lake");
        assert_eq!(voices("sound rain\nball 3"), [Voice::Rain]);
        assert_eq!(voices("sound none\nball 3"), []);
        let breeze = |w: &str| cues(&format!("sun golden\nwind {w}\nball 3"))[0].force;
        assert!(breeze("strong") > breeze("calm") + 0.5);
    }
}
