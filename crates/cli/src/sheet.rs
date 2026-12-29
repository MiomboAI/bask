//! `em look`: a few moments of a film as one picture.

use crate::args::Args;
use crate::bench::go_near;
use crate::metering::{Metered, Moments};
use crate::phrase::short;
use crate::report::complaints;
use crate::source::Source;
use em_base::hash;
use em_lang::{Cache, Film};
use em_post::{develop, last, meter, photo, still, titles, to_bytes};
use em_render::{render as trace, Settings, ShotCache};
use std::collections::HashSet;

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
    let within = |s: usize| {
        let (start, last) = (film.before(s), s + 1 == film.shots.len());
        let times = times.iter().map(|t| t.max(0.0)).filter(|t| *t >= start && (*t < film.before(s + 1) || last));
        (s, times.map(|t| t - start).collect::<Vec<_>>())
    };
    shots.into_iter().map(within).filter(|(_, times)| !times.is_empty()).collect()
}

/// Pictures of one size on one page, row by row.
struct Sheet {
    w: usize,
    h: usize,
    cols: usize,
    page: Vec<u8>,
    /// What each picture on it shows.
    shows: Vec<String>,
}

impl Sheet {
    fn new(count: usize, cols: usize, (w, h): (usize, usize)) -> Sheet {
        Sheet { w, h, cols, page: vec![0; cols * w * count.div_ceil(cols) * h * 3], shows: vec![] }
    }

    fn add(&mut self, rgb: &[u8], shows: String) {
        let (k, wide) = (self.shows.len(), self.cols * self.w);
        let (x, y) = (k % self.cols * self.w, k / self.cols * self.h);
        for (j, row) in rgb.chunks_exact(self.w * 3).enumerate() {
            self.page[((y + j) * wide + x) * 3..][..self.w * 3].copy_from_slice(row);
        }
        self.shows.push(shows);
    }

    fn size(&self) -> (usize, usize) {
        let wide = self.cols * self.w;
        (wide, self.page.len() / 3 / wide)
    }

    fn write(&self, path: &str) -> Result<(), String> {
        let (wide, high) = self.size();
        let mut file = std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?;
        em_base::img::write_png(&mut file, wide, high, &self.page).map_err(|e| format!("{path}: {e}"))
    }

