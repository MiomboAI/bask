//! References for the bench: what its scenes look like after very many paths.
//!
//! Each is rendered in two halves that share no random numbers, because
//! `metric` tells by them what is error and what is only the grain left in the
//! reference. The files are named after the scene they show, so nothing is
//! ever compared with a reference of something else.

use crate::answer::Answer;
use em_base::{hash, v3, Fx8, V3x8, V3};
use em_post::{metric, still};
use em_render::sky::Dome;
use em_render::{render as trace, Settings, ShotCache};
use em_scene::{Env, Scene, Slot};
use std::path::PathBuf;

/// Raise this when the renderer deliberately makes a different picture of the
/// same scene, or when references are made in another way.
const LOOK: u32 = 5;
/// The same for scenes only that have glass, liquid or metal in them, for those
/// with clouds, and for those in front of scenery.
const BENT_LOOK: u64 = 3;
const CLOUD_LOOK: u64 = 2;
const BACKDROP_LOOK: u64 = 3;
/// Paths per pixel of a pass.
const SPP: u32 = 32;
/// A pass that is so many times as bright somewhere as the others are on
/// average has met with an accident there. It might as well have happened to a
/// pixel nearby, so its light is shared out among those within so many.
const SPARK: f32 = 8.0;
const NEARBY: f32 = 6.0;

/// Where references are kept, and how to make those that are missing.
pub struct References {
    pub dir: PathBuf,
    pub size: (usize, usize),
    /// Passes for both halves together.
    pub passes: u32,
    /// Make even those anew that are there.
    pub anew: bool,
    cache: ShotCache,
}

impl References {
    pub fn new(dir: PathBuf, size: (usize, usize), passes: u32, anew: bool) -> References {
        References { dir, size, passes, anew, cache: ShotCache::exact(Some(still)) }
    }

    /// The truth about a scene, in two halves.
    pub fn of(&mut self, name: &str, scene: &Scene, answer: &Answer) -> Result<[Vec<V3>; 2], String> {
        let path = self.dir.join(format!("{name}-{:08x}.f32", fingerprint(scene) as u32));
        let fail = |e: std::io::Error| format!("{}: {e}", path.display());
        if self.anew || !path.exists() {
            answer.progress(format!("{name}: new picture, rendering its reference (minutes)"));
            let halves = self.render(scene);
            let grain = (0.5 * metric::rel_mse(&halves[0], [&halves[1]; 2])).sqrt();
            answer.progress(format!("{name}: grain of {:.1}% in either half", 100.0 * grain));
            std::fs::create_dir_all(&self.dir).map_err(fail)?;
            let bytes: Vec<u8> = halves.iter().flatten().flat_map(|p| p.to_array()).flat_map(f32::to_le_bytes).collect();
            std::fs::write(&path, bytes).map_err(fail)?;
            answer.file(&path);
        }
        let v: Vec<f32> = std::fs::read(&path).map_err(fail)?.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let mut first: Vec<V3> = v.chunks_exact(3).map(|c| V3::new(c[0], c[1], c[2])).collect();
        let second = first.split_off(first.len() / 2);
        Ok([first, second])
    }

    fn render(&mut self, scene: &Scene) -> [Vec<V3>; 2] {
        let (w, h) = self.size;
        let mut halves = [Passes::new(w, h), Passes::new(w, h)];
        for p in 0..self.passes.max(2) {
            let set = Settings { w, h, spp: SPP, seed: 1000 + p, exact: true, ..Settings::default() };
            halves[p as usize % 2].add(&trace(scene, &mut self.cache, &set).beauty());
        }
        halves.map(|h| h.light())
    }
}

/// Passes of a picture, added up.
struct Passes {
    w: usize,
    n: u32,
    sum: Vec<V3>,
    /// The brightest one of every pixel.
    most: Vec<V3>,
}

impl Passes {
    fn new(w: usize, h: usize) -> Passes {
        Passes { w, n: 0, sum: vec![V3::ZERO; w * h], most: vec![V3::ZERO; w * h] }
    }

    fn add(&mut self, pass: &[V3]) {
        self.n += 1;
        for ((s, m), p) in self.sum.iter_mut().zip(&mut self.most).zip(pass) {
            *s += *p;
            *m = if p.luma() > m.luma() { *p } else { *m };
        }
    }

    /// Their mean, with the light of sparks shared out.
    fn light(&self) -> Vec<V3> {
        let (n, few) = (self.n as f32, self.n <= 4);
        let calm = self.sum.iter().zip(&self.most).map(|(s, m)| {
            let others = (*s - *m) / (n - 1.0).max(1.0);
            if few || m.luma() <= others.luma() * SPARK { *s / n } else { others }
        });
        let calm: Vec<V3> = calm.collect();
        let sparks: Vec<V3> = self.sum.iter().zip(&calm).map(|(s, c)| *s / n - *c).collect();
        calm.iter().zip(metric::shared_out(&sparks, self.w, NEARBY)).map(|(c, s)| *c + s).collect()
    }
}

/// Hash of everything that decides what the picture shows.
fn fingerprint(s: &Scene) -> u64 {
    let print = |v: &dyn std::fmt::Debug| hash::bytes64(format!("{v:?}").as_bytes());
    let mut h = print(&(LOOK, &s.lights, &s.env, &s.haze, &s.volumes, &s.camera, s.time));
    if s.items.iter().any(|i| i.materials.iter().any(|m| m.drives(Slot::Clear) || m.drives(Slot::Metal))) {
        h = hash::combine64(h, BENT_LOOK);
    }
    if !s.volumes.is_empty() {
        h = hash::combine64(h, CLOUD_LOOK);
    }
    if let Env::Backdrop(_) = &s.env {
        h = hash::combine64(h, BACKDROP_LOOK);
    }
    if let Env::Sky(sky) = &s.env {
        // The painter of the sky can change while the settings stay the same.
        let dome = Dome::new(sky);
        for k in 0..48 {
            let (up, around) = ((k as f32 + 0.5) / 48.0, k as f32 * 2.4);
            let out = (1.0 - up * up).sqrt();
            let d = V3x8::splat(v3(out * around.cos(), up, out * around.sin()));
            h = hash::combine64(h, print(&dome.radiance(d, Fx8::splat(0.01), sky.drift).lane(0)));
        }
    }
    for i in &s.items {
        h = hash::combine64(h, print(&(&i.xf, &i.materials, i.id, i.no_shadow, i.off_camera)));
        let mesh = &i.shape.mesh;
        for v in mesh.p.iter().chain(&mesh.n) {
            h = v.to_array().iter().fold(h, |h, x| (h ^ x.to_bits() as u64).wrapping_mul(0x0000_0100_0000_01b3));
        }
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A spark in one of the passes makes no pixel stand out, and yet its light
    /// is not lost, wherever it is.
    #[test]
    fn sparks_are_shared_out_not_dropped() {
        let (w, h) = (96, 64);
        for at in [0, 30 * w, 20 * w + 41] {
            let mut all = Passes::new(w, h);
            for k in 0..16 {
                let mut pass = vec![V3::ONE; w * h];
                if k == 5 {
                    pass[at] = V3::splat(801.0);
                }
                all.add(&pass);
            }
            let light = all.light();
            let most = light.iter().fold(0.0f32, |m, p| m.max(p.x));
            let more: f32 = light.iter().map(|p| p.x - 1.0).sum();
            assert!(most < 3.0, "{at}: {most}");
            assert!((more - 50.0).abs() < 0.5, "{at}: {more}");
        }
    }
}
