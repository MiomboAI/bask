//! What a sketch cannot show.
//!
//! It knows neither haze nor smoke nor flames, clear things show in it what is right
//! behind them but throw no light, and what is as small as its pixels, like the grass of a
//! meadow, takes it longer than following a few paths. A picture that has much of any of
//! these is better traced. How much that is has been found out with films: up to there
//! sketches of them were like the final picture, and quicker.

use super::eye::Eye;
use super::places::{Places, STEP};
use super::smooth::Sites;
use crate::media;
use crate::prepare::Prepared;
use em_base::{par, Mx8, LANES};
use em_geo::Ray;
use std::fmt;

/// What a picture has too much of.
#[derive(Copy, Clone, PartialEq, Debug)]
pub enum Lack {
    Haze,
    Smoke,
    Clear,
    Small,
}

/// From which share of the picture on that is.
const MUCH: [(Lack, f32); 4] = [(Lack::Haze, 0.0125), (Lack::Smoke, 5e-4), (Lack::Clear, 0.1), (Lack::Small, 0.3)];

impl fmt::Display for Lack {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Lack::Haze => "haze",
            Lack::Smoke => "flames, steam and smoke",
            Lack::Clear => "what so much glass or water does to light",
            Lack::Small => "so much that is small",
        })
    }
}

impl Lack {
    /// That of a picture of which the `places` are known.
    pub(super) fn of(r: &Prepared, eye: &Eye, places: &Places) -> Option<Lack> {
        let g = places.g;
        let far = !(r.scene.haze.is_none() && r.clouds.is_empty());
        let line = |y: usize| {
            let mut sum = [0.0; 3];
            for x in (0..g.w).step_by(LANES) {
                let site = |dx: isize, y: usize| Sites::of(places.sites.along(x as isize + dx, y));
                let here = site(0, y);
                let like = |there: Option<usize>| there.map_or(Mx8::splat(false), |y| here.alike(&site(0, y)));
                let beside = here.alike(&site(-1, y)) | here.alike(&site(1, y));
                let lonely = here.some() & !(beside | like(y.checked_sub(1)) | like(Some(y + 1).filter(|y| *y < g.h)));
                let near = eye.near(here.p).to_array();
                for i in 0..LANES.min(g.w - x) {
                    sum[2] += lonely.has(i) as u8 as f32;
                    if far {
                        let d = eye.way((x + i) * STEP, y * STEP);
                        let dist = if here.some().has(i) { 1.0 / (near[i] * d.dot(eye.ahead)) } else { f32::INFINITY };
                        sum[0] += haze(r, eye, d, dist);
                        sum[1] += smoke(r, &Ray { o: eye.at, d, tmin: 0.0, tmax: dist });
                    }
                }
            }
            sum
        };
        let lines = if (!far && g.w * g.h < 32_768) || g.w * g.h < 512 || par::threads() <= 1 {
            (0..g.h).map(line).collect()
        } else {
            par::map(g.h, line)
        };
        let [haze, smoke, small] = [0, 1, 2].map(|k| lines.iter().map(|l| l[k]).sum::<f32>());
        let much = |(lack, share): &(Lack, f32)| {
            let sum = match lack {
                Lack::Haze => haze,
                Lack::Smoke => smoke,
                Lack::Clear => places.clear() as f32,
                Lack::Small => small,
            };
            sum > share * (g.w * g.h) as f32
        };
        MUCH.iter().find(|m| much(m)).map(|m| m.0)
    }
}

/// The share of the light that haze keeps from the eye.
fn haze(r: &Prepared, eye: &Eye, d: em_base::V3, dist: f32) -> f32 {
    r.scene.haze.as_ref().map_or(0.0, |h| {
        let len = if dist.is_finite() { dist } else { r.haze_ahead(h, eye.at, d) };
        1.0 - media::through_haze(h, eye.at, d, len).luma()
    })
}

/// The share that smoke does, or all if it glows.
fn smoke(r: &Prepared, ray: &Ray) -> f32 {
    let mut most = 0.0f32;
    r.clouds.cross(ray, true, [0.5; 2], |p| most = most.max(if p.emit.max_comp() > 0.0 { 1.0 } else { 1.0 - p.trans.luma() }));
    most
}
