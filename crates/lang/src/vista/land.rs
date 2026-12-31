//! `land`: the surface everything stands on, from the toes to the horizon.

use super::{Horizon, Viewpoint, Vista, REACH};
use crate::args::Want;
use crate::ast::{Arg, Span};
use crate::build::{Builder, Names};
use crate::error::{Error, Result};
use crate::group::Piece;
use crate::material::Mat;
use crate::place::Place;
use crate::sizes::counted;
use em_base::{hash, v3, Xf, V3};
use em_field::{at_point, Input, Program};
use em_geo::terrain::{terrain, Edge};

/// Triangles at which refinement stops, whatever is still missing.
const MOST: usize = 1_000_000;

/// Objects rest on relief as felt over this radius, cm.
const FOOT: f32 = 2.0;

pub struct Land {
    /// Height over `p`, if a shape was given.
    shape: Option<Program>,
    /// Its material, whose relief is the land's as well: dunes and hills are
    /// treatments like any other.
    mat: Mat,
    /// What to subtract so that the origin lies at height 0, whatever the
    /// relief.
    level: f32,
    key: u64,
    at: Span,
}

impl Land {
    /// Heights as seen with samples `spacing` apart.
    fn heights(&self, p: &[V3], spacing: impl Fn(usize) -> f32 + Copy) -> Vec<f32> {
        let field = |f: &Program, p: &[V3]| {
            let at = |i, k: usize| match i {
                Input::Foot => spacing(k) * 0.25,
                i => at_point(i, p[k], 0.0),
            };
            f.eval(p.len(), at).swap_remove(0).into_iter().map(counted)
        };
        let mut h = match &self.shape {
            Some(f) => field(f, p).map(|h| h - self.level).collect(),
            None => vec![-self.level; p.len()],
        };
        if let Some(d) = &self.mat.displace {
            let q: Vec<V3> = p.iter().zip(&h).map(|(p, &h)| v3(p.x, h, p.z)).collect();
            h.iter_mut().zip(field(d, &q)).for_each(|(h, d)| *h += d);
        }
        h
    }

    /// Heights at some places as felt by a foot.
    pub fn over(&self, p: &[V3]) -> Vec<f32> {
        self.heights(p, |_| FOOT)
    }

    /// Height at one place.
    pub fn at(&self, x: f32, z: f32) -> f32 {
        self.over(&[v3(x, 0.0, z)])[0]
    }

    /// Height at the centre of a patch of half size `r`, and the slopes of
    /// the plane that fits it best.
    pub fn lie(&self, x: f32, z: f32, r: f32) -> (f32, f32, f32) {
        let p = [(-r, 0.0), (r, 0.0), (0.0, -r), (0.0, r), (0.0, 0.0)].map(|(a, b)| v3(x + a, 0.0, z + b));
        let h = self.heights(&p, |_| r.max(FOOT));
        (h.iter().sum::<f32>() / 5.0, (h[1] - h[0]) / (2.0 * r), (h[3] - h[2]) / (2.0 * r))
    }
}

impl Builder<'_> {
    pub(super) fn land(&mut self, args: &[Arg], at: Span, names: &Names) -> Result<(Land, Place)> {
        let want = [("height".into(), Want::Field)];
        let got = self.arguments("land", &want, false, args, names)?;
        let shape = match got.fields.get("height") {
            Some((e, span)) => Some(self.field(e, *span, 1..=1)?),
            None => None,
        };
        let mat = self.surface(got.mat, &got.edits, at)?;
        let key = hash::combine64(mat.key, shape.as_ref().map_or(0x1a9d, |f| f.key()));
        let mut land = Land { shape, mat, level: 0.0, key, at };
        land.level = land.at(0.0, 0.0);
        land.key = hash::combine64(land.key, land.level.to_bits() as u64);
        Ok((land, got.place))
    }

    pub(super) fn raise_land(&mut self, l: &Land, v: &Vista, end: &Horizon, view: &Viewpoint) -> Result<Piece> {
        let key = [view.key(), v.at.y.to_bits() as u64, end.key()].into_iter().fold(l.key, hash::combine64);
        let at = v.at;
        let mesh = || {
            let excess = |e: &Edge| {
                let mid = e.mid + at;
                let to_eye = view.nearest(mid);
                // The size of a pixel there; out of the picture only shadows
                // and reflections are left to notice anything.
                let unseen = if view.sees(mid, e.len) { 1.0 } else { 8.0 };
                let away = to_eye.len().max(1.0) * unseen;
                let (px, net) = (view.pixel * away, view.net * away);
                // Seen at a low angle a pixel is long, and shading in it
                // averages out over its length; outlines do not.
                let long = 1.0 / e.n.dot(to_eye.norm()).abs().max(1e-3).sqrt();
                let outline = (e.len / (3.0 * px)).min(e.error / (0.35 * px));
                // A picture of shapes shows less of how it is shaded, but what lies on it must not come to lie under it.
                let shading = (e.len / (3.0 * net * long)).min(e.error / (0.02 * e.len));
                (e.len / (40.0 * px * long)).max(outline).max(shading)
            };
            let heights = |p: &[V3], s: &[f32]| l.heights(p, |k| s[k]).iter().zip(p).map(|(h, p)| h + end.rise(*p + at)).collect();
            Ok((terrain(REACH, MOST, &heights, &excess), false))
        };
        Ok(Piece {
            shape: self.shape(key, &[], mesh).map_err(|msg| Error { span: l.at, msg })?,
            xf: Xf::translate(v.at),
            mats: vec![l.mat.clone()].into(),
            id: v.id,
            light: None,
            no_shadow: false,
            off_camera: false,
            slight: false,
        })
    }
}
