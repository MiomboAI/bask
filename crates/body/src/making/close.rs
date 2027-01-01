//! Which faces of a form are close to each other, one over the other along an axis: only there
//! may it be too thin or too narrow, and only there lines have to go through it.

use super::cells::Marks;
use super::form::Form;
use super::spans::{across, Grid, ALONG, BESIDE};
use super::tree::{Boxes, Tree};
use super::{gaps, holes, thick};
use crate::lines::{middles, within};
use crate::wide::{cross, dot, sub, wide, W3};
use std::array::from_fn;
use std::ops::Range;

/// What there is between two faces of which one is over the other.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Between {
    Matter,
    Air,
}

/// Two faces with little between them.
#[derive(Copy, Clone, Debug)]
pub struct Pair {
    pub what: Between,
    /// The axis along which one is over the other, and the one below and the one above.
    pub axis: usize,
    pub faces: [u32; 2],
    /// By how much the way from one to the other leans against that, as a cosine.
    pub lean: f64,
}

/// The cosine of the angle by which two faces of a pin look against each other at least: those of
/// one with three sides do so by a half.
const AGAINST: f64 = 0.4;

/// Which faces of a form are close to each other.
pub struct Close<'a> {
    pub tree: &'a Tree<'a>,
    /// All that are over each other, all but level, and close enough to be of interest.
    pub pairs: Vec<Pair>,
    /// Whether matter may be thin somewhere between faces that are not level, as in a pin.
    pub pointed: bool,
}

impl<'a> Close<'a> {
    pub fn of(tree: &'a Tree) -> Close<'a> {
        let form = tree.form;
        let near = form.touch as f32;
        let far = [form.most(|l| holes::reach(l).max(thick::reach(l))), form.most(gaps::reach)].map(long);
        // What is straight through a pin from a face of it is no farther away than this.
        let thin = form.most(thick::reach) as f32 + near;
        let mut close = Close { tree, pairs: vec![], pointed: false };
        let may = |close: &Close, a: &Boxes, b: &Boxes| {
            let level = a.level(b) & a.over(b, near, far);
            // One such place is enough.
            if close.pointed { level } else { level | a.against(b) & a.meet(b, thin) }
        };
        tree.walk(&mut close, may, |close, two| {
            close.pointed = close.pointed || is_pointed(form, two, thin as f64);
            over(form, two, far, true, |pair| close.pairs.push(pair));
        });
        close
    }

    /// All pairs with matter between them that is no thicker than a wall has to be, level or not.
    pub fn all_thin(&self) -> Vec<Pair> {
        let form = self.tree.form;
        let (near, far) = (form.touch as f32, [long(form.most(|l| l.wall)), f32::NEG_INFINITY]);
        let mut pairs = vec![];
        self.tree.walk(&mut pairs, |_, a, b| a.over(b, near, far), |pairs, two| over(form, two, far, false, |pair| pairs.push(pair)));
        pairs
    }

    /// The lines of each grid on which two of these faces have no more between them than `most`
    /// says of them, cm, and those beside these lines.
    pub fn lines<'p>(&self, grids: &[Grid; 3], pairs: impl Iterator<Item = &'p Pair>, most: impl Fn(u32, u32) -> Option<f64>) -> [Marks; 3] {
        let mut marks = grids.each_ref().map(|g| Marks::none(g.many));
        for pair in pairs {
            if let Some(most) = most(pair.faces[0], pair.faces[1]) {
                self.between(grids, pair, most, |y, x| marks[pair.axis].lay(y, x));
            }
        }
        marks.map(Marks::spread)
    }

    /// Does any line meet both of these faces with no more than `most` cm between them?
    pub fn are_near(&self, grids: &[Grid; 3], pair: &Pair, most: f64) -> bool {
        let mut any = false;
        self.between(grids, pair, most, |_, x| any |= !x.is_empty());
        any
    }

