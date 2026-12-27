//! `em render`: a source file to a video.

use crate::args::Args;
use crate::clock::Clock;
use crate::effort::fewest;
use crate::encode::{Encoder, Format};
use crate::sound;
use crate::source::Source;
use crate::take::Take;
use em_lang::{Cache, Error, Stage};
use em_post::{meter, Exposure, Page};
use em_render::{render as trace, Settings, ShotCache};
use em_sound::Track;
use std::time::Instant;

/// Exposure for a whole shot, metered on small renders along its length, and
/// where on them there is room for titles.
pub fn expose(stage: &mut Stage, frames: usize, aspect: f32, cache: &mut ShotCache) -> Result<(Exposure, Page), Vec<Error>> {
    let set = Settings { w: 192, h: (192.0 / aspect) as usize & !1, spp: 16, seed: 7, ..Settings::default() };
    let mut at = |k: f32| stage.scene((frames as f32 * k) as usize);
    let scenes = [at(0.1)?, at(0.5)?, at(0.9)?];
    let seen = scenes.each_ref().map(|s| trace(s, cache, &set));
    let look = &scenes[1].look;
    let exposure = meter(&seen, look);
    Ok((exposure, Page::new(&seen, &exposure, look)))
}

pub fn render(args: &Args) -> Result<(), String> {
    let source = Source::open(args)?;
    let film = &source.film;
    let ((w, h), fps) = (args.size((film.w, film.h)), film.fps);
    if args.on("draft") && args.on("spp") {
        return Err("--draft says itself how many paths of light there are: leave out that or --spp".into());
    }
    let spp = args.num("spp").or(args.on("draft").then(|| fewest(w, h).min(1.0)));
    let out = args.get("o").expect("has a default");
    let format = Format::of(out)?;
    let mut enc = None;
    let start = Instant::now();
    let mut done = 0;
    let clock = if args.on("apart") { Clock::apart() } else { Clock::default() };
    let mut cache = Cache::default();
    let mut track = Track { fade: film.fades(), ..Track::default() };
    for s in source.shots(args)? {
        let frames = film.frames(s);
        let mut take = Take::new(&source, s, std::mem::take(&mut cache), (w, h), spp)?;
        let (a, b) = args.range("frames").unwrap_or((0, frames));
        take.film(a..b.min(frames), &clock, |f, px| {
            // Opened with the first picture, so that a mistake in the film
            // does not cost the previous version.
            let enc = match &mut enc {
                Some(e) => e,
                None => enc.insert(Encoder::new(out, format, w, h, fps)?),
            };
            clock.time("encode", || enc.frame(px, f as u32))?;
            done += 1;
            if done % 24 == 0 {
                eprintln!("shot {} frame {f}: {:.2} s/frame", s + 1, start.elapsed().as_secs_f32() / done as f32);
            }
            Ok(())
        })?;
        track.shot(frames as f32 / fps, take.stage.sounds());
        cache = std::mem::take(&mut take.stage.cache);
    }
    enc.ok_or("no frames to render")?.finish()?;
    // A stretch of frames is for looking at; whole shots get their sound.
    if args.get("frames").is_none() {
        clock.time("sound", || sound::join(out, format, track.finish()))?;
    }
    eprintln!("{out}: {done} frames in {:.1} s; per frame: {}", start.elapsed().as_secs_f32(), clock.summary(done));
    Ok(())
}
