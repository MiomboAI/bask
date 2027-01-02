//! Sound from nothing. Every voice is computed from a model of what makes it,
//! laid on the film's timeline, placed in a room and mastered.
//!
//! The input is a list of `em_scene::Cue`; the output is 48 kHz stereo.

pub mod dsp;
mod foley;
mod instrument;
mod knock;
pub mod master;
mod nature;
mod people;
mod score;
mod space;
mod track;

pub use dsp::{Stereo, RATE};
pub use track::Track;

use dsp::*;
use em_base::hash::combine;
use em_base::par;
use em_scene::sound::Voice;
use em_scene::Cue;

/// The finished soundtrack.
pub fn mix(track: &Track) -> Stereo {
    let n = samples(track.seconds);
    let mut music = Stereo::silent(n);
    let mut place = Stereo::silent(n);
    let (mut dry, mut has_music) = (Stereo::silent(n), false);
    let voices = par::map(track.cues.len(), |i| sound(&track.cues[i], track));
    for (c, x) in track.cues.iter().zip(&voices) {
        let at = samples(c.from);
        if let Voice::Music(_) = c.voice {
            has_music = true;
            music.mix(at, x, 1.0);
        } else {
            dry.mix(at, x, 1.0);
            // The further away, the more of what arrives has met a wall.
            place.mix(at, x, if c.voice.lasts() && c.voice.surrounds() { 0.06 } else { 0.25 + 0.55 * c.far });
        }
    }
    let mut out = dry;
    if !track.cues.is_empty() {
        out.mix(0, &track.space().answer(&place), 1.0);
    }
    if has_music {
        // Under other sounds, music steps back a little.
        let step_back = if track.cues.len() > 1 { db(-2.0) } else { 1.0 };
        out.mix(0, &music, 0.8 * step_back);
        out.mix(0, &space::HALL.answer(&music), 0.42 * step_back);
    }
    // Films never start or stop dead, faded or not.
    let ([open, close], end) = (track.fade, track.seconds);
    out.shape(|t| (t / open.max(0.05)).min(1.0) * ((end - t) / close.max(1.1)).clamp(0.0, 1.0).sqrt());
    let (target, boost) = if has_music { (-17.0, 30.0) } else { (-24.0, 10.0) };
    master::master(out, target, boost)
}

/// One cue, dry, starting at its own beginning.
fn sound(c: &Cue, track: &Track) -> Stereo {
    use Voice::*;
    let seed = combine(c.id as u32, (c.id >> 32) as u32);
    let len = c.until.unwrap_or(track.seconds) - c.from;
    let n = samples(len);
    let f = c.force;
    // An event as loud as its force says, wherever it lies in its own scale.
    let event = |x: Vec<f32>| {
        let peak = x.iter().fold(1e-9f32, |m, v| m.max(v.abs()));
        let mut s = Stereo::silent(x.len());
        s.add(0, &x, db(-26.0 + 14.0 * f) / peak, 0.0);
        s
    };
    let mut x = match &c.voice {
        Rain => nature::rain(n, f, seed).level(-34.0 + 12.0 * f),
        Sea => nature::sea(n, f, seed).level(-30.0 + 8.0 * f),
        Wind => nature::wind(n, f, seed).level(-36.0 + 12.0 * f),
        Fire => nature::fire(n, f, seed).level(-33.0 + 6.0 * f),
        Stream => nature::stream(n, f, seed).level(-32.0 + 6.0 * f),
        Birds => nature::birds(n, f, seed),
        Crickets => nature::crickets(n, f, seed),
        Bees => nature::bees(n, f, seed),
        Lark => nature::lark(n, f, seed),
        Thunder => nature::thunder(samples(9.0), f, seed),
        Room => people::room(n, f, seed),
        Cafe => people::cafe(n, f, seed),
        City => people::city(n, f, seed),
        Clock => foley::clock(n, c.every, seed).level(-46.0),
        Steps(s) => foley::steps(n, *s, f, c.every, seed).level(-36.0 + 6.0 * f),
        Pour => foley::pour(n, f, seed).level(-31.0 + 5.0 * f),
        Splash => foley::splash(f, seed).level(-30.0 + 8.0 * f),
        Drip => event(foley::drip(f, seed)),
        Clink(s) => event(foley::clink(*s, f, seed)),
        Knock(k) => {
            let x = knock::knock(k, seed);
            let mut s = Stereo::silent(x.len());
            s.add(0, &x, 1.0, 0.0);
            s
        }
        Page => event(foley::page(seed)),
        Cloth => event(foley::cloth(f, seed)),
        Bell => event(foley::bell(f, seed)),
        Music(m) => {
            let cuts: Vec<f32> = track.cuts.iter().map(|t| t - c.from).filter(|t| *t > 0.5 && *t < len - 0.5).collect();
            let mut s = Stereo::silent(n);
            for p in score::compose(m, len, &cuts, seed) {
                s.mix(0, &instrument::play(p.player, &p.notes, n, seed), 1.0);
            }
            s
        }
    };
    if c.voice.lasts() && !c.voice.beats() && !matches!(c.voice, Music(_)) {
        let (a, b) = (0.35f32.min(len * 0.3), 0.45f32.min(len * 0.3));
        x.shape(|t| ((t / a).clamp(0.0, 1.0) * ((len - t) / b).clamp(0.0, 1.0)).sqrt());
    }
    travel(&mut x, c);
    x
}

/// What distance, direction and walls do to a sound on its way.
fn travel(x: &mut Stereo, c: &Cue) {
    let gain = db(c.gain - 14.0 * c.far - if c.muffled { 5.0 } else { 0.0 });
    let side = c.pan.clamp(-1.0, 1.0);
    for (k, s) in x.sides().into_iter().enumerate() {
        let lean = 1.0 + 0.7 * side * (k as f32 * 2.0 - 1.0);
        let mut air = (c.far > 0.0).then(|| OnePole::new(16_000.0 * (1.0 - c.far) + 1500.0));
        let mut wall = c.muffled.then(|| (Svf::new(420.0, 0.6), OnePole::new(1500.0)));
        for v in s.iter_mut() {
            let mut y = *v;
            if let Some(f) = &mut air {
                y = f.low(y);
            }
            if let Some((a, b)) = &mut wall {
                y = a.low(y) + 0.1 * b.low(y);
            }
            *v = y * gain * lean;
        }
    }
}
