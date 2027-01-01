//! One picture of a film in a browser: text in, pixels out.
//!
//! There are no files, threads or clocks here. Who wants several things at once
//! loads the module several times, each in a worker of its own.

mod door;

use em_base::hash::combine;
use em_lang::{mend, Cache, Error, Film};
use em_post::{develop, last, meter, still, titles, to_bytes, Exposure};
use em_render::{render, Settings, ShotCache};
use em_scene::{Scene, Title};

/// How wide the small picture is that the meter reads, and its paths per pixel.
const METER: (usize, f32) = (192, 2.0);

/// Seconds of a film, and how wide it is for its height.
pub fn measure(text: &str) -> Result<(f32, f32), String> {
    let film = open(text)?;
    Ok((film.before(film.shots.len()), film.w as f32 / film.h as f32))
}

/// One moment of a film, set up in front of the camera. Its pictures show the same
/// and differ in their noise, so the mean of many is cleaner than any of them.
pub struct Take {
    scene: Scene,
    letters: Vec<Title>,
    frame: u32,
    size: (usize, usize),
    exposure: Exposure,
    cache: ShotCache,
}

impl Take {
    /// Of the film `text`, so many seconds after its beginning; or all that is wrong
    /// with the text.
    pub fn new(text: &str, at: f32, size: (usize, usize)) -> Result<Take, String> {
        let film = open(text)?;
        let told = |errors: Vec<Error>| {
            let all = film.proofread();
            say(text, if all.is_empty() { errors } else { all })
        };
        let (shot, frame) = moment(&film, at);
        let mut stage = film.stage(shot, Cache::default()).map_err(told)?;
        let scene = stage.scene(frame).map_err(told)?;
        let letters = stage.titles(frame).map_err(told)?;
        let mut cache = ShotCache::new(Some(still), 0);
        let small = Settings { w: METER.0, h: (METER.0 * size.1 / size.0) & !1, seed: 7, ..Settings::default() }.with_paths(METER.1);
        let exposure = meter(&[render(&scene, &mut cache, &small)], &scene.look);
        Ok(Take { scene, letters, frame: frame as u32, size, exposure, cache })
    }

    /// The picture, three bytes a pixel from the upper left corner on, by so many
    /// `paths` per pixel. Every `pass` takes others. It can be had `smaller` by a
    /// whole number, to see something soon.
    pub fn picture(&mut self, pass: u32, paths: f32, smaller: usize) -> Vec<u8> {
        let Take { scene, letters, frame, size, exposure, cache } = self;
        let (w, h) = (size.0 / smaller.max(1), size.1 / smaller.max(1));
        let set = Settings { w, h, seed: combine(pass, *frame), ..Settings::default() }.with_paths(paths);
        let light = last(render(scene, cache, &set));
        let mut px = develop(light, w, h, exposure, &scene.camera, &scene.look, *frame);
        titles(&mut px, w, h, letters);
        to_bytes(&px, *frame)
    }
}

fn open(text: &str) -> Result<Film, String> {
    let film = Film::compile(text).map_err(|e| say(text, e))?;
    match film.is_blank() {
        true => Err("there is nothing in it to be filmed; say what there is and for how long, as in 'mug' and, on a line of its own, 'shot 4s'".into()),
        false => Ok(film),
    }
}

/// The shot and its frame so many seconds after the beginning, or the last there is.
fn moment(film: &Film, at: f32) -> (usize, usize) {
    let shot = (0..film.shots.len()).rev().find(|s| film.before(*s) <= at).unwrap_or(0);
    (shot, (((at - film.before(shot)) * film.fps) as usize).min(film.frames(shot) - 1))
}

fn say(text: &str, errors: Vec<Error>) -> String {
    let line = |e: &Error| {
        let put = e.mended.as_ref().map_or(String::new(), |m| format!("\n  write: {}", m.trim()));
        format!("line {}: {}{put}", e.span.line, e.msg)
    };
    mend(text, errors).iter().map(line).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILM: &str = "ball 5 red\nlight left soft\nvoid\nshot 1s orbit 20\nshot 2s";

    #[test]
    fn passes_show_the_same_and_differ_in_noise() {
        assert_eq!(measure(FILM).unwrap().0, 3.0);
        let mut take = Take::new(FILM, 0.5, (64, 36)).unwrap();
        let [a, b, again] = [0, 1, 0].map(|pass| take.picture(pass, 1.0, 1));
        assert_eq!(take.picture(0, 1.0, 2).len(), 32 * 18 * 3);
        assert_eq!(a.len(), 64 * 36 * 3);
        assert!(a == again && a != b);
        for px in [a, b] {
            let red = px.chunks(3).filter(|p| p[0] / 2 > p[1]).count();
            assert!(red > 100, "a red ball is to be seen, not {red} red pixels");
        }
    }

    #[test]
    fn moments_lie_in_their_shots() {
        let film = Film::compile(FILM).unwrap();
        let last = film.frames(1) - 1;
        assert_eq!([0.0, 0.5, 1.0, 99.0].map(|t| moment(&film, t)), [(0, 0), (0, film.fps as usize / 2), (1, 0), (1, last)]);
    }

    #[test]
    fn mistakes_are_told_by_line() {
        let told = Take::new("ball 5 red\nbal 5 red\nshot 1s", 0.0, (64, 36)).err().unwrap();
        assert!(told.contains("line 2"), "{told}");
        assert!(measure("").unwrap_err().contains("nothing in it"));
    }
}
