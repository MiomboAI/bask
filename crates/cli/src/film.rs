//! `em render`: a source file to a video.

use crate::args::Args;
use crate::clock::Clock;
use crate::encode::{Encoder, Format};
use crate::sound;
use crate::window::Window;
use em_lang::{Cache, Error, Film, Stage};
use em_post::{denoise, develop, fade, meter, still, title, Exposure, Plate};
use em_render::{render as trace, Settings, ShotCache};
use em_sound::Track;
use std::collections::HashMap;
use std::time::Instant;

pub fn report(file: &str, errors: Vec<Error>) -> String {
    errors.iter().map(|e| format!("{file}:{e}")).collect::<Vec<_>>().join("\n")
}

/// Exposure for a whole shot, metered on small renders along its length.
pub fn expose(stage: &mut Stage, frames: usize, aspect: f32, cache: &mut ShotCache) -> Result<Exposure, Vec<Error>> {
    let set = Settings { w: 192, h: (192.0 / aspect) as usize & !1, spp: 16, seed: 7, ..Settings::default() };
    let mut at = |k: f32| stage.scene((frames as f32 * k) as usize);
    let scenes = [at(0.1)?, at(0.5)?, at(0.9)?];
    let seen = scenes.each_ref().map(|s| trace(s, cache, &set));
    Ok(meter(&seen, &scenes[1].look))
}

pub fn render(args: &Args) -> Result<(), String> {
    let film = Film::compile(&args.source()?).map_err(|e| report(&args.file, e))?;
    let (w, h) = args.size((film.w, film.h));
    let spp = args.num("spp").unwrap_or(if args.on("draft") { 6.0 } else { 32.0 }) as u32;
    let out = args.get("o").unwrap_or("out.mp4");
    let format = Format::of(out)?;
    let mut enc = None;
    let shots: Vec<usize> = match args.num("shot") {
        Some(n) => vec![(n as usize).clamp(1, film.shots.len()) - 1],
        None => (0..film.shots.len()).collect(),
    };
    let start = Instant::now();
    let mut done = 0;
    let mut clock = Clock::default();
    let mut cache = Cache::default();
    let mut track = Track { fade: film.fades(), ..Track::default() };
    for s in shots {
        let frames = film.frames(s);
        let mut stage = film.stage(s, std::mem::take(&mut cache)).map_err(|e| report(&args.file, e))?;
        let mut shot_cache = ShotCache::new(Some(still));
        let exposure = expose(&mut stage, frames, w as f32 / h as f32, &mut shot_cache).map_err(|e| report(&args.file, e))?;
        let (mut window, mut finish) = (Window::new(frames), HashMap::new());
        let (a, b) = args.range("frames").unwrap_or((0, frames));
        for f in a..b.min(frames) {
            let around = window.around(f, |f| {
                let scene = clock.time("scene", || stage.scene(f))?;
                let set = Settings { w, h, spp, seed: f as u32 + 1, ..Settings::default() };
                let raw = clock.time("trace", || trace(&scene, &mut shot_cache, &set));
                finish.insert(f, (scene.look, scene.titles));
                Ok(clock.time("denoise", || Plate::new(&raw)))
            });
            let (plates, mid) = around.map_err(|e| report(&args.file, e))?;
            let (look, titles) = finish.remove(&f).unwrap();
            let px = clock.time("denoise", || denoise(plates, mid));
            let px = clock.time("develop", || {
                let mut px = develop(&px, w, h, &exposure, &plates[mid].camera, &look, f as u32);
                titles.iter().for_each(|t| title(&mut px, w, h, t));
                fade(&mut px, film.fade(s, f));
                px
            });
            // Opened with the first picture, so that a mistake in the film
            // does not cost the previous version.
            let enc = match &mut enc {
                Some(e) => e,
                None => enc.insert(Encoder::new(out, format, w, h, film.fps)?),
            };
            clock.time("encode", || enc.frame(&px, f as u32))?;
            done += 1;
            if done % 24 == 0 {
                eprintln!("shot {} frame {f}: {:.2} s/frame", s + 1, start.elapsed().as_secs_f32() / done as f32);
            }
        }
        track.shot(frames as f32 / film.fps, std::mem::take(&mut stage.sounds));
        cache = std::mem::take(&mut stage.cache);
    }
    enc.ok_or("no frames to render")?.finish()?;
    // A stretch of frames is for looking at; whole shots get their sound.
    if args.get("frames").is_none() {
        clock.time("sound", || sound::join(out, format, track.finish()))?;
    }
    eprintln!("{out}: {done} frames in {:.1} s; per frame: {}", start.elapsed().as_secs_f32(), clock.summary(done));
    Ok(())
}
