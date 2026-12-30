//! A mesh made fit for other programs.
//!
//! A mesh for pictures has several corners at one place: one for each of the
//! faces that meet at an edge, and one for each of the pieces that it was put
//! together from. Other programs go by which corners are the same. So it is
//! found out which are one; every solid is closed then, and turned so that all
//! of it faces outwards.

use crate::mend::Net;
use crate::wide::{dot, normal, six_volumes, wide};
use em_base::{Aabb, Xf, V3};
use em_geo::Mesh;
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Body {
    /// Corners and their normals, one long. Where the surface has an edge, a
    /// place has one corner for each side of it.
    pub p: Vec<V3>,
    pub n: Vec<V3>,
    /// For every corner the first of those that are one with it.
    pub one: Vec<u32>,
    /// Those of one material together.
    pub tri: Vec<[u32; 3]>,
    /// Slots of materials, and which triangles are theirs.
    pub runs: Vec<(usize, Range<usize>)>,
    /// How many sides of triangles have no neighbour: a solid has none.
    pub open: usize,
}

impl Body {
    pub fn new(mesh: &Mesh) -> Body {
        let mut net = Net::new(mesh);
        let open = net.mend();
        let mut runs: Vec<(usize, Range<usize>)> = vec![];
        for (t, &s) in net.slot.iter().enumerate() {
            match runs.last_mut() {
                Some((slot, range)) if *slot == s as usize => range.end = t + 1,
                _ => runs.push((s as usize, t..t + 1)),
            }
        }
        Body { p: net.p, n: net.n, one: net.one, tri: net.tri, runs, open }
    }

    /// Is it closed all around?
    pub fn is_solid(&self) -> bool {
        self.open == 0
    }

    /// Its triangles as they face outwards where `xf` puts it: a mirror turns
    /// them round.
    pub fn outwards(&self, xf: &Xf) -> impl Iterator<Item = [u32; 3]> + '_ {
        let mirrored = xf.det() < 0.0;
        self.tri.iter().map(move |&[a, b, c]| if mirrored { [a, c, b] } else { [a, b, c] })
    }

    /// The same after `xf`.
    pub fn changed(&self, xf: &Xf) -> Body {
        let back = xf.inverse();
        Body {
            p: self.p.iter().map(|p| xf.point(*p)).collect(),
            n: self.n.iter().map(|n| back.normal_by_inverse(*n).norm()).collect(),
            tri: self.outwards(xf).collect(),
            ..self.clone()
        }
    }

    /// The box around it where `xf` puts it.
    pub fn bounds(&self, xf: &Xf) -> Aabb {
        self.p.iter().fold(Aabb::EMPTY, |mut b, &p| {
            b.grow(xf.point(p));
            b
        })
    }

    /// The longest side of that box.
    pub fn size(&self, xf: &Xf) -> f64 {
        self.bounds(xf).size().max_comp() as f64
    }

    /// Every place once, however many corners are there, and which of them each
    /// corner is at.
    pub fn joints(&self) -> (Vec<V3>, Vec<u32>) {
        let mut at = vec![0u32; self.p.len()];
        let mut places = Vec::with_capacity(self.p.len());
        for (i, &one) in self.one.iter().enumerate() {
            if one as usize == i {
                at[i] = places.len() as u32;
                places.push(self.p[i]);
            } else {
                at[i] = at[one as usize];
            }
        }
        (places, at)
    }

    /// Volume, if it is closed, and surface.
    pub fn measure(&self) -> (f64, f64) {
        let c = self.p.first().copied().unwrap_or(V3::ZERO);
        self.tri.iter().fold((0.0, 0.0), |(volume, area), t| {
            let q = t.map(|i| wide(self.p[i as usize] - c));
            (volume + six_volumes(q) / 6.0, area + 0.5 * dot(normal(q), normal(q)).sqrt())
        })
    }
}
