//! The exposure of a shot, and where on it there is room for titles. Both are
//! told by three small pictures along its length, or by one if nothing moves.

use em_lang::{Error, Stage};
use em_post::{meter, Exposure, Page};
use em_render::{render as trace, Frame, Settings, ShotCache};
use em_scene::{Look, Scene, Title};
use std::cell::OnceCell;

/// How wide they are, and their paths per pixel. The meter goes by hundreds of
/// patches, so noise hardly matters to it: with so few paths it reads within
/// some hundredths of a stop what it reads with 64.
const WIDE: usize = 192;
const PATHS: f32 = 2.0;
/// Where in the shot they are taken.
const MOMENTS: [f32; 3] = [0.1, 0.5, 0.9];
/// Paths from which on a picture tells the meter as much as a small one would.
const ENOUGH: f32 = 20_000.0;

/// What there is to meter of a shot: one moment tells it all where nothing
/// moves.
pub struct Moments {
    /// Frames, and the scenes of the first of them. Some are heavy, so none is
    /// made before it is needed, or kept after that.
    at: Vec<usize>,
    made: Vec<Scene>,
}

impl Moments {
    /// Of a shot of so many `frames`.
    pub fn new(stage: &mut Stage, frames: usize) -> Result<Moments, Vec<Error>> {
        let mut at = MOMENTS.map(|k| (frames as f32 * k) as usize).to_vec();
        let mut made: Vec<Scene> = vec![stage.scene(at[0])?];
        while made[0].rests(&made[made.len() - 1]) {
            if made.len() == at.len() {
                at.truncate(1);
                made.truncate(1);
                break;
            }
            made.push(stage.scene(at[made.len()])?);
        }
        Ok(Moments { at, made })
    }

    /// Would any picture of so many `paths` in all tell the meter enough?
    pub fn show_in_any(&self, paths: f32) -> bool {
        self.at.len() == 1 && paths >= ENOUGH
    }
}

pub struct Metered {
    pub exposure: Exposure,
    seen: Vec<Frame>,
    look: Look,
    page: OnceCell<Page>,
}

impl Metered {
    /// Meter a shot of so many `frames`.
    pub fn new(stage: &mut Stage, frames: usize, aspect: f32, cache: &mut ShotCache) -> Result<Metered, Vec<Error>> {
        Metered::by(Moments::new(stage, frames)?, stage, aspect, cache)
    }

    /// Meter some moments of the shot on this `stage`.
    pub fn by(moments: Moments, stage: &mut Stage, aspect: f32, cache: &mut ShotCache) -> Result<Metered, Vec<Error>> {
        let set = Settings { w: WIDE, h: (WIDE as f32 / aspect) as usize & !1, seed: 7, ..Settings::default() }.with_paths(PATHS);
        let (mut seen, mut looks, mut made) = (vec![], vec![], moments.made.into_iter());
        for f in moments.at {
            let scene = made.next().map_or_else(|| stage.scene(f), Ok)?;
            seen.push(trace(&scene, cache, &set));
            looks.push(scene.look);
        }
        let look = looks.swap_remove(looks.len() / 2);
        Ok(Metered { exposure: meter(&seen, &look), seen, look, page: OnceCell::new() })
    }

    /// Hang those titles that may hang anywhere where there is room for them.
    pub fn settle<'t>(&self, titles: impl Iterator<Item = &'t mut Title>) {
        for t in titles.filter(|t| t.is_free()) {
            self.page.get_or_init(|| Page::new(&self.seen, &self.exposure, &self.look)).settle(t);
        }
    }
}
