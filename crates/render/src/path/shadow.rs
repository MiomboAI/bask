//! Shadow rays: requested while shading, traced together afterwards.

use super::{Paths, Tracer};
use crate::frame::PARTS;
use crate::media;
use em_base::hash::{combine, Rng};
use em_base::V3;
use em_geo::Ray;

/// Light that arrives at a path vertex unless something is in the way.
pub(super) struct ShadowRay {
    pub ray: Ray,
    pub s: f32,
    pub path: u32,
    /// Light by `Part`: a first rough surface feeds two of them at once.
    pub light: [V3; PARTS],
    /// Heading for the sun, which scenery can hide.
    pub sun: bool,
}

impl Tracer<'_> {
    pub(super) fn resolve_shadows(&mut self, p: &mut Paths) {
        let jobs = std::mem::take(&mut self.shadows);
        for j in &jobs {
            if self.r.world.blocked(j.ray, j.s) || (j.sun && self.r.sun_hidden(j.ray)) {
                continue;
            }
            let i = j.path as usize;
            let mut tr = V3::ONE;
            for v in &self.r.scene.volumes {
                let mut rng = Rng::new(combine(p.seed[i], p.index[i]));
                tr = tr * media::volume(v, &mut self.machine, &j.ray, self.r.scene.time, &mut rng).0;
            }
            for (sum, light) in p.light.iter_mut().zip(j.light) {
                sum[i] += light * tr;
            }
        }
        self.shadows = jobs;
        self.shadows.clear();
    }
}
