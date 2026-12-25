//! From a primitive's mesh to a finished shape: fields over the surface,
//! bending, relief, and the cache that keeps every shape built only once.

use crate::ast::{Expr, Span};
use crate::build::Builder;
use crate::error::{err, Result};
use crate::material::Mat;
use crate::value::S;
use em_base::{hash, v3, V3};
use em_field::{at_point, Graph, Input, Program, N};
use em_geo::{Mesh, Shape, Sites};
use std::ops::RangeInclusive;
use std::sync::Arc;

/// Most expressions one body may be the intersection of.
pub const MOST: usize = 6;

impl Builder<'_> {
    /// Compile an expression over `p`; a list gives one output per component.
    pub(crate) fn field(&mut self, e: &Expr, at: Span, want: RangeInclusive<usize>) -> Result<Program> {
        self.in_graph(e, at, want, |_, v| v)
    }

    /// Compile a deformation `p -> p'`: the new place, then its derivatives
    /// along x, y and z.
    pub(crate) fn bend(&mut self, e: &Expr, at: Span) -> Result<Program> {
        self.in_graph(e, at, 3..=3, |g, place| {
            let turn: Vec<N> = (0..3).flat_map(|axis| place.iter().map(move |&c| (c, axis))).map(|(c, a)| g.deriv(c, a)).collect();
            [place, turn].concat()
        })
    }

    fn in_graph(
        &mut self,
        e: &Expr,
        at: Span,
        want: RangeInclusive<usize>,
        outputs: impl FnOnce(&mut Graph, Vec<N>) -> Vec<N>,
    ) -> Result<Program> {
        let outer = self.env.graph.replace(Graph::new());
        let v = self.env.value(e, at);
        let mut g = std::mem::replace(&mut self.env.graph, outer).expect("set above");
        let parts = v?.parts();
        if !want.contains(&parts.len()) {
            return err(at, match want.end() {
                1 => "expected a single number that depends on p".to_string(),
                n => format!("expected {} to {n} numbers that depend on p", want.start()),
            });
        }
        let nodes = parts.into_iter().map(|s| match s {
            S::N(n) => n,
            S::K(k) => g.k(k),
        });
        let nodes = nodes.collect();
        let nodes = outputs(&mut g, nodes);
        Ok(g.compile(&nodes))
    }

    /// Shape for `key`, generated on first use. Materials with real relief
    /// move the mesh, so they are part of the key.
    pub(crate) fn shape(
        &mut self,
        key: u64,
        mats: &[Mat],
        make: impl FnOnce() -> std::result::Result<Mesh, String>,
    ) -> std::result::Result<Arc<Shape>, String> {
        let reliefs = || mats.iter().filter_map(|m| m.displace.as_ref());
        let key = reliefs().fold(key, |k, d| hash::combine64(k, d.key()));
        if let Some(s) = self.cache.shapes.get(&key) {
            return Ok(s.clone());
        }
        let mut mesh = make()?;
        if reliefs().next().is_some() {
            mesh.displace(|s| relief(mats, s));
        }
        let s = Arc::new(Shape::new(mesh));
        self.cache.shapes.insert(key, s.clone());
        Ok(s)
    }
}

/// Bend a mesh by a program from `Builder::bend`.
pub fn warp(mesh: &mut Mesh, bend: &Program) {
    mesh.warp(|s| {
        let v = bend.eval(s.p.len(), |i, k| at_site(i, s, k));
        let vec = |k: usize, first: usize| v3(v[first][k], v[first + 1][k], v[first + 2][k]);
        (0..s.p.len()).map(|k| [0, 3, 6, 9].map(|first| vec(k, first))).collect()
    });
}

/// Height of the relief at each site; every material moves its own faces.
fn relief(mats: &[Mat], s: &Sites) -> Vec<f32> {
    let mut out = vec![0.0; s.p.len()];
    for (slot, m) in mats.iter().enumerate() {
        let Some(d) = &m.displace else { continue };
        let own: Vec<usize> = (0..out.len()).filter(|&i| (s.slot[i] as usize).min(mats.len() - 1) == slot).collect();
        let h = d.eval(own.len(), |i, k| at_site(i, s, own[k]));
        own.iter().zip(&h[0]).for_each(|(&i, &h)| out[i] = h);
    }
    out
}

fn at_site(i: Input, s: &Sites, k: usize) -> f32 {
    let n: V3 = s.n[k];
    match i {
        Input::Nx => n.x,
        Input::Ny => n.y,
        Input::Nz => n.z,
        Input::U => s.uv[k][0],
        Input::V => s.uv[k][1],
        i => at_point(i, s.p[k], 0.0),
    }
}
