//! `sea`: open water to the horizon, moving with the clock.
//!
//! One net of particles serves the whole shot, fine where the lens comes
//! close. Each exposure asks the waves where the particles are and where they
//! go. Waves too short for the net are left to the material.

use super::{Conditions, Vista, REACH};
use crate::args::Want;
use crate::ast::{Arg, Span};
use crate::build::{Builder, Names};
use crate::error::Result;
use crate::group::Piece;
use crate::material::{Mat, MatRef};
use crate::place::Place;
use crate::value::Val;
use em_base::Xf;
use em_geo::terrain::{terrain, Edge};
use em_geo::waves::{Waves, Weather};
use em_geo::{Mesh, Shape};
use std::rc::Rc;
use std::sync::Arc;

/// Material of water that is given none.
const WATER: &str = "seawater";
/// Wind over the sea when the film does not say, m/s.
const BREEZE: f32 = 6.0;
/// Edges of the net in pixels.
const EDGE: f32 = 2.5;
const MOST: usize = 700_000;

/// A recorded `sea` statement.
pub struct Sea {
    /// Open water upwind in km, old waves in metres, usual wind in m/s.
    fetch: f32,
    swell: f32,
    breeze: f32,
    skin: MatRef,
    at: Span,
}

/// A sea made ready for one shot.
pub struct Swell {
    waves: Waves,
    mat: Mat,
    /// Particles at rest and the triangles between them.
    net: Shape,
    /// Distance to the neighbours of each particle.
    spacing: Vec<f32>,
}

/// Mean length of the edges at each vertex.
fn spacing(m: &Mesh) -> Vec<f32> {
    let mut sum = vec![(0.0f32, 0.0f32); m.p.len()];
    for t in &m.tri {
        for k in 0..3 {
            let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
            let l = (m.p[a] - m.p[b]).len();
            for i in [a, b] {
                sum[i] = (sum[i].0 + l, sum[i].1 + 1.0);
            }
        }
    }
    sum.iter().map(|s| s.0 / s.1.max(1.0)).collect()
}

impl Builder<'_> {
    pub(super) fn sea(&mut self, args: &[Arg], at: Span, names: &Names) -> Result<(Sea, Place)> {
        let want = ["fetch", "swell", "breeze"].map(|n| (n.to_string(), Want::Named));
        let got = self.arguments("sea", &want, false, args, names)?;
        let num = |n: &str, d: f32| got.vals.get(n).and_then(|v| v.num()).unwrap_or(d).max(0.0);
        let (fetch, swell, breeze) = (num("fetch", 300.0), num("swell", 0.5), num("breeze", BREEZE));
        let mut skin = got.mat.unwrap_or_else(|| MatRef { name: WATER.into(), ..MatRef::default() }).edited(&got.edits);
        // Nobody has touched it.
        skin.mods.push(("clean".into(), vec![]));
        Ok((Sea { fetch: fetch.max(1e-3), swell, breeze, skin, at }, got.place))
    }

    /// Prepare a sea for the camera of the shot.
    fn swell(&mut self, s: &Sea, v: &Vista, now: &Conditions) -> Result<Swell> {
        let (view, wind) = (now.view, &now.wind);
        let weather = Weather { wind: wind.speed.unwrap_or(s.breeze), dir: wind.dir, fetch: s.fetch, swell: s.swell };
        let excess = |e: &Edge| {
            let mid = e.mid + v.at;
            let to_eye = view.nearest(mid);
            let unseen = if view.sees(mid, e.len) { 1.0 } else { 10.0 };
            let long = 1.0 / e.n.dot(to_eye.norm()).abs().max(1e-3).sqrt();
            e.len / (EDGE * view.pixel * to_eye.len().max(1.0) * long * unseen)
        };
        let net = terrain(REACH, MOST, &|p, _| vec![0.0; p.len()], &excess);
        let waves = Waves::new(&weather, v.id as u32);
        // What the material must know to go on where the net ends.
        let mut skin = s.skin.clone();
        let eye = view.middle();
        let told = [
            ("eye", Val::vec3(eye)),
            ("wind", Val::vec3(weather.dir)),
            ("edge", Val::k(EDGE * view.pixel)),
            ("slope", Val::k(waves.slope_per_octave())),
        ];
        skin.sets.extend(told.into_iter().filter(|t| self.takes(&s.skin.name, t.0)).map(|(n, v)| (n.to_string(), v)));
        let mat = self.material(&skin, s.at)?;
        Ok(Swell { waves, mat, spacing: spacing(&net), net: Shape::new(net) })
    }

    /// The water while the shutter is open.
    pub(super) fn raise_sea(&mut self, s: &Sea, v: &Vista, now: &Conditions) -> Result<Option<Piece>> {
        let Some(exposure) = now.exposure else { return Ok(None) };
        let swell = match self.cache.seas.get(&v.id) {
            Some(k) => k.clone(),
            None => {
                let k = Rc::new(self.swell(s, v, now)?);
                self.cache.seas.insert(v.id, k.clone());
                k
            }
        };
        let net = &swell.net.mesh;
        let water = swell.waves.at(&net.p, &swell.spacing, self.env.clock.t, exposure);
        let mesh = Mesh {
            p: water.p,
            n: water.n,
            motion: water.motion,
            uv: water.foam.iter().zip(&water.gust).map(|(&f, &g)| [f, g]).collect(),
            tri: net.tri.clone(),
            slot: vec![],
        };
        Ok(Some(Piece {
            shape: Arc::new(swell.net.moved(mesh)),
            xf: Xf::translate(v.at),
            mats: vec![swell.mat.clone()].into(),
            id: v.id,
            light: None,
            no_shadow: false,
            off_camera: false,
        }))
    }
}
