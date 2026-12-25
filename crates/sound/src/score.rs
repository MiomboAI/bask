//! Writing music by rule: harmony from the mood, voices that move as little
//! as they can, a melody grown from one short motif, and a tempo adjusted so
//! that the picture's cuts fall on beats and the last chord rings out.

use em_base::hash::{combine, Rng};
use em_scene::sound::{Chord, Mood, Music, Player};

#[derive(Clone, Debug)]
pub struct Note {
    /// Seconds.
    pub at: f32,
    pub len: f32,
    /// MIDI key number; 69 is A at 440 Hz.
    pub key: i32,
    /// 0 to 1.
    pub force: f32,
}

pub struct Part {
    pub player: Player,
    pub notes: Vec<Note>,
}

#[derive(Copy, Clone)]
struct Style {
    tempo: f32,
    /// Progressions in C, one chord per bar; the first chord is home.
    progressions: &'static [&'static str],
    /// Semitones the key may be moved.
    keys: [i32; 2],
    /// How often the melody plays, 0 to 1.
    talk: f32,
    major: bool,
}

fn style(m: Mood) -> Style {
    match m {
        Mood::Calm => Style {
            tempo: 66.0,
            progressions: &["Cmaj9 Am7 Fmaj9 G6", "Fmaj7 C/E Dm9 Cadd9", "Cadd9 Em7 Fmaj9 Fmaj7"],
            keys: [-5, 3],
            talk: 0.45,
            major: true,
        },
        Mood::Sad => Style {
            tempo: 58.0,
            progressions: &["Am9 Fmaj7 Cadd9 Em7", "Am Em/G Fmaj7 Dm9", "Am9 Dm9 Fmaj7 Esus4"],
            keys: [-4, 5],
            talk: 0.5,
            major: false,
        },
        Mood::Hopeful => Style {
            tempo: 76.0,
            progressions: &["Cadd9 G/B Am7 Fmaj7", "C Em7 F Gsus4", "F G Am7 C/E"],
            keys: [-3, 4],
            talk: 0.65,
            major: true,
        },
        Mood::Dark => Style {
            tempo: 54.0,
            progressions: &["Am Fmaj7 Dm6 E7b9", "Am9 Bbmaj7 Am9 Gm9", "Am Am/G Fmaj7 Bdim"],
            keys: [-6, 2],
            talk: 0.3,
            major: false,
        },
        Mood::Warm => Style {
            tempo: 72.0,
            progressions: &["Cmaj9 A7 Dm9 G13", "Fmaj9 E7 Am9 C9", "Cmaj9 Em7 Dm9 G9sus4"],
            keys: [-5, 3],
            talk: 0.6,
            major: true,
        },
        Mood::Playful => Style {
            tempo: 104.0,
            progressions: &["C6 Am7 Dm7 G7", "C E7 F G7", "Cmaj7 C6 Dm7 G13"],
            keys: [-3, 5],
            talk: 0.75,
            major: true,
        },
    }
}

const BEATS: usize = 4;

/// Bars on the timeline: `bars` equal bars from `start`, the last one held.
struct Grid {
    start: f32,
    beat: f32,
    bars: usize,
}

/// Shift the start a little and bend the tempo by up to a tenth so that cuts
/// land on beats, best on bars, and the final chord has time to fade.
fn grid(tempo: f32, seconds: f32, cuts: &[f32]) -> Grid {
    let mut best = (f32::INFINITY, Grid { start: 0.0, beat: 60.0 / tempo, bars: 1 });
    for (k, s) in (-20..=24).flat_map(|k| (1..=12).map(move |s| (k, s))) {
        let start = (s as f32 * 0.07).min(seconds * 0.1);
        let beat = 60.0 / (tempo * (1.0 + k as f32 * 0.005));
        let bar = beat * BEATS as f32;
        let bars = (((seconds - start - 2.6) / bar).floor() as usize + 1).max(1);
        let ring = seconds - start - (bars - 1) as f32 * bar;
        let off = |t: f32, unit: f32| {
            let x = (t - start) / unit;
            (x - x.round()).abs() * unit
        };
        let miss: f32 = cuts.iter().map(|c| off(*c, beat) + 0.1 * off(*c, bar).min(0.2)).sum::<f32>() / cuts.len().max(1) as f32;
        let cost = 9.0 * miss + (k as f32 * 0.01).abs() + 0.1 * start + 0.08 * (ring - 3.6).abs();
        if cost < best.0 {
            best = (cost, Grid { start, beat, bars });
        }
    }
    best.1
}

/// The nearest key to `near` that has pitch class `class`.
fn nearest(class: i32, near: i32) -> i32 {
    near + (class - near + 6).rem_euclid(12) - 6
}

