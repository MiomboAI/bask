//! `em look`: a few moments of a film as one picture.

use crate::args::Args;
use crate::bench::go_near;
use crate::film::expose;
use crate::report::complaints;
use crate::source::Source;
use em_lang::{Cache, Film};
use em_post::{develop, photo, still, titles, to_bytes};
use em_render::{render as trace, Settings, ShotCache};

/// Differences from photographs told per picture.
const REMARKS: usize = 3;

/// Width of a picture by itself, and of all that stand side by side.
pub const ALONE: usize = 960;
pub const ABREAST: usize = 1600;

/// Which moments of which shots to show: the middle of each, unless times are
/// given. Those count from the start of the film, or of the only shot.
fn moments(film: &Film, shots: Vec<usize>, times: Option<Vec<f32>>) -> Vec<(usize, Vec<f32>)> {
    let Some(times) = times else {
        return shots.into_iter().map(|s| (s, vec![film.shots[s].dur * 0.5])).collect();
    };
    if let [only] = shots[..] {
        return vec![(only, times)];
    }
    let mut start = 0.0;
    let mut out = vec![];
    for s in shots {
        let end = start + film.shots[s].dur;
        let last = s + 1 == film.shots.len();
        let within: Vec<f32> = times.iter().filter(|t| **t >= start && (**t < end || last)).map(|t| t - start).collect();
        if !within.is_empty() {
            out.push((s, within));
        }
        start = end;
    }
    out
}

pub fn look(args: &Args) -> Result<(), String> {
    let source = Source::open(args)?;
    let film = &source.film;
    let moments = moments(film, source.shots(args)?, args.list("at"));
    let count = moments.iter().map(|m| m.1.len()).sum::<usize>();
    let cols = (count as f32).sqrt().ceil() as usize;
    let default = if count == 1 { ALONE } else { ABREAST / cols };
    let (w, h) = args.size((default, default * film.h / film.w));
    let spp = args.num("spp").expect("has a default");
    let part = args.list("zoom").unwrap_or_default();
    let (cw, ch) = (cols * w, count.div_ceil(cols) * h);
    let mut page = vec![0u8; cw * ch * 3];
    let mut cache = Cache::default();
    let mut k = 0;
    for (s, moments) in moments {
        let frames = film.frames(s);
        let mut stage = film.stage(s, std::mem::take(&mut cache)).map_err(|e| source.report(e))?;
        let survey = stage.survey().map_err(|e| source.report(e))?;
        // A card has nothing in it that was filmed.
        let filmed = !film.shots[s].card;
        for c in complaints(&survey).iter().filter(|_| filmed) {
            eprintln!("! shot {}: {c}", s + 1);
        }
        let mut shot_cache = ShotCache::new(Some(still), ((w * h * moments.len()) as f32 * spp) as u64);
        let (exposure, behind) = expose(&mut stage, frames, w as f32 / h as f32, &mut shot_cache).map_err(|e| source.report(e))?;
        for t in moments {
            let f = ((t * film.fps) as usize).min(frames - 1);
            let mut scene = stage.scene(f).map_err(|e| source.report(e))?;
            go_near(&mut scene.camera, &part);
            let set = Settings { w, h, seed: f as u32 + 1, ..Settings::default() }.with_paths(spp);
            let raw = trace(&scene, &mut shot_cache, &set);
            let px = if args.on("raw") { raw.beauty() } else { still(&raw) };
            let mut px = develop(&px, w, h, &exposure, &raw.camera, &scene.look, f as u32);
            for r in photo::unlike(&to_bytes(&px, f as u32), w, h).iter().take(REMARKS).filter(|_| filmed) {
                eprintln!("! shot {} at {t}s: {r}", s + 1);
            }
            let mut letters = stage.titles(f).map_err(|e| source.report(e))?;
            letters.iter_mut().for_each(|t| behind.settle(t));
            titles(&mut px, w, h, &letters);
            let rgb = to_bytes(&px, f as u32);
            let (x, y) = (k % cols * w, k / cols * h);
            for (j, row) in rgb.chunks_exact(w * 3).enumerate() {
                page[((y + j) * cw + x) * 3..][..w * 3].copy_from_slice(row);
            }
            k += 1;
        }
        cache = std::mem::take(&mut stage.cache);
    }
    let out = args.get("o").expect("has a default");
    let mut file = std::fs::File::create(out).map_err(|e| format!("{out}: {e}"))?;
    em_base::img::write_png(&mut file, cw, ch, &page).map_err(|e| format!("{out}: {e}"))?;
    Ok(())
}
