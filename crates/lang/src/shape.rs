//! From a primitive's mesh to a finished shape: fields over the surface,
//! bending, relief, and the cache that keeps shapes from being built twice.

use crate::ast::{Expr, Span};
use crate::build::Builder;
use crate::error::{err, Result};
use crate::limits;
use crate::material::Mat;
use crate::sizes;
use crate::solid::Functions;
use crate::value::S;
use em_base::{hash, v3, V3};
use em_field::{at_point, Graph, Input, Program, N};
use em_geo::{Mesh, Shape, Sites};
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::Arc;

/// Every shape that was built, by what it was made from.
#[derive(Default)]
pub struct Shapes {
    kept: HashMap<u64, Arc<Shape>>,
    /// Triangles of all of them.
    held: usize,
    /// There is no end to those that depend on the clock: only the shapes of
    /// this instant and of the one before are kept.
    passing: [HashMap<u64, Arc<Shape>>; 2],
    /// When the shot began, and what each object that changes with the clock
    /// looked like then. Most only move their corners about.
    began: Option<f32>,
    first: HashMap<u64, Arc<Shape>>,
    opening: bool,
}

impl Shapes {
    pub fn new_shot(&mut self) {
        *self = Shapes { kept: std::mem::take(&mut self.kept), held: self.held, ..Shapes::default() };
    }

    /// Now everything is built as it is at time `t`.
    pub fn new_instant(&mut self, t: f32) {
        self.opening = *self.began.get_or_insert(t) == t;
        self.passing.swap(0, 1);
        self.passing[0].clear();
    }

    fn get(&mut self, key: u64) -> Option<Arc<Shape>> {
        if let Some(s) = self.kept.get(&key).or_else(|| self.passing[0].get(&key)) {
            return Some(s.clone());
        }
        // Still the same as an instant ago.
        let s = self.passing[1].remove(&key)?;
        self.passing[0].insert(key, s.clone());
        Some(s)
    }

    fn keep(&mut self, key: u64, mesh: Mesh) -> Arc<Shape> {
        self.held += mesh.tri.len();
        let s = Arc::new(Shape::new(mesh));
        self.kept.insert(key, s.clone());
        s
    }

    /// Add what the object `id` looks like at this instant. It is always
    /// built from its first shape, never from the last one, so that a frame
    /// does not depend on which others were made before it.
    fn pass(&mut self, key: u64, mesh: Mesh, id: u64) -> Arc<Shape> {
        let s = Arc::new(match self.first.get(&id).filter(|f| f.mesh.is_built_like(&mesh)) {
            Some(first) => first.moved(mesh),
            None => Shape::new(mesh),
        });
        if self.opening {
            self.first.entry(id).or_insert_with(|| s.clone());
        }
        self.passing[0].insert(key, s.clone());
        s
    }
}

