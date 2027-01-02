//! Bodies made of others, exactly: `join` makes one of all that stands below its line,
//! `cut` takes all that follows out of the first thing there.

use crate::args::Got;
use crate::ast::{Cmd, Expr, Span, Stmt, StmtKind};
use crate::build::{melted, Builder, Names};
use crate::error::{err, Error, Result};
use crate::group::{Group, Piece};
use crate::limits;
use crate::material::Mat;
use crate::place::Place;
use crate::prims::{self, Prim, D};
use crate::shape::alone;
use crate::sizes::told;
use crate::worked::key;
use em_base::{hash, Aabb, Xf, V3};
use em_field::Input;
use em_geo::Mesh;
use em_solid::{Fault, Solid, Stock};
use std::cell::LazyCell;
use std::sync::Arc;

const JOIN: &str = "join";
const CUT: &str = "cut";

const LONE: &str = "join needs things below it, a line for each: they become one body";
const BLUNT: &str = "cut needs things below it, a line for each: first what is cut, then all that is taken out of it";

/// Heads of blocks. What they say here is said of one without a block.
pub const BODIES: &[Prim] = &[
    Prim { name: JOIN, params: &[], points: false, make: |_| Err(LONE.into()) },
    Prim { name: CUT, params: &[], points: false, make: |_| Err(BLUNT.into()) },
];

/// Does it make one body of others?
pub(crate) fn unites(c: &Cmd) -> bool {
    [JOIN, CUT].contains(&c.head.as_str()) && !c.body.is_empty()
}

