//! The exposure of a shot, and where on it there is room for titles. Both are
//! told by three small pictures along its length, or by one if nothing moves.

use em_lang::{Error, Stage};
use em_post::{meter, Exposure, Page};
use em_render::{render as trace, Frame, Settings, ShotCache};
use em_scene::{Look, Title};
use std::cell::OnceCell;

/// How wide they are, and their paths per pixel. The meter goes by hundreds of
/// patches, so noise hardly matters to it: with so few paths it reads within
/// some hundredths of a stop what it reads with 64. Narrower ones have other
/// patches, and are a third of a stop off.
const WIDE: usize = 192;
const PATHS: f32 = 2.0;
/// Where in the shot they are taken.
const MOMENTS: [f32; 3] = [0.1, 0.5, 0.9];

pub struct Metered {
    pub exposure: Exposure,
    seen: Vec<Frame>,
    look: Look,
    page: OnceCell<Page>,
}

impl Metered {
    /// Meter a shot of so many `frames`.
    pub fn new(stage: &mut Stage, frames: usize, aspect: f32, cache: &mut ShotCache) -> Result<Metered, Vec<Error>> {
        let set = Settings { w: WIDE, h: (WIDE as f32 / aspect) as usize & !1, seed: 7, ..Settings::default() }.with_paths(PATHS);
        let mut at = |k: f32| stage.scene((frames as f32 * k) as usize);
        let scenes = MOMENTS.map(&mut at).into_iter().collect::<Result<Vec<_>, _>>()?;
        // Where nothing moves one picture tells it all.
        let still = scenes.iter().all(|s| scenes[0].rests(s));
        let seen: Vec<Frame> = scenes.iter().take(if still { 1 } else { MOMENTS.len() }).map(|s| trace(s, cache, &set)).collect();
        let look = scenes[MOMENTS.len() / 2].look.clone();
        Ok(Metered { exposure: meter(&seen, &look), seen, look, page: OnceCell::new() })
    }

    /// Hang those titles that may hang anywhere where there is room for them.
    pub fn settle<'t>(&self, titles: impl Iterator<Item = &'t mut Title>) {
        for t in titles.filter(|t| t.free.place || t.free.tone) {
            self.page.get_or_init(|| Page::new(&self.seen, &self.exposure, &self.look)).settle(t);
        }
    }
}
