//! `em render`: a source file to a video.

use crate::answer::{Answer, End, Wrong};
use crate::args::Args;
use crate::clock::{Clock, Pace};
use crate::effort::fewest;
use crate::encode::{Encoder, Format};
use crate::json::rounded;
use crate::memory;
use crate::sound;
use crate::source::Source;
use crate::take::Take;
use em_lang::Cache;
use em_sound::Track;
use std::time::Instant;

pub fn render(args: &Args, answer: &Answer) -> Result<End, Wrong> {
    if args.on("on") || crate::share::is_part(args.get("o").expect("has a default")) {
        return crate::share::render(args, answer);
    }
    let source = Source::open(args)?;
    let film = &source.film;
    let ((w, h), fps) = (args.size((film.w, film.h)), film.fps);
    memory::holds(w, h, memory::FILMED)?;
    if args.on("draft") && args.on("spp") {
        return Err("--draft says itself how many paths of light there are: leave out that or --spp".to_string().into());
    }
    let spp = args.num("spp").or(args.on("draft").then(|| fewest(w, h).min(1.0)));
    let out = args.get("o").expect("has a default");
    let format = Format::of(out)?;
    format.ready()?;
    let mut enc = None;
    let start = Instant::now();
    let (mut done, mut pace) = (0, Pace::default());
    let shots = source.shots(args)?;
    // As many of a shot as are wanted.
    let wanted = |s: usize| {
        let (a, b) = args.range("frames").unwrap_or((0, film.frames(s)));
        a..b.min(film.frames(s))
    };
    let all: usize = shots.iter().map(|s| wanted(*s).len()).sum();
    let clock = if args.on("apart") { Clock::apart() } else { Clock::default() };
    let mut cache = Cache::default();
    let mut track = Track { fade: film.fades(), ..Track::default() };
    for s in shots {
        let frames = film.frames(s);
        let mut take = Take::new(&source, s, std::mem::take(&mut cache), (w, h), spp)?;
        take.film(wanted(s), &clock, answer, |f, px| {
            // Opened with the first picture, so that a mistake in the film
            // does not cost the previous version.
            let enc = match &mut enc {
                Some(e) => e,
                None => enc.insert(Encoder::new(out, format, w, h, fps)?),
            };
            clock.time("encode", || enc.frame(px, f as u32, answer))?;
            done += 1;
            if let Some(far) = pace.after(done, all, start.elapsed().as_secs_f32()) {
                answer.progress(far);
            }
            Ok(())
        })?;
        track.shot(frames as f32 / fps, take.stage.sounds());
        cache = std::mem::take(&mut take.stage.cache);
    }
    enc.ok_or_else(|| "no frames to render".to_string())?.finish(answer)?;
    // A stretch of frames is for looking at; whole shots get their sound.
    if args.get("frames").is_none() {
        clock.time("sound", || sound::join(out, format, track.finish(), answer))?;
    }
    answer.file(out);
    for (name, n) in [("width", w), ("height", h), ("frames", done)] {
        answer.fact(name, n);
    }
    answer.fact("fps", rounded(fps));
    answer.fact("took", rounded(start.elapsed().as_secs_f32()));
    answer.remark(format!("{out}: {done} frames in {:.1} s; per frame: {}", start.elapsed().as_secs_f32(), clock.summary(done)));
    Ok(End::Good)
}