impl Builder<'_> {
    /// What a block with such a head makes. What cannot be done with things as coarse as a glance
    /// has them is done with those of a film, or else it is told what is wrong with it.
    pub(crate) fn united(&mut self, c: &Cmd, at: Span, names: &Names) -> Result<(Group, Place)> {
        let got = self.arguments(&c.head, &[], false, &c.args, names)?;
        let (leeway, proof) = (self.cache.grain.leeway, self.cache.proof);
        let mut made = self.one_of(c, &got, at);
        if made.is_err() && (leeway > 0.0 || proof) {
            (self.cache.grain.leeway, self.cache.proof) = (0.0, false);
            made = self.one_of(c, &got, at);
            (self.cache.grain.leeway, self.cache.proof) = (leeway, proof);
        }
        Ok((made?, got.place))
    }

    /// The same of things as they are at hand.
    fn one_of(&mut self, c: &Cmd, got: &Got, at: Span) -> Result<Group> {
        let (head, cut) = (c.head.as_str(), c.head == CUT);
        let (made, right) = self.heard(|b| {
            b.dressed(head, got, |b| {
                let things = b.things(&c.body, cut);
                let bare = b.fitted(b.skin.main());
                Ok((things, b.material(&bare, at)?.stuff))
            })
        });
        let (things, plain) = made?;
        if let Some(t) = things.iter().find(|t| !t.1.is_solid()) {
            return err(t.0, format!("{head} is for what is solid: a lamp, a flame, land or something loose belongs outside of its block"));
        }
        // What moves may miss the others at times. What is said for good may not, unless one of the
        // lines went wrong, which is told already.
        let asked = self.is_authors() && !self.env.timed && right;
        // One thing alone may still be made of several solids.
        if asked && things.len() < if cut { 2 } else { 1 } {
            return err(at, if cut { BLUNT } else { LONE });
        }
        if let Some((at, gap)) = stray(&things, cut).filter(|_| asked) {
            let what = if cut { "does not reach what it is to be taken out of" } else { "touches nothing that it is to be one with" };
            return err(at, format!("this {what}: {} or more lie between them", told(gap)));
        }
        let first = things.first().map_or(Group::default(), |t| t.1.clone());
        let mut others = Group::default();
        things.iter().zip(0..).skip(1).for_each(|(t, i)| others.append(&t.1, i));
        let reach = others.bounds();
        light(head, first.pieces.iter().filter(|p| !cut || near(p, &reach)).chain(&others.pieces)).map_err(|msg| Error::new(at, msg))?;
        let made = if cut { self.less(first, &others, plain) } else { self.whole(first, &others).map(|all| (all, true)) };
        let (all, reached) = made.map_err(|msg| {
            // Most often one of the things has a gap.
            let gaping = things.iter().find(|t| t.1.pieces.iter().any(|p| !p.shape.is_closed()));
            Error::new(gaping.map_or(at, |t| t.0), msg)
        })?;
        match () {
            _ if asked && !reached => err(at, "nothing is cut: what is to be taken out comes near what stands first, but not into it"),
            _ if asked && all.pieces.is_empty() => err(at, "nothing is left: what is taken out covers all of what stands first"),
            _ => Ok(all),
        }
    }

    /// Do something, and tell whether no mistake was found on the way.
    fn heard<T>(&mut self, make: impl FnOnce(&mut Self) -> T) -> (T, bool) {
        let before = std::mem::take(&mut self.errors);
        let made = make(self);
        let own = std::mem::replace(&mut self.errors, before);
        let right = own.is_empty();
        for e in own {
            if !self.errors.contains(&e) {
                self.errors.push(e);
            }
        }
        (made, right)
    }

    /// What each line of the block makes, and where that line is.
    fn things(&mut self, body: &[Stmt], cut: bool) -> Vec<(Span, Group)> {
        let (seed, whole) = (self.env.seed, self.whole);
        let (mut names, mut things) = (Names::new(), vec![]);
        for (k, s) in body.iter().enumerate() {
            // Chance goes by how many of a kind there were before, as in any block.
            let before = body[..k].iter().filter(|o| o.word() == s.word()).count();
            self.env.seed = hash::combine64(seed, before as u64);
            let line = [s.clone()];
            let made = if cut && !things.is_empty() { self.block(&sharp(&line), None, &mut names) } else { self.block(&line, None, &mut names) };
            if made.is_empty() {
                continue;
            }
            if things.is_empty() {
                // The others need not be rounder than can be seen of this one.
                self.whole = whole.max(made.bounds().size().max_comp());
            }
            things.push((s.span, made));
        }
        (self.env.seed, self.whole) = (seed, whole);
        things
    }

    /// One body of all these.
    fn whole(&mut self, mut all: Group, others: &Group) -> std::result::Result<Group, String> {
        all.append(others, 1);
        let (body, mats) = melted(&all.pieces, alone);
        let mesh = &body.mesh;
        let make = || {
            let stock = Stock::new(mesh, |t| lies_along(&mats[mesh.slot_of(t) as usize]));
            let (mut m, from) = stock.solid(0..mesh.tri.len()).and_then(|s| stock.mesh(&s)).map_err(|f| why(JOIN, f))?;
            m.slot = from.iter().map(|t| mesh.slot_of(*t as usize)).collect();
            Ok((m, false))
        };
        let shape = self.shape(same(JOIN, mesh, &mats, |m| lies_along(m) as u64), &[], make)?;
        Ok(Group { pieces: self.piece(shape, mats.into()).pieces, ..all })
    }

    /// Take `tools` out of each piece of `all`. The walls of a cut are made of what cut them, or
    /// where that is the `plain` stuff of all that names no material here, of what is cut. Also
    /// tells whether they reach any of them.
    fn less(&mut self, mut all: Group, tools: &Group, plain: u64) -> std::result::Result<(Group, bool), String> {
        let (body, mats) = melted(&[&all.pieces[..], &tools.pieces].concat(), alone);
        let mesh = &body.mesh;
        let own: usize = all.pieces.iter().map(|p| p.shape.mesh.tri.len()).sum();
        let stock = LazyCell::new(|| Stock::new(mesh, |t| t < own && lies_along(&mats[mesh.slot_of(t) as usize])));
        let tool = LazyCell::new(|| stock.solid(own..mesh.tri.len()));
        let (all_of_it, reach) = (same(CUT, mesh, &mats, |m| 2 * (m.stuff == plain) as u64 + lies_along(m) as u64), tools.bounds());
        let (mut from, mut reached) = (0, false);
        for p in &mut all.pieces {
            let run = from..from + p.shape.mesh.tri.len();
            from = run.end;
            if !near(p, &reach) {
                continue;
            }
            let main = mesh.slot_of(run.start);
            let whole = mesh.part(|t| run.contains(&t));
            let make = || {
                let cut = |tool: &Solid| -> std::result::Result<Mesh, Fault> {
                    let (mut m, of) = stock.mesh(&stock.solid(run.clone())?.cut(tool)?)?;
                    let walls = of.iter().any(|t| *t as usize >= own);
                    if !walls && stock.solid(run.clone())?.common(tool)?.is_empty() {
                        return Ok(whole.clone());
                    }
                    let slot = |t: usize| Some(mesh.slot_of(t)).filter(|s| t < own || mats[*s as usize].stuff != plain).unwrap_or(main);
                    m.slot = of.iter().map(|t| slot(*t as usize)).collect();
                    Ok(m)
                };
                tool.as_ref().map_err(|f| *f).and_then(cut).map(|m| (m, false)).map_err(|f| why(CUT, f))
            };
            let shape = self.shape(hash::combine64(all_of_it, run.start as u64), &[], make)?;
            if shape.mesh.p == whole.p && shape.mesh.tri == whole.tri {
                continue;
            }
            reached = true;
            // It names no material that nothing of it is made of.
            let worn = |slot: usize| shape.mesh.slot.contains(&(slot as u8));
            p.mats = (0..mats.len()).map(|s| mats[if worn(s) { s } else { main as usize }].clone()).collect::<Arc<[_]>>();
            (p.shape, p.xf) = (shape, Xf::ID);
        }
        all.pieces.retain(|p| !p.shape.mesh.tri.is_empty());
        Ok((all, reached))
    }
}

