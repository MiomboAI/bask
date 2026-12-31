//! Shadow rays: requested while shading, traced together afterwards.

use super::{work, Paths, Shift, Tracer};
use crate::frame::{Part, PARTS};
use crate::matter::Sight;
use em_base::V3;

/// Light on its way to a path vertex.
pub(super) struct ShadowRay {
    pub sight: Sight,
    pub path: u32,
    /// Light by `Part`: a first rough surface feeds two of them at once.
    pub light: [V3; PARTS],
    /// If somebody asks for it: how far it will have come at the lens, as
    /// `Paths::way` counts, or `ALWAYS`; and whether it is that of a lamp on the
    /// first rough surface, or in a mirror before that.
    pub way: f32,
    pub edge: bool,
    /// How the lens moves where it is seen, if that is known and it is bright.
    pub shift: Option<Shift>,
}

impl Tracer<'_> {
    pub(super) fn resolve_shadows(&mut self, p: &mut Paths) {
        let mut jobs = std::mem::take(&mut self.shadows);
        for j in jobs.iter().filter(|j| !j.sight.open) {
            let i = j.path as usize;
            p.work[i] += work::SHADOW + work::SHADOW_STEP * p.steps[i];
        }
        if let Some(log) = &mut p.log {
            jobs.iter().filter(|j| j.edge).for_each(|j| log.ask(j.path as usize, j.way));
        }
        self.r.dim(&mut self.machine, &mut jobs.iter_mut().map(|j| &mut j.sight).collect::<Vec<_>>());
        for j in jobs.iter().filter(|j| !j.sight.is_dark()) {
            for (sum, light) in p.light.iter_mut().zip(j.light) {
                sum[j.path as usize] += light * j.sight.left;
            }
            if let Some(log) = &mut p.log {
                log.note(j.path as usize, &j.light.map(|light| light * j.sight.left), j.way, j.edge);
            }
            if let Some(shift) = j.shift {
                p.note(j.path as usize, (j.light[Part::Air as usize] + j.light[Part::Shine as usize]) * j.sight.left, shift);
            }
        }
        self.shadows = jobs;
        self.shadows.clear();
    }
}
