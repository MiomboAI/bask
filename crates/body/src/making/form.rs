//! A thing as it is to be made: all pieces of it where they belong, seen from the point that
//! it is modelled around.

use super::{Craft, Limits};
use crate::body::Body;
use crate::wide::{dot, normal, unit, wide, W3};
use em_base::{Xf, V3};
use em_geo::{Mesh, Shape};
use std::array::from_fn;

/// Places closer than this, cm, and this part of the size of a thing touch: that is how
/// exactly they are known.
const NEAR: f64 = 2e-5;
const ROUNDED: f64 = 4e-7;

/// How far lines through a thing are apart, cm, if it is not too large for that: finer than
/// any wall or gap that matters.
const FINE: f64 = 0.015;
/// Across the middle one of its sides there are so many at least.
const ACROSS: f64 = 24.0;
/// So many go through it one way, and no more.
const MOST: f64 = 200_000.0;

/// What is so close to a box that is looked at, cm, is looked at as well.
const BESIDE: f64 = 0.05;
/// From corner to corner of something round the surface turns by more than this. Less is
/// rounding.
const TURN: f32 = 1e-4;
/// A box around nothing.
const NOTHING: [W3; 2] = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];

/// One body of a thing.
#[derive(Clone)]
pub struct Piece<'a> {
    pub body: &'a Body,
    /// Where it stands in the world, in which y is up.
    pub xf: Xf,
    /// How each of its runs is made, if anybody makes it.
    pub crafts: Vec<Option<Craft>>,
}

#[derive(Clone)]
pub struct Form {
    /// All of it. Its solids are told by numbers.
    pub body: Body,
    pub solid: Vec<u32>,
    pub solids: usize,
    /// Of every triangle.
    pub craft: Vec<Option<Craft>>,
    /// Each of those once.
    pub crafts: Vec<Craft>,
    pub looks: Vec<W3>,
    pub up: W3,
    pub lo: W3,
    pub hi: W3,
    /// So close to each other two places are one.
    pub touch: f64,
    /// How far apart lines through it are, whichever way they go: what is found is to be the
    /// same from every side.
    pub grain: f64,
    /// They only go through this box, if not all of it is of interest.
    pub only: Option<[W3; 2]>,
}

impl Form {
    /// All these pieces of a thing that is modelled around `origin`.
    pub fn of(pieces: &[Piece], origin: V3) -> Form {
        // Of several pieces the one that stands upright tells how the thing is turned: others
        // may be turned within it.
        let turned = pieces.iter().map(|p| square(&p.xf)).reduce(|a, b| if b.y.y > a.y.y + 1e-4 { b } else { a }).unwrap_or(Xf::ID);
        let back = Xf { o: origin, ..turned }.inverse();
        let mut body = Body::default();
        let mut craft = vec![];
        for piece in pieces {
            let own = piece.body.changed(&(back * piece.xf));
            let (corners, first) = (body.p.len() as u32, body.tri.len());
            body.p.extend(own.p);
            body.n.extend(own.n);
            body.one.extend(own.one.iter().map(|i| i + corners));
            body.tri.extend(own.tri.iter().map(|t| t.map(|i| i + corners)));
            for ((slot, run), how) in own.runs.into_iter().zip(&piece.crafts) {
                craft.extend(run.clone().map(|_| *how));
                body.runs.push((slot, first + run.start..first + run.end));
            }
            body.open += own.open;
        }
        let looks = body.tri.iter().map(|t| unit(normal(t.map(|i| wide(body.p[i as usize]))))).collect();
        let reach = body.bounds(&Xf::ID);
        let (solid, solids) = body.solids();
        let mut crafts: Vec<Craft> = pieces.iter().flat_map(|p| p.body.runs.iter().zip(&p.crafts)).filter(|((_, run), _)| !run.is_empty()).filter_map(|r| *r.1).collect();
        crafts.sort_unstable();
        crafts.dedup();
        let touch = NEAR + ROUNDED * reach.size().max_comp() as f64;
        Form { grain: grain(wide(reach.size())), only: None, solid, solids, craft, crafts, looks, up: unit(wide(back.vector(V3::Y))), lo: wide(reach.lo), hi: wide(reach.hi), touch, body }
    }