/// The line of a thing that is surely apart from what it should be cut out of or be one with,
/// and how far it is from there at least.
fn stray(things: &[(Span, Group)], cut: bool) -> Option<(Span, f32)> {
    let bounds: Vec<Aabb> = things.iter().map(|t| t.1.bounds()).collect();
    let slack = 1e-5 * bounds.iter().fold(0.0, |m: f32, b| m.max(b.size().max_comp()));
    let gap = |a: &Aabb, b: &Aabb| (a.lo - b.hi).max(b.lo - a.hi).max(V3::ZERO).len();
    let others = &bounds[..if cut { 1 } else { bounds.len() }];
    let nearest = |i: usize| others.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, b)| gap(&bounds[i], b)).reduce(f32::min);
    (cut as usize..things.len()).filter_map(|i| Some((things[i].0, nearest(i)?))).find(|(_, gap)| *gap > slack)
}

/// Can what reaches so far take anything away from this?
fn near(p: &Piece, reach: &Aabb) -> bool {
    !p.slight && p.shape.bounds().transformed(&p.xf).meets(reach)
}

/// Whether these can be joined or cut within some seconds.
fn light<'a>(head: &str, pieces: impl Iterator<Item = &'a Piece>) -> std::result::Result<(), String> {
    match pieces.map(|p| p.shape.mesh.tri.len()).sum::<usize>() {
        all if all > limits::UNITED => Err(format!("{head} takes {} triangles at most, and these bodies have {all}: make them coarser", limits::UNITED)),
        _ => Ok(()),
    }
}

/// The same for bodies made in one way out of one mesh, if what `counts` of its materials is the
/// same as well.
fn same(head: &str, mesh: &Mesh, mats: &[Mat], counts: impl Fn(&Mat) -> u64) -> u64 {
    mats.iter().map(counts).fold(hash::combine64(hash::bytes64(head.as_bytes()), key(mesh)), hash::combine64)
}

/// Does its pattern go by the coordinates that run along a surface?
fn lies_along(m: &Mat) -> bool {
    use Input::*;
    [U, V, Ux, Uy, Uz, Vx, Vy, Vz].into_iter().any(|i| m.mat.program.reads(i))
}

/// The same lines, but what they make has sharp edges where they do not say how round these are:
/// with round ones a hole would be narrower at its ends.
fn sharp(lines: &[Stmt]) -> Vec<Stmt> {
    let is_round = |name: &str| prims::find(name).is_some_and(|p| p.params.iter().any(|(n, d)| *n == "round" && matches!(d, D::Much(r) if *r < 0.0)));
    let named = |c: &Cmd, is: &dyn Fn(&str) -> bool| c.args.iter().any(|a| matches!(&a.e, Expr::Name(n) if is(n)));
    let one = |s: &Stmt| {
        let kind = match &s.kind {
            StmtKind::Cmd(c) => {
                let mut c = Cmd { body: sharp(&c.body), ..c.clone() };
                if (is_round(&c.head) || named(&c, &is_round)) && !named(&c, &|n| n == "round") {
                    c.set("round", 0.0, s.span);
                }
                StmtKind::Cmd(c)
            }
            StmtKind::For(n, e, body) => StmtKind::For(n.clone(), e.clone(), sharp(body)),
            StmtKind::If(e, yes, no) => StmtKind::If(e.clone(), sharp(yes), sharp(no)),
            other => other.clone(),
        };
        Stmt { kind, span: s.span }
    };
    lines.iter().map(one).collect()
}

/// Why something cannot be joined or cut.
fn why(head: &str, f: Fault) -> String {
    match f {
        Fault::Open(p) => {
            let [x, y, z] = p.map(|v| told(v as f32));
            format!("{head} is for bodies that are closed all round: this has a gap at {x},{y},{z}, or is a mere sheet")
        }
        f => format!("{head} cannot be done exactly: {f}"),
    }
}
