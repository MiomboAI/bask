//! `sea`: open water to the horizon, moving with the clock.
//!
//! One net of particles serves the whole shot, fine where the lens comes
//! close. Each exposure asks the waves where the particles are and where they
//! go. Waves too short for the net are left to the material. Where the land
//! comes up, waves break and leave a belt of foam.

use super::{Conditions, Soil, Viewpoint, Vista, REACH};
use crate::args::Want;
use crate::ast::{Arg, Span};
use crate::build::{Builder, Names};
use crate::error::Result;
use crate::group::Piece;
use crate::material::{Mat, MatRef};
use crate::place::Place;
use crate::value::Val;
use em_base::{v3, Xf, V3};
use em_geo::terrain::{terrain, Edge};
use em_geo::waves::{Waves, Weather};
use em_geo::{Mesh, Shape};
use std::f32::consts::TAU;
use std::rc::Rc;
use std::sync::Arc;

/// Material of water that is given none.
const WATER: &str = "seawater";
/// Wind over the sea when the film does not say, m/s.
const BREEZE: f32 = 6.0;
/// Edges of the net in pixels, along the view as well as across it: from low
/// down waves are seen one behind the other, and what shows of each is as
/// high as it is, not as long as the water it covers.
const EDGE: f32 = 4.5;
const MOST: usize = 1_100_000;
/// Height of waves, trough to crest, below which they only lap, and from which
/// on they break on the shore, cm.
const LAPS: f32 = 12.0;
const BREAKS: f32 = 45.0;
/// How far out from the land there is foam, in wave heights.
const BELT: [f32; 3] = [0.0, 1.5, 4.0];

/// A recorded `sea` statement.
pub struct Sea {
    /// Open water upwind in km, old waves in metres, usual wind in m/s.
    fetch: f32,
    swell: f32,
    breeze: f32,
    skin: MatRef,
    at: Span,
}

impl Sea {
    /// Does one hear it? The waves of a lake or a brook break without a noise.
    pub fn is_open(&self) -> bool {
        self.fetch >= 1.0 || self.swell >= 0.02
    }
}

/// A sea made ready for one shot.
pub struct Swell {
    waves: Waves,
    mat: Mat,
    /// Particles at rest and the triangles between them.
    net: Shape,
    /// Distance to the neighbours of each particle.
    spacing: Vec<f32>,
    /// Share of foam that waves leave at each particle when they break on the
    /// shore, and their height.
    surf: Vec<f32>,
    tall: f32,
    /// How far each lies above the level of the water, towards the horizon.
    rise: Vec<f32>,
}

