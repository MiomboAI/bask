//! Paths aimed at things too small for paths from the picture to find.

use super::cone::Beside;
use super::{Errand, Paths, Tracer};
use crate::frame::{Part, Settings};
use crate::media::offset;
use crate::prepare::Prepared;
use em_base::V3;
use em_geo::{Hit, Ray};

/// A ray from the lens and the thing it is known to meet.
pub(crate) struct Aim {
    pub ray: Ray,
    pub hit: Hit,
    /// Shutter time.
    pub s: f32,
    pub seed: u32,
    pub index: u32,
}

/// The light that each of the things sends back along its ray. What the way
/// from the lens adds to it and takes from it is left out.
pub(crate) fn sent(r: &Prepared, set: &Settings, aims: &[Aim]) -> Vec<V3> {
    let mut p = Paths::new(aims.len());
    let mut hits = Vec::with_capacity(aims.len());
    p.spread.fill(r.scene.camera.half_pixel(set.w));
    // What other rays of a pixel see is not what these stand for.
    p.beside.fill(Beside::Unknown);
    for (i, a) in aims.iter().enumerate() {
        let at = a.ray.o + a.ray.d * a.hit.t;
        let near = offset(at).min(a.hit.t);
        p.turn(i, at - a.ray.d * near, a.ray.d);
        (p.seed[i], p.index[i], p.s[i], p.weight[i]) = (a.seed, a.index, a.s, 1.0);
        p.foot[i] = p.spread[i] * a.hit.t;
        hits.push(Hit { t: near, ..a.hit });
    }
    Tracer::new(r, set, Errand::Picture).follow(&mut p, hits);
    let whole = |i: usize| Part::ALL.iter().fold(V3::ZERO, |s, k| s + p.light[*k as usize][i]);
    (0..aims.len()).map(whole).map(|l| if l.is_finite() { l } else { V3::ZERO }).collect()
}