/// Inner voices of each chord, moving as little as possible from the last.
fn voicings(chords: &[Chord], center: i32) -> Vec<Vec<i32>> {
    let mut last = vec![center - 5, center, center + 4];
    chords
        .iter()
        .map(|c| {
            // The bass plays the root; colour comes from third, seventh, ninth.
            let mut classes: Vec<i32> = c.tones.iter().filter(|t| **t != 0 || c.tones.len() < 4).map(|t| (c.root + t) % 12).collect();
            classes.truncate(4);
            let mut free = last.clone();
            let mut v: Vec<i32> = classes
                .iter()
                .map(|class| {
                    let i = (0..free.len()).min_by_key(|&i| (nearest(*class, free[i]) - free[i]).abs()).unwrap_or(0);
                    let from = if free.is_empty() { center } else { free.remove(i) };
                    let k = nearest(*class, from);
                    if k > center + 9 { k - 12 } else if k < center - 9 { k + 12 } else { k }
                })
                .collect();
            v.sort();
            v.dedup();
            last = v.clone();
            v
        })
        .collect()
}

/// Loudness over the whole piece: begin low, peak past the middle, let go.
fn arc(u: f32) -> f32 {
    let up = (u / 0.62).min(1.0);
    let down = ((u - 0.62) / 0.38).max(0.0);
    0.42 + 0.38 * up * up * (3.0 - 2.0 * up) - 0.34 * down * down
}

/// Several moods share the harmony of the first and the average pace.
fn blend(moods: &[Mood]) -> Style {
    let all: Vec<Style> = if moods.is_empty() { vec![style(Mood::Calm)] } else { moods.iter().map(|m| style(*m)).collect() };
    let mean = |f: fn(&Style) -> f32| all.iter().map(f).sum::<f32>() / all.len() as f32;
    let (tempo, talk) = (mean(|s| s.tempo), mean(|s| s.talk));
    Style { tempo, talk, ..all[0] }
}

pub fn compose(m: &Music, seconds: f32, cuts: &[f32], seed: u32) -> Vec<Part> {
    let st = blend(&m.moods);
    let mut rng = Rng::new(combine(seed, 0x5c0e));
    let shift = if m.chords.is_empty() { rng.range(st.keys[0] as f32, st.keys[1] as f32 + 0.99).floor() as i32 } else { 0 };
    let cycle: Vec<Chord> = if m.chords.is_empty() {
        let text = st.progressions[(rng.u32() as usize) % st.progressions.len()];
        let raise = |c: Chord| Chord { root: (c.root + shift).rem_euclid(12), bass: (c.bass + shift).rem_euclid(12), ..c };
        text.split(' ').map(|s| raise(Chord::parse(s).expect("own progressions are valid"))).collect()
    } else {
        m.chords.clone()
    };
    let g = grid(m.tempo.unwrap_or(st.tempo), seconds, cuts);
    // End at home, wherever the cycle happens to stand.
    let chords: Vec<Chord> = (0..g.bars).map(|b| cycle[if b + 1 == g.bars { 0 } else { b % cycle.len() }].clone()).collect();
    let home = cycle[0].root;
    let scale: Vec<i32> = if st.major { [0, 2, 4, 5, 7, 9, 11] } else { [0, 2, 3, 5, 7, 8, 10] }.iter().map(|s| (s + home) % 12).collect();
    let players = if m.players.is_empty() { vec![Player::Piano, Player::Strings] } else { m.players.clone() };
    // The first of these that is present sings.
    let order = [Player::Piano, Player::Bells, Player::Guitar, Player::Strings];
    let singer = order.into_iter().find(|p| players.contains(p));
    let ctx = Ctx { g: &g, chords: &chords, seconds };
    players
        .iter()
        .map(|&player| {
            let mut rng = Rng::new(combine(seed, player as u32 + 11));
            let alone = players[0] == player;
            let mut notes = match player {
                Player::Piano => ctx.broken(&voicings(&chords, 60), [36, 47], 0.85, &mut rng),
                Player::Guitar => ctx.broken(&voicings(&chords, 58), [40, 51], 0.95, &mut rng),
                Player::Strings => ctx.held(&voicings(&chords, 62), if alone { 0 } else { g.bars / 4 }),
                Player::Bass => ctx.walk(&mut rng),
                Player::Bells => ctx.sparkle(&voicings(&chords, 86), &mut rng),
            };
            if singer == Some(player) {
                let top = if player == Player::Bells { 86 } else { 75 };
                notes.extend(ctx.melody(&scale, top, st.talk, &mut Rng::new(combine(seed, 0x3e1))));
            }
            notes.retain(|n| n.at < seconds - 0.2);
            Part { player, notes }
        })
        .collect()
}

