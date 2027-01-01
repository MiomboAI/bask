//! Solids of one body that stand in each other, as the spokes of a wheel do in its
//! rim, are made one before they go into a file: what prints, mills or weighs them
//! elsewhere finds one skin, and no wall within.

use crate::model::{Model, TOLD};
use em_base::par;
use em_body::{Body, Overlap};
use em_geo::Mesh;
use em_solid::Stock;

/// Triangles of a body at most. One with more is cloth or a plant, which nobody builds,
/// and takes longer than one cares to wait.
const MOST: usize = 60_000;
/// What a body fills is found along lines, and comes out the same but for this share.
const SAME: f64 = 5e-3;

impl Model {
    /// The same of bodies that are one solid each, as far as that can be done. One of
    /// which it is not certain stays as it is.
    pub fn joined(mut self) -> Model {
        let made = par::map(self.bodies.len(), |k| whole(&self.bodies[k]));
        self.bodies.iter_mut().zip(made).for_each(|(body, whole)| *body = whole.unwrap_or_else(|| std::mem::take(body)));
        self
    }
}

/// One of the solids of a body, if there are several in one place.
fn whole(body: &Body) -> Option<Body> {
    let before = Overlap::of(body).filter(|o| body.tri.len() <= MOST && o.more > TOLD * o.filled)?;
    let mut mesh = Mesh { p: body.p.clone(), n: body.n.clone(), uv: vec![[0.0; 2]; body.p.len()], tri: body.tri.clone(), ..Mesh::default() };
    mesh.slot = body.runs.iter().flat_map(|(slot, run)| run.clone().map(|_| *slot as u8)).collect();
    let stock = Stock::new(&mesh, |_| false);
    let (mut made, from) = stock.solid(0..mesh.tri.len()).and_then(|s| stock.mesh(&s)).ok()?;
    made.slot = from.iter().map(|t| mesh.slot_of(*t as usize)).collect();
    let made = Body::new(&made);
    let after = Overlap::of(&made)?;
    // What the parts are made of goes by the order of the runs.
    let alike = made.runs.iter().map(|r| r.0).eq(body.runs.iter().map(|r| r.0));
    (alike && after.more <= TOLD * after.filled && (after.filled - before.filled).abs() <= SAME * before.filled).then_some(made)
}