    /// The lines that meet both of these faces with no more than `most` cm between them.
    pub fn between(&self, grids: &[Grid; 3], pair: &Pair, most: f64, lay: impl FnMut(usize, Range<usize>)) {
        let grid = &grids[pair.axis];
        let long = [0.5 * self.tree.form.touch, most / pair.lean].map(|l| l / grid.grain);
        grid.between(pair.faces.map(|t| self.tree.form.body.tri[t as usize]), long, lay);
    }
}

/// Does anything straight in from one of two faces come out at the other, no farther away than
/// this? Of all pins there are faces somewhere that look at least so much against each other,
/// and of an edge that is not as sharp as that nothing is told.
fn is_pointed(form: &Form, two: [u32; 2], thin: f64) -> bool {
    let looks = two.map(|t| form.looks[t as usize]);
    if dot(looks[0], looks[1]) > -AGAINST {
        return false;
    }
    let p = two.map(|t| form.body.tri[t as usize].map(|i| wide(form.body.p[i as usize])));
    [(0, 1), (1, 0)].into_iter().any(|(a, b)| {
        let deep = |q: W3| dot(sub(p[a][0], q), looks[a]);
        let comes_out = |all: &[W3]| all.iter().any(|q| deep(*q) > form.touch) && all.iter().any(|q| deep(*q) < thin);
        let beside = |k: usize| {
            let ((lo, hi), (from, to)) = (reach(p[a], k), reach(p[b], k));
            let way = -thin * looks[a][k];
            from > hi + way.max(0.0) || to < lo + way.min(0.0)
        };
        comes_out(&p[b]) && !(0..3).any(beside) && comes_out(&over_each(p[a], looks[a], p[b]))
    })
}

/// The corners of what of a triangle is straight over or under another that looks this way.
fn over_each(own: [W3; 3], look: W3, other: [W3; 3]) -> Vec<W3> {
    let mut left = other.to_vec();
    for k in 0..3 {
        let side = cross(look, sub(own[(k + 1) % 3], own[k]));
        let within = |q: W3| dot(sub(q, own[k]), side);
        let mut cut = Vec::with_capacity(left.len() + 1);
        for (q, next) in left.iter().zip(left.iter().cycle().skip(1)) {
            let (here, there) = (within(*q), within(*next));
            cut.extend(Some(*q).filter(|_| here >= 0.0));
            if here * there < 0.0 {
                let on = here / (here - there);
                cut.push(from_fn(|k| q[k] + on * (next[k] - q[k])));
            }
        }
        left = cut;
    }
    left
}

/// Along which axes one of two faces is over the other with no more between them than so much
/// matter, or air, and, if it has to be so, all but level with it.
fn over(form: &Form, two: [u32; 2], far: [f32; 2], only_level: bool, mut found: impl FnMut(Pair)) {
    let Form { looks, body, touch, .. } = form;
    let looks = two.map(|t| looks[t as usize]);
    let p = two.map(|t| body.tri[t as usize].map(|i| body.p[i as usize]));
    for axis in 0..3 {
        let [a, b] = looks.map(|l| l[axis]);
        if a * b >= 0.0 {
            continue;
        }
        let (_, lean, level) = across(looks, from_fn(|k| if k == axis { 1.0 } else { 0.0 }));
        if lean < ALONG || only_level && !level {
            continue;
        }
        let reach = p.map(|p| (p[0][axis].min(p[1][axis]).min(p[2][axis]), p[0][axis].max(p[1][axis]).max(p[2][axis])));
        // Matter begins at the one that looks down, and air at the one that looks up.
        for (what, below, far) in [(Between::Matter, usize::from(b < 0.0), far[0]), (Between::Air, usize::from(a < 0.0), far[1])] {
            let above = 1 - below;
            if reach[above].0 - reach[below].1 <= far && reach[above].1 - reach[below].0 > 0.5 * *touch as f32 {
                found(Pair { what, axis, faces: [two[below], two[above]], lean });
            }
        }
    }
}

/// How far what is so thick or wide goes along a line at most: what leans more is seen better
/// along another axis. It is a little more than that, for it is rounded.
fn long(thick: f64) -> f32 {
    (thick / ALONG * (1.0 + 1e-5)) as f32 + 1e-6
}