struct Ctx<'a> {
    g: &'a Grid,
    chords: &'a [Chord],
    seconds: f32,
}

impl Ctx<'_> {
    /// Time of a beat, with the small delays of a person at ease: the end of
    /// each phrase leans back, bar lines stay where the picture expects them.
    fn time(&self, bar: usize, beat: f32) -> f32 {
        let phrase_end = if bar % 4 == 3 { 0.05 } else { 0.015 };
        let lean = phrase_end * (beat / BEATS as f32 * std::f32::consts::PI).sin();
        self.g.start + (bar * BEATS) as f32 * self.g.beat + (beat + lean) * self.g.beat
    }
    fn arc(&self, bar: usize) -> f32 {
        arc(bar as f32 / self.g.bars.max(2) as f32)
    }
    fn last(&self, bar: usize) -> bool {
        bar + 1 == self.g.bars
    }

    /// Left hand and inner voices: rolled chords at first, then flowing eighths.
    fn broken(&self, inner: &[Vec<i32>], low: [i32; 2], push: f32, rng: &mut Rng) -> Vec<Note> {
        let mut out = vec![];
        for (b, c) in self.chords.iter().enumerate() {
            let v = &inner[b];
            let level = self.arc(b) * push;
            let bar = self.g.beat * BEATS as f32;
            let bass = nearest(c.bass, (low[0] + low[1]) / 2 + 1);
            let fifth = nearest((c.root + 7) % 12, bass + 8);
            let mut put = |beat: f32, key: i32, f: f32, len: f32| {
                let at = self.time(b, beat) + rng.range(-0.007, 0.009);
                out.push(Note { at: at.max(0.0), len, key, force: (level * f * rng.range(0.9, 1.08)).clamp(0.05, 1.0) });
            };
            if self.last(b) {
                // The end: everything once, slowly rolled, left to ring.
                let rest = self.seconds - self.time(b, 0.0);
                for (i, k) in [bass, fifth].iter().chain(v).enumerate() {
                    put(i as f32 * 0.085, *k, 0.9 - 0.06 * i as f32, rest);
                }
                continue;
            }
            put(0.0, bass, 1.0, bar);
            let flowing = b >= 2 && self.g.bars > 4 || b >= self.g.bars / 2;
            if flowing {
                let line = [fifth, v[0], v[1 % v.len()], v[2 % v.len()], v[1 % v.len()], v[v.len() - 1], v[1 % v.len()]];
                for (i, k) in line.iter().enumerate() {
                    let beat = 0.5 + i as f32 * 0.5;
                    let accent = if i % 2 == 1 { 0.74 } else { 0.6 };
                    put(beat, *k, accent, bar - beat * self.g.beat);
                }
            } else {
                for (i, k) in v.iter().enumerate() {
                    put(1.0 + i as f32 * 0.03, *k, 0.62, bar - self.g.beat);
                }
                put(3.0, v[v.len() - 1], 0.5, self.g.beat);
            }
        }
        out
    }

    fn held(&self, inner: &[Vec<i32>], enter: usize) -> Vec<Note> {
        let mut out = vec![];
        let bar = self.g.beat * BEATS as f32;
        for (b, c) in self.chords.iter().enumerate().skip(enter) {
            let len = if self.last(b) { self.seconds - self.time(b, 0.0) } else { bar };
            let swell = ((b - enter) as f32 / 3.0 + 0.45).min(1.0);
            let force = self.arc(b) * swell;
            let at = self.time(b, 0.0);
            out.push(Note { at, len, key: nearest(c.bass, 46), force });
            out.extend(inner[b].iter().map(|k| Note { at, len, key: *k, force: force * 0.85 }));
        }
        out
    }

    fn walk(&self, rng: &mut Rng) -> Vec<Note> {
        let mut out = vec![];
        let mut put = |at: f32, key: i32, force: f32, len: f32| out.push(Note { at: at + rng.range(0.0, 0.012), len, key, force });
        for (b, c) in self.chords.iter().enumerate() {
            let root = nearest(c.bass, 34);
            let f = self.arc(b);
            put(self.time(b, 0.0), root, f, self.g.beat * 2.6);
            if !self.last(b) {
                let next = nearest(self.chords[b + 1].bass, 34);
                put(self.time(b, 2.5), nearest((c.root + 7) % 12, root + 3), f * 0.6, self.g.beat);
                if b % 2 == 1 {
                    put(self.time(b, 3.5), next + if next > root { -1 } else { 1 }, f * 0.5, self.g.beat * 0.5);
                }
            }
        }
        out
    }

    fn sparkle(&self, inner: &[Vec<i32>], rng: &mut Rng) -> Vec<Note> {
        let mut out = vec![];
        for (b, v) in inner.iter().enumerate() {
            for beat in [0.0, 1.5, 3.0] {
                if self.last(b) && beat > 0.0 || rng.f() > if beat == 0.0 { 0.8 } else { 0.4 } {
                    continue;
                }
                let key = v[(rng.u32() as usize) % v.len()];
                out.push(Note { at: self.time(b, beat), len: 3.0, key, force: self.arc(b) * rng.range(0.5, 0.8) });
            }
        }
        out
    }

    /// One motif, varied: repeated on the next chord, answered, left out.
    fn melody(&self, scale: &[i32], top: i32, talk: f32, rng: &mut Rng) -> Vec<Note> {
        const RHYTHMS: [&[f32]; 6] =
            [&[0.0, 1.5, 2.0], &[1.0, 1.5, 3.0], &[0.5, 1.0, 2.5], &[0.0, 1.0, 1.5, 2.5], &[2.0, 2.5, 3.0], &[0.0, 2.0]];
        let pick = |rng: &mut Rng| RHYTHMS[(rng.u32() as usize) % RHYTHMS.len()];
        let (a, answer) = (pick(rng), pick(rng));
        let steps: Vec<i32> = (0..4).map(|_| [-2, -1, -1, 1, 1, 2, 3][(rng.u32() % 7) as usize]).collect();
        let mut out: Vec<Note> = vec![];
        let mut key = top - 3;
        for (b, c) in self.chords.iter().enumerate() {
            if b < 2.min(self.g.bars / 3) || self.last(b) {
                continue;
            }
            let turn = b % 4;
            // Room to breathe: the fourth bar often rests.
            if rng.f() > if turn == 3 { talk * 0.55 } else { talk + 0.3 } {
                continue;
            }
            let (rhythm, sign) = if turn == 2 { (answer, -1) } else { (a, 1) };
            for (i, beat) in rhythm.iter().enumerate() {
                let strong = beat.fract() == 0.0;
                let want = key + sign * steps[i % 4] * if strong { 1 } else { 2 };
                // Long and accented notes belong to the chord, others to the scale.
                let classes: Vec<i32> = if strong || i + 1 == rhythm.len() {
                    c.tones.iter().map(|t| (c.root + t) % 12).collect()
                } else {
                    scale.to_vec()
                };
                key = classes.iter().map(|k| nearest(*k, want)).min_by_key(|k| ((k - want).abs(), *k)).unwrap_or(want);
                if key > top + 6 {
                    key -= 12;
                } else if key < top - 11 {
                    key += 12;
                }
                let until = rhythm.get(i + 1).copied().unwrap_or(BEATS as f32 + 0.5);
                let shape = 0.85 + 0.2 * (i as f32 / rhythm.len() as f32 * std::f32::consts::PI).sin();
                out.push(Note {
                    at: self.time(b, *beat) + rng.range(-0.004, 0.018),
                    len: (until - beat) * self.g.beat * 1.05,
                    key,
                    force: (self.arc(b) * 1.12 * shape * rng.range(0.93, 1.07)).min(1.0),
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_fall_on_beats_and_the_end_rings() {
        let g = grid(66.0, 24.0, &[6.0, 13.0, 19.0]);
        for c in [6.0f32, 13.0, 19.0] {
            let x = (c - g.start) / g.beat;
            assert!((x - x.round()).abs() * g.beat < 0.14, "cut {c} misses by {}", (x - x.round()) * g.beat);
        }
        let last = g.start + ((g.bars - 1) * BEATS) as f32 * g.beat;
        assert!((2.4..7.0).contains(&(24.0 - last)));
    }

    #[test]
    fn voices_move_little_and_stay_in_range() {
        let c: Vec<Chord> = "Cmaj9 A7 Dm9 G13".split(' ').map(|s| Chord::parse(s).unwrap()).collect();
        let v = voicings(&c, 60);
        assert!(v.iter().flatten().all(|k| (48..73).contains(k)));
        for w in v.windows(2) {
            let mean = |v: &Vec<i32>| v.iter().sum::<i32>() as f32 / v.len() as f32;
            assert!((mean(&w[0]) - mean(&w[1])).abs() < 4.0);
        }
    }

    #[test]
    fn a_piece_is_reproducible_and_fits() {
        let m = Music::default();
        let (a, b) = (compose(&m, 20.0, &[], 1), compose(&m, 20.0, &[], 1));
        assert_eq!(a[0].notes.len(), b[0].notes.len());
        assert!(a.iter().flat_map(|p| &p.notes).all(|n| n.at < 20.0 && (24..100).contains(&n.key)));
        assert!(a[0].notes.len() > 20);
    }
}
