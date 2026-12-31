//! The soundtrack: joined to a rendered film, or alone with `em hear`.

use crate::answer::{Answer, End};
use crate::args::Args;
use crate::encode::Format;
use crate::phrase::short;
use crate::source::Source;
use em_lang::Cache;
use em_scene::sound::Voice;
use em_sound::{mix, Stereo, Track, RATE};
use std::io::Write;
use std::process::{Command, Stdio};

/// Add the soundtrack to the video file `path`, leaving the picture as it is.
pub fn join(path: &str, format: &Format, track: Track) -> Result<(), String> {
    if track.cues.is_empty() {
        return Ok(());
    }
    let sound = mix(&track);
    let whole = format!("{path}.joined.{}", format.ending);
    let mut ff = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i", path])
        .args(["-f", "f32le", "-ar", &(RATE as u32).to_string(), "-ac", "2", "-i", "-"])
        .args(["-map", "0:v", "-map", "1:a", "-c:v", "copy"])
        .args(format.sound)
        .arg(&whole)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start ffmpeg: {e}"))?;
    let bytes: Vec<u8> = sound.l.iter().zip(&sound.r).flat_map(|(l, r)| [*l, *r]).flat_map(f32::to_le_bytes).collect();
    ff.stdin.take().expect("piped").write_all(&bytes).map_err(|e| format!("ffmpeg stopped: {e}"))?;
    match ff.wait() {
        Ok(s) if s.success() => std::fs::rename(&whole, path).map_err(|e| format!("{path}: {e}")),
        _ => Err("ffmpeg could not add the sound".into()),
    }
}

pub fn hear(args: &Args, answer: &Answer) -> Result<End, String> {
    let source = Source::open(args)?;
    let film = &source.film;
    let mut track = Track { fade: film.fades(), ..Track::default() };
    let mut cache = Cache::default();
    for s in 0..film.shots.len() {
        let mut stage = film.stage(s, std::mem::take(&mut cache)).map_err(|e| source.report(e))?;
        track.shot(film.frames(s) as f32 / film.fps, stage.sounds());
        cache = std::mem::take(&mut stage.cache);
    }
    let track = track.finish();
    let (knocks, cues): (Vec<_>, Vec<_>) = track.cues.iter().partition(|c| matches!(c.voice, Voice::Knock(_)));
    if let (Some(a), Some(b)) = (knocks.first(), knocks.last()) {
        answer.line(format!("{:.2} to {:.2} s: {} knocks", a.from, b.from, knocks.len()));
    }
    for c in cues {
        let until = c.until.map_or(String::new(), |u| format!(" to {u:.1}"));
        let beat = c.every.map_or(String::new(), |e| format!(" every {e:.2} s"));
        answer.line(format!("{:.2}{until} s: {}{beat}", c.from, told(&c.voice)));
    }
    let sound = mix(&track);
    let out = args.get("o").expect("has a default");
    std::fs::write(out, wav(&sound)).map_err(|e| format!("{out}: {e}"))?;
    answer.file(out);
    let shots: Vec<String> = (0..film.shots.len()).map(|s| format!("shot {} from {} s", s + 1, short(film.before(s)))).collect();
    answer.line(format!("{out} {} s, {:.1} LUFS: {}", short(track.seconds), em_sound::master::loudness(&sound), shots.join(", ")));
    Ok(End::Good)
}

/// A sound as a film would ask for it: `clink ceramic`, `music piano calm tempo 66`.
fn told(voice: &Voice) -> String {
    let words = match voice {
        Voice::Music(m) => {
            let players = m.players.iter().map(|p| format!("{p:?}"));
            let moods = m.moods.iter().map(|m| format!("{m:?}"));
            let tempo = m.tempo.map(|t| format!("tempo {}", short(t)));
            let chords = (!m.chords.is_empty()).then(|| "with chords of its own".into());
            ["music".into()].into_iter().chain(players).chain(moods).chain(tempo).chain(chords).collect::<Vec<String>>().join(" ")
        }
        v => format!("{v:?}").replace(['(', ')'], " "),
    };
    words.trim().to_lowercase()
}

/// 24-bit PCM.
fn wav(x: &Stereo) -> Vec<u8> {
    let (rate, size) = (RATE as u32, x.len() as u32 * 6);
    let mut b = Vec::with_capacity(size as usize + 44);
    b.extend(b"RIFF");
    b.extend((36 + size).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    for v in [1u16, 2] {
        b.extend(v.to_le_bytes());
    }
    b.extend(rate.to_le_bytes());
    b.extend((rate * 6).to_le_bytes());
    for v in [6u16, 24] {
        b.extend(v.to_le_bytes());
    }
    b.extend(b"data");
    b.extend(size.to_le_bytes());
    for (l, r) in x.l.iter().zip(&x.r) {
        for v in [l, r] {
            b.extend(&((v.clamp(-1.0, 1.0) * 8_388_607.0) as i32).to_le_bytes()[..3]);
        }
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_lang::Film;

    #[test]
    fn sounds_are_told_as_a_film_asks_for_them() {
        let film = Film::compile("music piano strings calm warm tempo 66\nsound clink glass 1s\nsound rain\nshot 2s\n  mug").unwrap();
        let stage = film.stage(0, Cache::default()).unwrap();
        let all: Vec<String> = stage.sounds().iter().map(|c| told(&c.voice)).collect();
        for said in ["music piano strings calm warm tempo 66", "clink glass", "rain"] {
            assert!(all.iter().any(|t| t == said), "{all:?}");
        }
    }
}