impl Grid {
    fn corners(&self, t: [u32; 3]) -> [W3; 3] {
        t.map(|i| self.p[i as usize])
    }

    /// Mark the lines that meet a triangle.
    pub fn cover(&self, t: [u32; 3], marks: &mut Marks) {
        let p = self.corners(t);
        let [across, rows] = [0, 1].map(|k| reach(p, k));
        for y in middles((rows.0 - BESIDE, rows.1 + BESIDE), self.many[1]) {
            let (lo, hi) = within(p, y as f64 + 0.5, across);
            marks.lay(y, middles((lo - BESIDE, hi + BESIDE), self.many[0]));
        }
    }

    /// The lines that meet two triangles, one over the other, and go so far from the first to the
    /// second.
    fn between(&self, two: [[u32; 3]; 2], [least, most]: [f64; 2], mut lay: impl FnMut(usize, Range<usize>)) {
        let [a, b] = two.map(|t| self.corners(t));
        let both = |k: usize| {
            let (a, b) = (reach(a, k), reach(b, k));
            (a.0.max(b.0) - BESIDE, a.1.min(b.1) + BESIDE)
        };
        let (across, rows) = (both(0), both(1));
        if middles(across, self.many[0]).is_empty() || middles(rows, self.many[1]).is_empty() {
            return;
        }
        // How far it is from one to the other goes up as evenly as both of them do.
        let rises = [a, b].map(rise);
        let far = |x: f64, y: f64| Some(rises[1]?.at(x, y) - rises[0]?.at(x, y));
        for y in middles(rows, self.many[1]) {
            let row = y as f64 + 0.5;
            let ((a0, a1), (b0, b1)) = (within(a, row, reach(a, 0)), within(b, row, reach(b, 0)));
            let (mut lo, mut hi) = (a0.max(b0).max(across.0), a1.min(b1).min(across.1));
            if let (Some(zero), Some(one)) = (far(0.0, row), far(1.0, row)) {
                let step = one - zero;
                for (from, to) in [(least - BESIDE.min(0.5 * least), 1.0), (most + BESIDE, -1.0)].map(|(at, side)| (side * (at - zero), side * step)) {
                    // Where `to` times x is at least `from`.
                    match to {
                        _ if to > 1e-9 => lo = lo.max(from / to),
                        _ if to < -1e-9 => hi = hi.min(from / to),
                        _ if from > 1e-3 => hi = f64::NEG_INFINITY,
                        _ => {}
                    }
                }
            }
            if hi >= lo - 2.0 * BESIDE {
                lay(y, middles((lo - BESIDE, hi + BESIDE), self.many[0]));
            }
        }
    }
}

fn reach([a, b, c]: [W3; 3], k: usize) -> (f64, f64) {
    (a[k].min(b[k]).min(c[k]), a[k].max(b[k]).max(c[k]))
}

/// How high the plane of a triangle is over a grid: where it begins, and how much it rises to
/// both sides.
#[derive(Copy, Clone)]
struct Rise {
    from: W3,
    by: [f64; 2],
}

impl Rise {
    fn at(&self, x: f64, y: f64) -> f64 {
        self.from[2] + self.by[0] * (x - self.from[0]) + self.by[1] * (y - self.from[1])
    }
}

