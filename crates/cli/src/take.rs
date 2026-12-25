//! One shot being filmed, from its statements to finished pictures.
//!
//! Three things happen at once: the scene of one frame is built while the
//! frame before it is traced and the ones before that are cleaned and
//! developed. So whatever one of them cannot spread over all threads keeps
//! no thread waiting.

use crate::clock::Clock;
use crate::film::expose;
use crate::source::Source;
use crate::window::Window;
use em_base::V3;
use em_lang::{Cache, Stage};
use em_post::denoise::REACH;
use em_post::{denoise, develop, fade, still, titles, Exposure, Plate};
use em_render::{render as trace, Frame, Settings, ShotCache};
use em_scene::{Look, Title};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::mpsc::{sync_channel, Receiver, RecvError};
use std::thread;

pub struct Take<'a> {
    source: &'a Source,
    shot: usize,
    pub stage: Stage<'a>,
    size: (usize, usize),
    spp: u32,
}

/// What lies over the picture of a frame.
struct Slate {
    letters: Vec<Title>,
    fade: f32,
}

impl<'a> Take<'a> {
    /// Set up a shot; `cache` holds what others have already built.
    pub fn new(source: &'a Source, shot: usize, cache: Cache, size: (usize, usize), spp: u32) -> Result<Take<'a>, String> {
        let stage = source.film.stage(shot, cache).map_err(|e| source.report(e))?;
        Ok(Take { source, shot, stage, size, spp })
    }

    /// Film `frames` and hand each finished picture, as code values, to `out`.
    pub fn film(&mut self, frames: Range<usize>, clock: &Clock, mut out: impl FnMut(usize, &[V3]) -> Result<(), String> + Send) -> Result<(), String> {
        let Take { source, stage, size: (w, h), spp, .. } = self;
        let (w, h, spp, film) = (*w, *h, *spp, &source.film);
        let all = film.frames(self.shot);
        let slate = |f| Ok(Slate { letters: stage.titles(f)?, fade: film.fade(self.shot, f) });
        let slates = frames.clone().map(slate).collect::<Result<Vec<_>, _>>().map_err(|e| source.report(e))?;
        // Under a black card there is nothing to render. Any other picture is
        // cleaned with the help of the frames around it.
        let hidden = |f: usize| slates[f - frames.start].letters.iter().any(Title::covers);
        let shown: Vec<usize> = frames.clone().filter(|f| !hidden(*f)).collect();
        let traced: Vec<usize> = (0..all).filter(|f| shown.iter().any(|s| s.abs_diff(*f) <= REACH)).collect();
        let mut cache = ShotCache::new(Some(still), (w * h * all) as u64 * spp as u64);
        let exposure = match shown[..] {
            [] => None,
            _ => Some(expose(stage, all, w as f32 / h as f32, &mut cache).map_err(|e| source.report(e))?),
        };
        thread::scope(|s| {
            let (build, built) = sync_channel(1);
            let (expose, exposed) = sync_channel(0);
            s.spawn(move || {
                for (f, scene) in built {
                    let set = Settings { w, h, spp, seed: f as u32 + 1, ..Settings::default() };
                    let raw = clock.time("trace", || trace(&scene, &mut cache, &set));
                    if expose.send((raw, scene.look)).is_err() {
                        break;
                    }
                }
            });
            let lab = s.spawn(move || {
                let mut lab = Lab { clock, exposure, exposed, window: Window::new(all), looks: HashMap::new() };
                for (f, slate) in frames.zip(slates) {
                    let mut px = match shown.contains(&f) {
                        true => lab.picture(f, w, h),
                        false => Some(vec![V3::ZERO; w * h]),
                    };
                    let Some(px) = &mut px else { break };
                    clock.time("develop", || {
                        titles(px, w, h, &slate.letters);
                        fade(px, slate.fade);
                    });
                    out(f, px)?;
                }
                Ok(())
            });
            for f in traced {
                let scene = clock.time("scene", || stage.scene(f)).map_err(|e| source.report(e))?;
                if build.send((f, scene)).is_err() {
                    break;
                }
            }
            drop(build);
            lab.join().expect("pictures are finished without panicking")
        })
    }
}

/// Where frames are cleaned and developed, in the order they come in.
struct Lab<'c> {
    clock: &'c Clock,
    /// None when nothing is to be seen.
    exposure: Option<Exposure>,
    exposed: Receiver<(Frame, Look)>,
    window: Window<Plate>,
    /// Looks of the frames in the window that are still to be developed.
    looks: HashMap<usize, Look>,
}

impl Lab<'_> {
    /// What the camera saw in frame `f`, or nothing if it has stopped before.
    fn picture(&mut self, f: usize, w: usize, h: usize) -> Option<Vec<V3>> {
        let Lab { clock, exposure, exposed, window, looks } = self;
        let next = |f| -> Result<Plate, RecvError> {
            let (raw, look) = exposed.recv()?;
            looks.insert(f, look);
            Ok(clock.time("denoise", || Plate::new(&raw)))
        };
        let (plates, mid) = window.around(f, next).ok()?;
        let look = looks.remove(&f).expect("came with its frame");
        let px = clock.time("denoise", || denoise(plates, mid));
        let exposure = (*exposure)?;
        Some(clock.time("develop", || develop(&px, w, h, &exposure, &plates[mid].camera, &look, f as u32)))
    }
}
