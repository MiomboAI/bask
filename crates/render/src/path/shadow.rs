//! Shadow rays: requested while shading, traced together afterwards.

use super::{Paths, Tracer};
use crate::frame::PARTS;
use crate::matter::Sight;
use crate::media;
use em_base::hash::{combine, Rng};
use em_base::V3;

/// Light on its way to a path vertex.
pub(super) struct ShadowRay {
    pub sight: Sight,
    pub path: u32,
    /// Light by `Part`: a first rough surface feeds two of them at once.
    pub light: [V3; PARTS],
    /// Heading for the sun, which scenery can hide.
    pub sun: bool,
}

impl Tracer<'_> {
    pub(super) fn resolve_shadows(&mut self, p: &mut Paths) {
        let mut jobs = std::mem::take(&mut self.shadows);
        let mut sights: Vec<&mut Sight> = jobs.iter_mut().map(|j| &mut j.sight).collect();
        self.r.matter.dim(&mut self.machine, &mut sights);
        let mut sunny: Vec<&mut Sight> = jobs.iter_mut().filter(|j| j.sun).map(|j| &mut j.sight).collect();
        self.r.dim_sun(&mut self.machine, &mut sunny);
        for j in jobs.iter().filter(|j| !j.sight.is_dark()) {
            let i = j.path as usize;
            let ray = &j.sight.ray;
            let mut left = j.sight.left;
            if let Some(h) = &self.r.scene.haze {
                let len = if ray.tmax.is_finite() { ray.tmax } else { self.r.haze_ahead(h, ray.o, ray.d) };
                left = left * media::through_haze(h, ray.o, ray.d, len);
            }
            for v in &self.r.scene.volumes {
                let mut rng = Rng::new(combine(p.seed[i], p.index[i]));
                left = left * media::volume(v, &mut self.machine, ray, self.r.scene.time, &mut rng).0;
            }
            for (sum, light) in p.light.iter_mut().zip(j.light) {
                sum[i] += light * left;
            }
        }
        self.shadows = jobs;
        self.shadows.clear();
    }
}
