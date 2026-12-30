//! Shots of light on its way: traced once, with all their pictures summed up from
//! that.

use crate::clock::Clock;
use em_base::V3;
use em_post::Sieve;
use em_render::late::{first_light, Gate};
use em_render::{late, Came, Late, Settings, ShotCache};
use em_scene::{Flight, Scene};

/// Paths per pixel of a film, if nobody says how many. They are all there will
/// ever be: such a film has no other frames that help to clean one.
pub const PATHS: f32 = 128.0;
/// Share of the time from picture to picture for which the shutter is open.
const SHUTTER: f32 = 0.5;

/// All light of such a shot, and how far the film has got.
pub struct Flown {
    late: Late,
    sieve: Sieve,
    came: Came,
    /// Which of the pictures that were asked for shows which step of the light:
    /// before anything has come they are all the same.
    steps: Vec<usize>,
    off: bool,
}

impl Flown {
    /// Trace what is to be seen of a `scene` at `times`, in seconds of the shot, one
    /// after another, taken at so many `fps`.
    pub fn new(scene: &Scene, flight: &Flight, times: &[f32], fps: f32, cache: &mut ShotCache, set: &Settings, clock: &Clock) -> Flown {
        let (gate, steps) = Gate::new(flight, first_light(scene), times, SHUTTER / fps);
        let late = clock.time("trace", || late(scene, cache, set, &gate));
        let came = late.begin();
        let sieve = clock.time("denoise", || Sieve::new(&late.standing, &came.standing()));
        eprintln!("light on its way: {} steps, {:.1} GB", gate.ends.len(), late.size() as f32 * 1e-9);
        Flown { late, sieve, came, steps, off: flight.off }
    }

    /// The light in picture `k`, `raw` or clean. No picture may be asked for after
    /// one that comes later.
    pub fn picture(&mut self, k: usize, raw: bool, clock: &Clock) -> Vec<V3> {
        let now = clock.time("sum", || {
            self.late.go_to(self.steps[k], &mut self.came);
            self.came.moment(self.off)
        });
        if raw {
            let n = self.late.standing.w * self.late.standing.h;
            return (0..n).map(|i| now.iter().filter_map(|l| l.get(i)).fold(V3::ZERO, |s, l| s + *l)).collect();
        }
        clock.time("denoise", || self.sieve.clean(&now))
    }
}
