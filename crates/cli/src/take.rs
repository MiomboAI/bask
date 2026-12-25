//! One shot being filmed: from the number of a frame to its finished picture.

use crate::clock::Clock;
use crate::film::expose;
use crate::window::Window;
use em_base::V3;
use em_lang::{Error, Film, Stage};
use em_post::{denoise, develop, fade, still, titles, Exposure, Plate};
use em_render::{render as trace, Settings, ShotCache};
use em_scene::{Look, Title};
use std::collections::HashMap;

pub struct Take<'a> {
    film: &'a Film,
    shot: usize,
    pub stage: Stage<'a>,
    size: (usize, usize),
    spp: u32,
    cache: ShotCache,
    window: Window<Plate>,
    /// Looks of the frames in the window that are still to be developed.
    looks: HashMap<usize, Look>,
    /// Metered when the first picture is developed.
    exposure: Option<Exposure>,
}

impl<'a> Take<'a> {
    pub fn new(film: &'a Film, shot: usize, stage: Stage<'a>, size: (usize, usize), spp: u32) -> Take<'a> {
        let window = Window::new(film.frames(shot));
        Take { film, shot, stage, size, spp, cache: ShotCache::new(Some(still)), window, looks: HashMap::new(), exposure: None }
    }

    /// The picture of frame `f`, as code values. Frames may be left out, but
    /// `f` must not go back.
    pub fn picture(&mut self, f: usize, clock: &mut Clock) -> Result<Vec<V3>, Vec<Error>> {
        let (w, h) = self.size;
        let lettering = clock.time("scene", || self.stage.titles(f))?;
        // Under a black card there is nothing to render.
        let hidden = lettering.iter().any(Title::covers);
        let mut px = if hidden { vec![V3::ZERO; w * h] } else { self.view(f, clock)? };
        clock.time("develop", || {
            titles(&mut px, w, h, &lettering);
            fade(&mut px, self.film.fade(self.shot, f));
        });
        Ok(px)
    }

    /// What the camera sees, cleaned and developed.
    fn view(&mut self, f: usize, clock: &mut Clock) -> Result<Vec<V3>, Vec<Error>> {
        let ((w, h), spp) = (self.size, self.spp);
        let Take { stage, cache, window, looks, .. } = self;
        let exposure = match &mut self.exposure {
            Some(e) => e,
            none => none.insert(expose(stage, self.film.frames(self.shot), w as f32 / h as f32, cache)?),
        };
        let (plates, mid) = window.around(f, |f| -> Result<Plate, Vec<Error>> {
            let scene = clock.time("scene", || stage.scene(f))?;
            let set = Settings { w, h, spp, seed: f as u32 + 1, ..Settings::default() };
            let raw = clock.time("trace", || trace(&scene, cache, &set));
            looks.insert(f, scene.look);
            Ok(clock.time("denoise", || Plate::new(&raw)))
        })?;
        let look = looks.remove(&f).expect("made with its plate");
        let px = clock.time("denoise", || denoise(plates, mid));
        Ok(clock.time("develop", || develop(&px, w, h, exposure, &plates[mid].camera, &look, f as u32)))
    }
}