    /// The box around those of its solids that count.
    pub fn around(&self, counts: impl Fn(u32) -> bool) -> [W3; 2] {
        let own = (0..).zip(self.boxes()).filter(|(s, _)| counts(*s)).map(|b| b.1);
        own.fold(NOTHING, |[a, b], [lo, hi]| [from_fn(|k| a[k].min(lo[k])), from_fn(|k| b[k].max(hi[k]))])
    }

    /// The box around each of its solids.
    pub fn boxes(&self) -> Vec<[W3; 2]> {
        let mut all = vec![NOTHING; self.solids];
        for (t, s) in self.body.tri.iter().zip(&self.solid) {
            for p in t.map(|i| wide(self.body.p[i as usize])) {
                let [lo, hi] = &mut all[*s as usize];
                (*lo, *hi) = (from_fn(|k| lo[k].min(p[k])), from_fn(|k| hi[k].max(p[k])));
            }
        }
        all
    }

    /// Look only at what is in this box or just beside it, and more closely.
    pub fn within(self, [lo, hi]: [W3; 2]) -> Form {
        let (lo, hi): (W3, W3) = (from_fn(|k| lo[k] - BESIDE), from_fn(|k| hi[k] + BESIDE));
        Form { grain: grain(from_fn(|k| (hi[k] - lo[k]).max(0.0))), only: Some([lo, hi]), ..self }
    }

    /// For rays that go through it.
    pub fn shape(&self) -> Shape {
        Shape::new(Mesh { p: self.body.p.clone(), n: self.body.n.clone(), tri: self.body.tri.clone(), ..Mesh::default() })
    }

    /// How far the surface looks another way at a corner of a triangle than that does itself, as
    /// a cosine: one that stands for something round does.
    pub fn turns(&self, t: u32) -> f64 {
        self.body.tri[t as usize].iter().map(|i| dot(wide(self.body.n[*i as usize]), self.looks[t as usize])).fold(1.0, f64::min)
    }

    /// How wide something round is of which a triangle is a part, at most, if one looks at it from
    /// within, as at the wall of a hole: the surface looks more and more towards the other side.
    pub fn hollow(&self, t: u32) -> Option<f64> {
        let corners = self.body.tri[t as usize].map(|i| i as usize);
        (0..3).map(|k| [corners[k], corners[(k + 1) % 3]]).filter_map(|[a, b]| {
            let [way, turn] = [self.body.p[b] - self.body.p[a], self.body.n[b] - self.body.n[a]];
            (turn.dot(way) < -TURN * way.len()).then(|| 2.0 * (way.len() / turn.len()) as f64)
        }).reduce(f64::max)
    }

    /// The most that a limit of the crafts comes to by which it is made, cm.
    pub fn most(&self, limit: impl Fn(Limits) -> f64) -> f64 {
        self.crafts.iter().map(|c| limit(c.limits())).fold(0.0, f64::max)
    }

    /// The sides of the box around it.
    pub fn size(&self) -> W3 {
        from_fn(|k| self.hi[k] - self.lo[k])
    }
}

/// How far lines are apart that go through a box with these sides.
fn grain(mut sides: W3) -> f64 {
    sides.sort_by(f64::total_cmp);
    FINE.min(sides[1] / ACROSS).max((sides[1] * sides[2] / MOST).sqrt()).max(1e-9)
}

/// How something is turned, but by a quarter as often as it takes for its top to be up and
/// its front to be in front.
fn square(xf: &Xf) -> Xf {
    let ways = [xf.x, xf.y, xf.z].map(|w| w.norm());
    let nearest = |of: &dyn Fn(V3) -> f32| ways.into_iter().max_by(|a, b| of(*a).abs().total_cmp(&of(*b).abs())).map(|w| if of(w) < 0.0 { -w } else { w }).unwrap_or(V3::Y);
    let y = nearest(&|w| w.y);
    let x = nearest(&|w| if w.dot(y).abs() > 0.5 { 0.0 } else { w.x });
    Xf { x, y, z: x.cross(y), o: V3::ZERO }
}