impl Builder<'_> {
    /// What `make` reads from the clock is what it shows now.
    pub(crate) fn at_once<T>(&mut self, make: impl FnOnce(&mut Self) -> T) -> T {
        let outer = std::mem::replace(&mut self.env.momentary, true);
        let made = make(self);
        self.env.momentary = outer;
        made
    }

    /// Compile an expression over `p`; a list gives one output per component.
    pub(crate) fn field(&mut self, e: &Expr, at: Span, want: RangeInclusive<usize>) -> Result<Program> {
        self.in_graph(e, at, want, |_, v| v)
    }

    /// Compile a deformation `p -> p'`: the new place, then its derivatives
    /// along x, y and z.
    pub(crate) fn bend(&mut self, e: &Expr, at: Span) -> Result<Program> {
        self.in_graph(e, at, 3..=3, with_slopes)
    }

    /// The functions that a body is given by: one list, or none, for each
    /// parameter that takes some.
    pub(crate) fn functions(&mut self, lists: &[Option<&(Expr, Span)>]) -> Result<Functions> {
        let mut g = Graph::sharp();
        let mut all = vec![];
        for list in lists {
            all.push(match list {
                Some((e, at)) => self.nodes(e, *at, &mut g, 1..=usize::MAX)?,
                None => vec![],
            });
        }
        Ok(Functions::new(g, all))
    }

    fn in_graph(
        &mut self,
        e: &Expr,
        at: Span,
        want: RangeInclusive<usize>,
        outputs: impl FnOnce(&mut Graph, Vec<N>) -> Vec<N>,
    ) -> Result<Program> {
        let mut g = Graph::new();
        let nodes = self.nodes(e, at, &mut g, want)?;
        let nodes = outputs(&mut g, nodes);
        Ok(g.compile(&nodes))
    }

    /// An expression over `p` as nodes of a graph, one for each of its components.
    fn nodes(&mut self, e: &Expr, at: Span, g: &mut Graph, want: RangeInclusive<usize>) -> Result<Vec<N>> {
        let outer = self.env.graph.replace(std::mem::take(g));
        let v = self.env.value(e, at);
        *g = std::mem::replace(&mut self.env.graph, outer).expect("set above");
        let parts = v?.parts();
        if !want.contains(&parts.len()) {
            return err(at, match want.end() {
                1 => "expected a single number that depends on p".to_string(),
                n => format!("expected {} to {n} numbers that depend on p", want.start()),
            });
        }
        let node = |s| match s {
            S::N(n) => n,
            S::K(k) => g.k(k),
        };
        Ok(parts.into_iter().map(node).collect())
    }

    /// Shape for `key`, generated on first use. Materials that bend it or have
    /// real relief move the mesh, so they are part of the key. The first one
    /// has the say about how it is bent: parts of one body stay together.
    pub(crate) fn shape(
        &mut self,
        key: u64,
        mats: &[Mat],
        make: impl FnOnce() -> std::result::Result<Mesh, String>,
    ) -> std::result::Result<Arc<Shape>, String> {
        let reliefs = || mats.iter().filter_map(|m| m.displace.as_ref());
        let bend = mats.first().and_then(|m| m.warp.as_ref());
        let key = bend.into_iter().chain(reliefs()).fold(key, |k, d| hash::combine64(k, d.key()));
        if let Some(s) = self.cache.shapes.get(key) {
            return Ok(s);
        }
        let mut mesh = make()?;
        if mesh.is_full() {
            return Err(format!("it comes to more than {} triangles: make fewer of it, or make it coarser", Mesh::MOST));
        }
        if self.cache.shapes.held + mesh.tri.len() > limits::TRIANGLES {
            return Err(format!("with this the film comes to more than {} triangles: let things be copies of one, or make them coarser", limits::TRIANGLES));
        }
        if let Some(b) = bend {
            mesh.fold(|s| bent(b, s));
        }
        if reliefs().next().is_some() {
            mesh.displace(|s| relief(mats, s));
        }
        if !mesh.mend(sizes::MOST) {
            return Err("nothing of it is within 100 km: its formula comes to no number, or to one far too large".into());
        }
        let (shapes, id) = (&mut self.cache.shapes, self.env.seed);
        Ok(if self.env.timed { shapes.pass(key, mesh, id) } else { shapes.keep(key, mesh) })
    }
}

/// A place and then its derivatives along x, y and z.
pub(crate) fn with_slopes(g: &mut Graph, place: Vec<N>) -> Vec<N> {
    let turn: Vec<N> = (0..3).flat_map(|axis| place.iter().map(move |&c| (c, axis))).map(|(c, a)| g.deriv(c, a)).collect();
    [place, turn].concat()
}

/// Bend a mesh by a program from `Builder::bend`.
pub fn warp(mesh: &mut Mesh, bend: &Program) {
    mesh.warp(|s| bent(bend, s));
}

fn bent(bend: &Program, s: &Sites) -> Vec<[V3; 4]> {
    let v = bend.eval(s.p.len(), |i, k| at_site(i, s, k));
    let vec = |k: usize, first: usize| v3(v[first][k], v[first + 1][k], v[first + 2][k]);
    (0..s.p.len()).map(|k| [0, 3, 6, 9].map(|first| vec(k, first))).collect()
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