/// Where waves `tall` cm high break: in water less deep than they are high,
/// and somewhat further out.
fn surf(net: &[V3], tall: f32, soil: &Soil, at: V3) -> Vec<f32> {
    let much = ((tall - LAPS) / (BREAKS - LAPS)).clamp(0.0, 1.0);
    let mut foam = vec![0.0f32; net.len()];
    if much == 0.0 || soil.land.is_none() {
        return foam;
    }
    for (k, out) in BELT.into_iter().enumerate() {
        for i in 0..if out > 0.0 { 6 } else { 1 } {
            let (s, c) = ((i as f32 + 0.5 * k as f32) / 6.0 * TAU).sin_cos();
            let there: Vec<V3> = net.iter().map(|p| *p + at + v3(c, 0.0, s) * (out * tall)).collect();
            for (f, ground) in foam.iter_mut().zip(soil.on(&there)) {
                let shallow = (1.3 + (ground.y - soil.end.rise(ground) - at.y) / tall).clamp(0.0, 1.0);
                *f = f.max(much * shallow * (1.0 - 0.13 * out));
            }
        }
    }
    foam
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

/// Width of the meshes in sight as a share of their distance.
fn grain(net: &[V3], spacing: &[f32], at: V3, view: &Viewpoint) -> f32 {
    let (mut sum, mut n) = (0.0, 0.0);
    for (p, gap) in net.iter().zip(spacing).filter(|(p, _)| view.sees(**p + at, 0.0)) {
        sum += gap / view.nearest(*p + at).len().max(1.0);
        n += 1.0;
    }
    if n > 0.0 { sum / n } else { EDGE * view.pixel }
}

impl Builder<'_> {
    pub(super) fn sea(&mut self, args: &[Arg], at: Span, names: &Names) -> Result<(Sea, Place)> {
        let want = ["fetch", "swell", "breeze"].map(|n| (n.to_string(), Want::Named));
        let got = self.arguments("sea", &want, false, args, names)?;
        let num = |n: &str, d: f32| got.vals.get(n).and_then(|v| v.num()).unwrap_or(d).max(0.0);
        let (fetch, swell, breeze) = (num("fetch", 300.0), num("swell", 0.5), num("breeze", BREEZE));
        let own = got.mat.unwrap_or_else(|| self.skin.dress(MatRef::named(WATER)));
        let mut skin = self.skin.wear(Some(own)).edited(&got.edits);
        self.worn.add(&skin);
        // Nobody has touched it.
        skin.mods.push(("clean".into(), vec![]));
        Ok((Sea { fetch: fetch.max(1e-3), swell, breeze, skin, at }, got.place))
    }

    /// Prepare a sea for the camera of the shot.
    fn swell(&mut self, s: &Sea, v: &Vista, soil: &Soil, now: &Conditions) -> Result<Swell> {
        let (view, wind) = (now.view, &now.wind);
        let weather = Weather { wind: wind.speed.unwrap_or(s.breeze), dir: wind.dir, fetch: s.fetch, swell: s.swell };
        let at = v.at;
        let excess = |e: &Edge| {
            let mid = e.mid + at;
            let to_eye = view.nearest(mid);
            let unseen = if view.sees(mid, e.len) { 1.0 } else { 10.0 };
            e.len / (EDGE * view.pixel * to_eye.len().max(1.0) * unseen)
        };
        let net = terrain(REACH, MOST, &|p, _| vec![0.0; p.len()], &excess);
        let spacing = spacing(&net);
        let waves = Waves::new(&weather, v.id as u32);
        // What the material must know to go on where the net ends.
        let mut skin = s.skin.clone();
        let eye = view.middle();
        let (slope, ripples) = waves.slope_per_octave();
        let told = [
            ("eye", Val::vec3(eye)),
            ("wind", Val::vec3(weather.dir)),
            ("edge", Val::k(grain(&net.p, &spacing, v.at, view))),
            ("slope", Val::k(slope)),
            ("ripples", Val::k(ripples)),
        ];
        skin.sets.extend(told.into_iter().filter(|t| self.takes(&s.skin.name, t.0)).map(|(n, v)| (n.to_string(), v)));
        let mat = self.material(&skin, s.at)?;
        let tall = 4.0 * waves.swing();
        let rise = net.p.iter().map(|p| soil.end.rise(*p + at)).collect();
        Ok(Swell { surf: surf(&net.p, tall, soil, v.at), tall, rise, waves, mat, spacing, net: Shape::new(net) })
    }

    /// The water while the shutter is open.
    pub(super) fn raise_sea(&mut self, s: &Sea, v: &Vista, soil: &Soil, now: &Conditions) -> Result<Option<Piece>> {
        let Some(exposure) = now.exposure else { return Ok(None) };
        let swell = match self.cache.seas.get(&v.id) {
            Some(k) => k.clone(),
            None => {
                let k = Rc::new(self.swell(s, v, soil, now)?);
                self.cache.seas.insert(v.id, k.clone());
                k
            }
        };
        let net = &swell.net.mesh;
        let mut water = swell.waves.at(&net.p, &swell.spacing, self.env.clock.t, exposure);
        for (([foam, _], surf), p) in water.skin.iter_mut().zip(&swell.surf).zip(&water.p) {
            // More of it where a crest comes in.
            *foam = foam.max((surf * (0.8 + p.y / swell.tall)).clamp(0.0, 1.0));
        }
        water.p.iter_mut().zip(&swell.rise).for_each(|(p, rise)| p.y += rise);
        let mesh = Mesh { p: water.p, n: water.n, motion: water.motion, uv: water.skin, tri: net.tri.clone(), ..Mesh::default() };
        Ok(Some(Piece {
            shape: Arc::new(swell.net.moved(mesh)),
            xf: Xf::translate(v.at),
            mats: vec![swell.mat.clone()].into(),
            id: v.id,
            light: None,
            no_shadow: false,
            off_camera: false,
            slight: false,
        }))
    }
}