    /// Its size, and what stands where.
    fn told(&self) -> String {
        let (wide, high) = self.size();
        let order = if self.shows.len() > 1 { "row by row " } else { "" };
        format!("{wide}x{high} shows {order}{}", self.shows.join(", "))
    }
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
    let exact = args.num("exact");
    let mut sheet = Sheet::new(count, cols, (w, h));
    let mut advised = HashSet::new();
    let mut cache = Cache::default();
    for (s, moments) in moments {
        let frames = film.frames(s);
        // Times are told as they are asked for.
        let from = if args.on("shot") { 0.0 } else { film.before(s) };
        let mut stage = film.stage(s, std::mem::take(&mut cache)).map_err(|e| source.report(e))?;
        let survey = stage.survey().map_err(|e| source.report(e))?;
        // A card has nothing in it that was filmed.
        let filmed = !film.shots[s].card;
        for c in complaints(&survey).iter().filter(|_| filmed) {
            eprintln!("! shot {}: {c}", s + 1);
        }
        let mut shot_cache = ShotCache::new(Some(still), ((w * h * moments.len()) as f32 * spp) as u64);
        let moments: Vec<usize> = moments.iter().map(|t| ((t * film.fps) as usize).min(frames - 1)).collect();
        let mut letters = moments.iter().map(|f| stage.titles(*f)).collect::<Result<Vec<_>, _>>().map_err(|e| source.report(e))?;
        let free = letters.iter().flatten().any(|t| t.is_free());
        let mut to_meter = Moments::new(&mut stage, frames).map_err(|e| source.report(e))?;
        // Where one picture of a shot tells the meter all, that may be the one
        // asked for.
        let alone = moments.len() == 1 && part.is_empty() && to_meter.show_in_any((w * h) as f32 * spp);
        let metered = if alone && !free {
            None
        } else {
            let metered = Metered::by(&mut to_meter, &mut stage, w as f32 / h as f32, free, &mut shot_cache).map_err(|e| source.report(e))?;
            metered.settle(letters.iter_mut().flatten());
            Some(metered.exposure)
        };
        // Mostly the middle of the shot is what is asked for, and that is made.
        let mut middle = Some(to_meter.middle()).filter(|m| moments.contains(&m.0));
        if exact.is_some() {
            shot_cache = ShotCache::exact(Some(still));
        }
        for (f, letters) in moments.into_iter().zip(letters) {
            let moment = format!("shot {} at {} s", s + 1, short(from + f as f32 / film.fps));
            let made = middle.take_if(|m| m.0 == f).map(|m| m.1);
            let mut scene = made.map_or_else(|| stage.scene(f), Ok).map_err(|e| source.report(e))?;
            go_near(&mut scene.camera, &part);
            let seed = exact.map_or(0, |n| hash::combine(n as u32, 0)).wrapping_add(f as u32 + 1);
            let set = Settings { w, h, seed, exact: exact.is_some(), ..Settings::default() }.with_paths(spp);
            let raw = trace(&scene, &mut shot_cache, &set);
            let exposure = metered.unwrap_or_else(|| meter(std::slice::from_ref(&raw), &scene.look));
            let camera = raw.camera.clone();
            let px = if args.on("raw") || exact.is_some() { raw.beauty() } else { last(raw) };
            let mut px = develop(&px, w, h, &exposure, &camera, &scene.look, f as u32);
            for r in photo::unlike(&to_bytes(&px, f as u32), w, h).iter().take(REMARKS).filter(|_| filmed) {
                // What to make of it is told once. Only what is a mistake for
                // certain is marked as one.
                let new = advised.insert(r.advice.clone());
                eprintln!("{} {moment}: {}", if r.grave { "!" } else { " " }, if new { r.to_string() } else { r.seen.clone() });
            }
            titles(&mut px, w, h, &letters);
            sheet.add(&to_bytes(&px, f as u32), moment);
        }
        cache = std::mem::take(&mut stage.cache);
    }
    let out = args.get("o").expect("has a default");
    sheet.write(out)?;
    say!("{out} {} of the {}", sheet.told(), if args.on("shot") { "shot" } else { "film" });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_are_looked_up_in_their_shots() {
        let film = Film::compile("void\nshot 2s\nshot 3s").unwrap();
        let of = |shots: &[usize], times: &[f32]| moments(&film, shots.to_vec(), (!times.is_empty()).then(|| times.to_vec()));
        assert_eq!(of(&[0, 1], &[]), [(0, vec![1.0]), (1, vec![1.5])]);
        assert_eq!(of(&[0, 1], &[4.0, 0.5, 2.0]), [(0, vec![0.5]), (1, vec![2.0, 0.0])]);
        assert_eq!(of(&[1], &[0.5]), [(1, vec![0.5])]);
        // What lies before the film or after it is its first or last picture.
        assert_eq!(of(&[0, 1], &[-1.0, 9.0]), [(0, vec![0.0]), (1, vec![7.0])]);
    }

    #[test]
    fn a_sheet_tells_what_stands_where() {
        let mut sheet = Sheet::new(3, 2, (4, 2));
        for k in 1..4u8 {
            sheet.add(&[k; 4 * 2 * 3], format!("shot {k}"));
        }
        assert_eq!(sheet.told(), "8x4 shows row by row shot 1, shot 2, shot 3");
        let at = |x: usize, y: usize| sheet.page[(y * 8 + x) * 3];
        assert_eq!([at(0, 0), at(3, 1), at(4, 0), at(7, 1), at(0, 2), at(3, 3), at(4, 2)], [1, 1, 2, 2, 3, 3, 0]);
    }
}