/// None if it stands all but upright.
fn rise([a, b, c]: [W3; 3]) -> Option<Rise> {
    let n = cross(sub(b, a), sub(c, a));
    let flat = n[0].abs().max(n[1].abs());
    (n[2].abs() > 1e-4 * flat).then(|| Rise { from: a, by: [-n[0] / n[2], -n[1] / n[2]] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::Body;
    use crate::making::cells::Cells;
    use crate::making::form::Piece;
    use crate::making::spans::Spans;
    use crate::making::{Craft, SLACK};
    use em_base::{v3, Xf, V3};
    use em_geo::shapes::{extrude, rounded_box};

    /// Holes close to each other and to an edge, a slot, an edge as sharp as a knife, a pin and a
    /// sheet, all of it turned a little: whatever is too thin or too narrow along any line of
    /// all is so along the few that are laid.
    #[test]
    fn every_line_that_tells_something_is_laid() {
        let circle = |r: f32, x: f32, y: f32, many: usize| (0..many).map(|k| (k as f32 / many as f32 * std::f32::consts::TAU).sin_cos()).map(|(s, c)| (x + r * c, y + r * s)).collect::<Vec<_>>();
        let outline = [(-2.0, -1.0), (2.0, -1.0), (2.0, 0.0), (0.3, 0.1), (0.28, 1.0), (0.24, 1.0), (0.2, 0.1), (-0.3, 0.1), (-0.32, -0.3), (-0.332, -0.3), (-0.312, 0.1), (-1.0, 0.1), (-1.5, 1.4), (-2.0, 0.3)];
        let mut m = extrude(&outline, &[circle(0.4, -1.55, -0.55, 48), circle(0.3, -0.8, -0.65, 7), circle(0.35, 1.0, -0.6, 64)], 0.8, 0.02);
        for (size, at) in [(v3(0.03, 1.0, 0.03), v3(1.2, 1.0, 0.7)), (v3(1.0, 0.03, 0.5), v3(1.0, 0.86, -0.2))] {
            let mut block = rounded_box(size, 0.0, 1);
            block.transform(&Xf::translate(at));
            m.append(&block);
        }
        for turned in [Xf::ID, Xf { x: v3(0.96, 0.28, 0.0), y: v3(-0.28, 0.96, 0.0), ..Xf::ID }] {
            let mut m = m.clone();
            m.transform(&turned);
            let body = Body::new(&m);
            let form = Form::of(&[Piece { body: &body, xf: Xf::ID, crafts: vec![Some(Craft::Printed); body.runs.len()] }], V3::ZERO);
            let (tree, grids, limits) = (Tree::of(&form), Grid::all(&form), Craft::Printed.limits());
            let close = Close::of(&tree);
            let some = |what, pairs: &[Pair], most: f64| close.lines(&grids, pairs.iter().filter(|p| p.what == what), |_, _| Some(most)).map(Cells::from);
            let walls = some(Between::Matter, &close.pairs, SLACK * limits.wall);
            let gaps = some(Between::Air, &close.pairs, gaps::reach(limits));
            let points = some(Between::Matter, &close.all_thin(), limits.wall);
            assert!(close.pointed);
            let mut told = [0; 3];
            for (k, grid) in grids.iter().enumerate() {
                let all = Cells::from(Marks::all(grid.many));
                let spans = Spans::of(&form, grid, &all);
                for (s, at) in spans.all.iter().zip(spans.places()) {
                    let next = spans.line(at).map(|j| spans.all[j]).find(|n| n.lo > s.hi);
                    let mut judge = |of: usize, from: u32, to: u32, long: f64, most: f64, laid: &[Cells; 3], only_level: bool| {
                        let (_, lean, level) = across([from, to].map(|t| form.looks[t as usize]), grid.ways[2]);
                        if long * lean < most && lean >= ALONG && long > form.touch && (level || !only_level) {
                            told[of] += 1;
                            assert!(laid[k].number(at).is_some(), "{of}: {long} along {k} at {at:?}");
                        }
                    };
                    judge(0, s.from, s.to, s.hi - s.lo, SLACK * limits.wall, &walls, true);
                    judge(1, s.from, s.to, s.hi - s.lo, limits.wall, &points, false);
                    next.into_iter().for_each(|n| judge(2, s.to, n.from, n.lo - s.hi, gaps::reach(limits), &gaps, true));
                }
                assert!(laid_part(&walls[k], grid) < 0.5 && laid_part(&gaps[k], grid) < 0.2);
            }
            assert!(told.iter().all(|n| *n > 20), "{told:?}");
        }
    }

    fn laid_part(cells: &Cells, grid: &Grid) -> f64 {
        cells.count as f64 / (grid.many[0] * grid.many[1]) as f64
    }
}
