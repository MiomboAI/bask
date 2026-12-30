//! `em look --plain`: the shapes of a film at a glance, without its light.

use crate::args::Args;
use crate::bench::go_near;
use crate::phrase::short;
use crate::sheet::{moments, told, ABREAST, ALONE};
use crate::source::Source;
use em_base::png::Png;
use em_base::Aabb;
use em_lang::Cache;
use em_paint::{Painter, View, ROWS};
use em_scene::Scene;
use std::io::{self, Write};

/// What has to do with light, of which there is none.
const LIT: [&str; 4] = ["spp", "raw", "quick", "exact"];

pub fn look(args: &Args) -> Result<(), String> {
    if let Some(o) = LIT.iter().find(|o| args.on(o)) {
        return Err(format!("--{o} says how the light is worked out, and --plain does without"));
    }
    let source = Source::open(args)?;
    let page = Page::new(&source, args)?;
    let out = args.get("o").expect("has a default");
    let told = told(page.size(), &page.shows);
    std::fs::File::create(out).and_then(|file| page.write(file)).map_err(|e| format!("{out}: {e}"))?;
    say!("{out} {told} of the {}: shapes only, not its light", if args.on("shot") { "shot" } else { "film" });
    Ok(())
}

/// Pictures of one size side by side, row by row.
struct Page {
    painters: Vec<Painter>,
    /// What each of them shows.
    shows: Vec<String>,
    w: usize,
    h: usize,
    cols: usize,
}

impl Page {
    /// Every moment asked for.
    fn new(source: &Source, args: &Args) -> Result<Page, String> {
        let film = &source.film;
        let moments = moments(film, source.shots(args)?, args.list("at"));
        let count = moments.iter().map(|m| m.1.len()).sum::<usize>();
        let cols = (count as f32).sqrt().ceil() as usize;
        let default = if count == 1 { ALONE } else { ABREAST / cols };
        let (w, h) = args.size((default, default * film.h / film.w));
        let part = args.list("zoom").unwrap_or_default();
        let (mut painters, mut shows) = (vec![], vec![]);
        let mut cache = Cache::default();
        for (s, times) in moments {
            let from = if args.on("shot") { 0.0 } else { film.before(s) };
            for t in times {
                let t = ((t * film.fps) as usize).min(film.frames(s) - 1) as f32 / film.fps;
                let view = |scene: &Scene| {
                    let mut camera = scene.camera.clone();
                    go_near(&mut camera, &part);
                    View::of(&camera)
                };
                let sees = |scene: &Scene| {
                    let view = view(scene);
                    move |b: &Aabb| view.leeway(b, w, h)
                };
                let scene = film.shapes(s, t, &mut cache, sees).map_err(|e| source.report(e))?;
                painters.push(Painter::new(&scene, view(&scene), w, h));
                shows.push(format!("shot {} at {} s", s + 1, short(from + t)));
            }
        }
        Ok(Page { painters, shows, w, h, cols })
    }

    fn size(&self) -> (usize, usize) {
        (self.cols * self.w, self.painters.len().div_ceil(self.cols) * self.h)
    }

    /// Write it to a file as it is painted.
    fn write(self, out: impl Write) -> io::Result<()> {
        let (wide, high) = self.size();
        let mut png = Png::new(out, wide, high)?;
        self.paint(|row| png.row([row]))?;
        png.end()
    }

    /// Paint it from the top down, a few rows at a time, and hand on each of them.
    fn paint(mut self, mut to: impl FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
        let wide = self.size().0;
        let mut strip = vec![0; ROWS * wide * 3];
        for abreast in self.painters.chunks_mut(self.cols) {
            // Places without a picture stay black.
            strip.fill(0);
            for top in (0..self.h).step_by(ROWS) {
                for (k, p) in abreast.iter_mut().enumerate() {
                    p.paint(&mut strip[k * self.w * 3..], wide * 3);
                }
                strip.chunks_exact(wide * 3).take(self.h - top).try_for_each(&mut to)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Args {
        Args::parse(line.split(' ').map(String::from)).unwrap()
    }

    #[test]
    fn a_page_has_a_picture_of_every_moment() {
        let source = Source::of("void\nbox 10\nshot 4s still from 0,20,60 to 0,5,0\nshot 2s on box\n");
        let page = |line: &str| Page::new(&source, &args(line)).unwrap();
        let painted = |page: Page| {
            let mut all = vec![];
            page.paint(|row| Ok(all.extend_from_slice(row))).unwrap();
            all
        };
        let both = page("look film.em --plain --size 64x36");
        assert_eq!(told(both.size(), &both.shows), "128x36 shows row by row shot 1 at 2 s, shot 2 at 5 s");
        let both = painted(both);
        assert_eq!(both.len(), 128 * 36 * 3);
        assert!(both == painted(page("look film.em --plain --size 64x36")), "it is the same every time");
        // Three of them leave a place empty.
        let three = page("look film.em --plain --size 64x36 --shot 1 --at 0,1,2");
        assert_eq!(three.size(), (128, 72));
        let three = painted(three);
        let empty = |x: usize, y: usize| three[(y * 128 + x) * 3..][..3] == [0; 3];
        for y in 0..36 {
            assert!((0..128).all(|x| !empty(x, y)) && (0..64).all(|x| !empty(x, 36 + y)) && (64..128).all(|x| empty(x, 36 + y)), "row {y}");
        }
        // Nothing moves in the shot, so all three show the same.
        assert!((0..36).all(|y| three[y * 128 * 3..][..64 * 3] == three[(36 + y) * 128 * 3..][..64 * 3]));
    }

    #[test]
    fn what_is_about_light_is_refused() {
        for o in ["--spp 4", "--raw", "--quick", "--exact 1"] {
            let e = look(&args(&format!("look film.em --plain {o}"))).unwrap_err();
            assert!(e.starts_with(o.split(' ').next().unwrap()), "{e}");
        }
    }
}
