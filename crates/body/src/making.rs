//! What about a thing cannot be made, or will break.
//!
//! Lines go through it along all three axes, side by side and as far apart everywhere, and
//! tell where there is matter and where there is none. They find what is too thin or too
//! narrow, and that is measured then between the faces themselves. Only those lines are laid
//! that may tell something: where faces are close to each other, where one hangs over nothing,
//! and between solids that may hang together.

mod apart;
mod cells;
mod close;
mod corners;
mod form;
mod gaps;
mod hang;
mod holes;
mod near;
mod round;
mod spans;
mod thick;
mod tree;

pub use form::{Form, Piece};

use crate::wide::{cross, dot, unit, wide, W3};
use crate::CRACK;
use apart::Loose;
use cells::{Cells, Marks};
use close::Close;
use spans::{Grid, Span, Spans};
use std::array::from_fn;
use thick::Thin;
use tree::Tree;

/// How something is made.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Craft {
    /// Of plastic, layer upon layer, by a nozzle of .4 mm.
    Printed,
    /// Cut out of metal.
    Milled,
}

/// What a craft can do, cm.
#[derive(Copy, Clone)]
pub struct Limits {
    /// A wall is at least so thick: two lines of a nozzle, or what stands up to a cutter.
    pub wall: f64,
    /// If nothing of it is farther than `reach` from something thicker, so thick will do.
    pub held: f64,
    pub reach: f64,
    /// A gap within one piece is so wide.
    pub gap: f64,
    /// Things that are made one by one fit as close as this. Closer than that they neither
    /// touch nor are apart.
    pub fit: f64,
}

impl Craft {
    pub const fn limits(self) -> Limits {
        match self {
            Craft::Printed => Limits { wall: 0.08, held: 0.04, reach: 0.5, gap: 0.02, fit: 0.01 },
            Craft::Milled => Limits { wall: 0.05, held: 0.03, reach: 0.5, gap: 0.05, fit: 5e-4 },
        }
    }
}

/// What is as large as it has to be comes out a little smaller where it is round, for it has
/// flat faces there.
const SLACK: f64 = 0.92;
/// What is less than so many lines wide is looked at more closely.
const THIN: f64 = 6.0;
/// But of a thing with so many triangles nothing is, and of no more than so many solids.
const LARGE: usize = 500_000;
const CLOSER: usize = 16;
/// What is no higher than this over the lowest place lies on the plate, cm.
const ON: f64 = 0.01;

#[derive(Clone, Debug)]
pub enum Fault {
    /// So many sides of its faces have no neighbour: it has no inside.
    Open(usize),
    /// A wall or a pin is only so thick. How much there is of a wall, cm2.
    Thin { thick: f64, area: Option<f64> },
    /// A hole so wide has only so much left beside it, where it should be `least`.
    Hole { wide: f64, wall: f64, least: f64 },
    /// What is made in one go has only so wide a gap in it.
    Slot { wide: f64 },
    /// What is made one by one is only so far apart.
    Gap { wide: f64 },
    /// It is in so many pieces, of which one so large is so far from others.
    Loose { pieces: usize, size: W3, off: Option<f64> },
    /// It reaches so far out over nothing, or from one side to the other, or begins there, and
    /// so much of it needs something under it, cm2. It would not if the axis stood up of
    /// which this is the number, or down.
    Hangs { far: Option<f64>, bridge: bool, area: f64, instead: Option<(usize, bool)> },
    /// So many inner corners are sharp, of which the longest is so long.
    Corners { count: usize, long: f64 },
}

/// A fault, for whom it is one, and where, in the space of the thing.
#[derive(Clone, Debug)]
pub struct Found {
    pub fault: Fault,
    pub craft: Craft,
    pub at: W3,
}

/// All that is wrong with a thing, the worst of each kind. `beside` tells whether other
/// things hold the pieces of it together.
pub fn faults(form: &Form, beside: impl Fn() -> bool) -> Vec<Found> {
    let Some(&first) = form.crafts.first() else { return vec![] };
    if form.body.open > 0 {
        let at = from_fn(|k| 0.5 * (form.lo[k] + form.hi[k]));
        return vec![Found { fault: Fault::Open(form.body.open), craft: first, at }];
    }
    let tree = Tree::of(form);
    let close = Close::of(&tree);
    let grids = Grid::all(form);
    let mut found = vec![];
    // What is left beside a hole is told as such, and not as a wall.
    let (hole, beside_it) = holes::near_an_edge(form, &close, &grids).unzip();
    let thin = thinnest(form, &close, &grids, |t| beside_it.as_ref().is_some_and(|b| b[t as usize]));
    // Lines may miss a wall like that, and then nothing seems to hold up what is on it.
    let missed = thin.iter().any(|t| t.thick > 0.0 && t.thick < form.grain);
    found.extend(thin.into_iter().map(|t| Found { fault: Fault::Thin { thick: t.thick, area: t.area }, craft: t.craft, at: t.at }));
    found.extend(hole.map(|h| Found { fault: Fault::Hole { wide: h.wide, wall: h.wall, least: h.least }, craft: h.craft, at: h.at }));
    let joined = apart::joined(&tree, &grids, &alone(form));
    let one = |a: u32, b: u32| joined[a as usize] == joined[b as usize];
    for &craft in &form.crafts {
        let limits = craft.limits();
        // A printer makes all pieces in one go, and a cutter one by one.
        let gap = gaps::narrow(form, &close, &grids, craft, limits.gap, |a, b| match craft {
            _ if a == b => Some(form.touch),
            _ if one(a, b) => Some(CRACK),
            Craft::Printed => Some(form.touch),
            Craft::Milled => None,
        });
        let gap = gap.map(|g| (Fault::Slot { wide: g.wide }, g.at)).or_else(|| {
            let gap = gaps::narrow(form, &close, &grids, craft, limits.fit, |a, b| (!one(a, b)).then_some(form.touch));
            gap.map(|g| (Fault::Gap { wide: g.wide }, g.at))
        });
        found.extend(gap.map(|(fault, at)| Found { fault, craft, at }));
    }
    let loose = if joined.iter().all(|first| *first == joined[0]) || beside() { None } else { loose(&tree, &grids, &joined) };
    // What is put together of several stuffs does not stand on a printer as it does here.
    if loose.is_none() && !missed && form.craft.iter().all(|c| *c == Some(Craft::Printed)) {
        found.extend(hangs(form, &grids));
    }
    found.extend(loose.map(|l| Found { fault: Fault::Loose { pieces: l.pieces, size: l.size, off: l.off }, craft: first, at: l.at }));
    if form.crafts.contains(&Craft::Milled) {
        found.extend(corners::corners(form, &joined).map(|c| Found { fault: Fault::Corners { count: c.count, long: c.long }, craft: Craft::Milled, at: c.at }));
    }
    found
}

/// The thinnest of each craft. Lines may miss what is thinner than they are apart, so solids
/// that are get some of their own.
fn thinnest(form: &Form, close: &Close, grids: &[Grid; 3], told: impl Fn(u32) -> bool) -> Vec<Thin> {
    let mut found = thick::thin(form, close, grids, &told);
    let slight = form.boxes().into_iter().filter(|b| form.body.tri.len() < LARGE && middle_side(*b) < 2.0 * form.grain);
    for own in slight.take(CLOSER) {
        let near = form.clone().within(own);
        for t in thick::thin(&near, &Close::of(&Tree::of(&near)), &Grid::all(&near), &told) {
            match found.iter_mut().find(|f| f.craft == t.craft) {
                Some(f) if f.thick <= t.thick => {}
                Some(f) => *f = t,
                None => found.push(t),
            }
        }
    }
    found
}

fn middle_side([lo, hi]: [W3; 2]) -> f64 {
    let mut sides: W3 = from_fn(|k| hi[k] - lo[k]);
    sides.sort_by(f64::total_cmp);
    sides[1]
}

/// The numbers of all solids, if nobody knows yet of any two that they are one.
fn alone(form: &Form) -> Vec<u32> {
    (0..form.solids as u32).collect()
}

/// Is all of a form that anybody makes in one piece, or held as if it were?
pub fn holds(form: &Form) -> bool {
    let (tree, grids) = (Tree::of(form), Grid::all(form));
    loose(&tree, &grids, &apart::joined(&tree, &grids, &alone(form))).is_none()
}

/// What is loose, if it is so as well when one looks at it closely: a pin may be thinner than
/// lines are apart.
fn loose(tree: &Tree, grids: &[Grid; 3], joined: &[u32]) -> Option<Loose> {
    let form = tree.form;
    if joined.iter().all(|first| *first == joined[0]) {
        return None;
    }
    let mut together = apart::together(tree, grids, joined);
    loop {
        let loose = apart::loose(form, grids, &together)?;
        let own = form.around(|s| together[s as usize] == loose.own);
        if middle_side(own) > THIN * form.grain || form.body.tri.len() > LARGE {
            return Some(loose);
        }
        let near = form.clone().within(own);
        let (tree, grids) = (Tree::of(&near), Grid::all(&near));
        let more = apart::together(&tree, &grids, &apart::joined(&tree, &grids, &together));
        if more == together {
            return Some(loose);
        }
        together = more;
    }
}

/// What hangs over nothing as it stands, and how it would have to stand.
fn hangs(form: &Form, grids: &[Grid; 3]) -> Option<Found> {
    let printed = |t: u32| form.craft[t as usize] == Some(Craft::Printed);
    let axis = (0..3).find(|a| form.up[*a].abs() > 0.9999);
    let hang = match axis {
        Some(a) => hang::hang(form, &grids[a], form.up[a] < 0.0, printed),
        None => {
            // It leans, so other lines go up through it.
            let x = unit(cross(form.up, [form.up[1], form.up[2], form.up[0]]));
            hang::hang(form, &Grid::of(form, [x, cross(form.up, x), form.up], form.grain), false, printed)
        }
    }?;
    let others = (0..6).map(|k| (k / 2, k % 2 == 1)).filter(|(a, over)| axis != Some(*a) || *over != (form.up[*a] < 0.0));
    let mut stands: Vec<(usize, bool)> = others.filter(|(a, over)| !hang::hangs(form, &grids[*a], *over, printed)).collect();
    if stands.len() > 1 {
        stands.sort_by_cached_key(|(a, over)| foot(form, &grids[*a], *over));
    }
    let instead = stands.pop();
    Some(Found { fault: Fault::Hangs { far: hang.far, bridge: hang.bridge, area: hang.area, instead }, craft: Craft::Printed, at: hang.at })
}

/// How much of a form would lie on the plate: the more, the better it stands.
fn foot(form: &Form, grid: &Grid, over: bool) -> usize {
    let low = |lo: f64, hi: f64| if over { -hi } else { lo };
    // The lowest line may not be quite as low as the lowest corner.
    let height = |i: u32| dot(wide(form.body.p[i as usize]), grid.ways[2]);
    let lowest = (0..form.body.p.len() as u32).map(|i| low(height(i), height(i))).fold(f64::INFINITY, f64::min);
    let under = |t: &[u32; 3]| t.map(height).into_iter().any(|h| low(h, h) < lowest + 2.0 * ON);
    let count = |marks: Marks| {
        let cells = Cells::from(marks);
        let spans = Spans::of(form, grid, &cells);
        let low = |s: &Span| low(s.lo, s.hi);
        let foot = spans.all.iter().map(low).fold(f64::INFINITY, f64::min);
        (foot, spans.all.iter().filter(|s| low(s) < foot + ON).count())
    };
    let mut marks = Marks::none(grid.many);
    form.body.tri.iter().filter(|t| under(t)).for_each(|t| grid.cover(*t, &mut marks));
    match count(marks) {
        (foot, count) if foot < lowest + ON => count,
        _ => count(Marks::all(grid.many)).1,
    }
}

/// The gap that is too narrow between two things, of which the `first` solids are one, if they
/// do not touch. They are made one by one and put together then.
pub fn between(form: Form, first: usize) -> Option<Found> {
    let of = |solid: u32| (solid as usize) < first;
    let [a, b] = [true, false].map(|own| form.around(|s| of(s) == own));
    let form = &form.within([from_fn(|k| a[0][k].max(b[0][k])), from_fn(|k| a[1][k].min(b[1][k]))]);
    let craft = *form.crafts.first()?;
    let (tree, grids) = (Tree::of(form), Grid::all(form));
    let things: Vec<u32> = alone(form).into_iter().map(|s| if of(s) { 0 } else { first as u32 }).collect();
    if apart::joined(&tree, &grids, &things) != things {
        return None;
    }
    let gap = gaps::narrow(form, &Close::of(&tree), &grids, craft, craft.limits().fit, |a, b| (of(a) != of(b)).then_some(form.touch))?;
    Some(Found { fault: Fault::Gap { wide: gap.wide }, craft, at: gap.at })
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, Xf, V3};
    use em_geo::{
        profile::P2,
        shapes::{extrude, rounded_box},
        Mesh,
    };

    fn block(size: V3, at: V3) -> Mesh {
        let mut m = rounded_box(size, 0.0, 1);
        m.transform(&Xf::translate(at));
        m
    }

    fn square(half: f32, x: f32) -> Vec<P2> {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b)| (x + half * a, half * b)).to_vec()
    }

    fn circle(r: f32, x: f32) -> Vec<P2> {
        (0..64).map(|k| k as f32 / 64.0 * std::f32::consts::TAU).map(|a| (x + r * a.cos(), r * a.sin())).collect()
    }

    /// What is wrong with all of these as one thing, with lines through it as they are, and
    /// three times as close.
    fn of(craft: Craft, all: &[Mesh]) -> [Vec<Found>; 2] {
        let mut m = Mesh::default();
        all.iter().for_each(|a| m.append(a));
        let body = crate::Body::new(&m);
        let crafts = vec![Some(craft); body.runs.len()];
        [1.0, 3.0].map(|finer| {
            let mut form = Form::of(&[Piece { body: &body, xf: Xf::ID, crafts: crafts.clone() }], V3::ZERO);
            form.grain /= finer;
            faults(&form, || false)
        })
    }

    /// The only fault that there is.
    fn one(craft: Craft, all: &[Mesh]) -> [Fault; 2] {
        of(craft, all).map(|mut found| {
            assert_eq!(found.len(), 1, "{found:?}");
            found.remove(0).fault
        })
    }

    fn sound(craft: Craft, all: &[Mesh]) {
        of(craft, all).iter().for_each(|found| assert!(found.is_empty(), "{found:?}"));
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.02 * b
    }

    use Craft::{Milled, Printed};

    #[test]
    fn a_wall_is_as_thick_as_it_is_however_close_the_lines_are() {
        for thick in [0.005, 0.03, 0.06] {
            let wall = block(v3(4.0, 3.0, thick), V3::ZERO);
            let [a, b] = one(Printed, &[wall]);
            assert!([a, b].iter().all(|f| matches!(f, Fault::Thin { thick: t, area: Some(a) } if near(*t, thick as f64) && near(*a, 12.0))));
        }
        sound(Printed, &[block(v3(4.0, 3.0, 0.08), V3::ZERO)]);
        sound(Milled, &[block(v3(4.0, 3.0, 0.05), V3::ZERO)]);
        // A web between two blocks may be thinner than a wall that stands for itself.
        let web = |t: f32| [block(v3(1.0, 1.0, 2.0), v3(-0.8, 0.0, 0.0)), block(v3(1.0, 1.0, 2.0), v3(0.8, 0.0, 0.0)), block(v3(0.8, t, 2.0), V3::ZERO)];
        sound(Printed, &web(0.05));
        assert!(one(Printed, &web(0.03)).iter().all(|f| matches!(f, Fault::Thin { thick, .. } if near(*thick, 0.03))));
        // Thinner than lines are apart, and yet it is found, and that it stands on the block.
        let pin = one(Milled, &[block(v3(2.0, 1.0, 2.0), V3::ZERO), block(v3(0.008, 1.5, 0.008), v3(0.371, 0.9, 0.217))]);
        assert!(pin.iter().all(|f| matches!(f, Fault::Thin { thick, .. } if near(*thick, 0.008))), "{pin:?}");
        // So it is if it does not go in by more than that.
        for x in [-0.569, -0.3, 0.1, 0.372, 0.7] {
            let pin = one(Milled, &[block(v3(2.0, 0.5, 2.0), V3::ZERO), block(v3(0.012, 2.3, 0.012), v3(x, 0.49, 0.015))]);
            assert!(pin.iter().all(|f| matches!(f, Fault::Thin { .. })), "{pin:?}");
        }
    }

    #[test]
    fn a_slot_and_what_lies_too_close_are_as_wide_as_they_are() {
        let two = |gap: f32| [block(v3(2.0, 1.0, 1.0), v3(-1.0 - 0.5 * gap, 0.0, 0.0)), block(v3(2.0, 1.0, 1.0), v3(1.0 + 0.5 * gap, 0.0, 0.0)), block(v3(4.2, 0.5, 1.0), v3(0.0, -0.4, 0.0))];
        for (craft, gap) in [(Printed, 0.01), (Milled, 0.03)] {
            assert!(one(craft, &two(gap)).iter().all(|f| matches!(f, Fault::Slot { wide } if near(*wide, gap as f64))));
        }
        sound(Printed, &two(0.02));
        sound(Milled, &two(0.05));
    }

    #[test]
    fn what_nothing_holds_is_loose() {
        let plate = || block(v3(4.0, 0.5, 2.0), V3::ZERO);
        let loose = one(Printed, &[plate(), block(v3(1.0, 1.0, 1.0), v3(0.0, 0.8, 0.0))]);
        assert!(loose.iter().all(|f| matches!(f, Fault::Loose { pieces: 2, size, off: Some(off) } if near(size[0], 1.0) && near(*off, 0.3))), "{loose:?}");
        sound(Printed, &[plate(), block(v3(1.0, 1.0, 1.0), v3(0.0, 0.5, 0.0))]);
        // A pin with a head at both ends cannot get out of its hole.
        let round = |r: f32, h: f32, y: f32| {
            let mut m = extrude(&circle(r, 0.0), &[], h, 0.0);
            m.transform(&Xf::translate(v3(0.0, y, 0.0)));
            m
        };
        let barrel = extrude(&circle(0.8, 0.0), &[circle(0.33, 0.0)], 1.0, 0.0);
        let found = of(Milled, &[barrel, round(0.3, 1.2, -0.1), round(0.6, 0.4, 1.05), round(0.6, 0.4, -0.45)]);
        assert!(found.iter().flatten().all(|f| !matches!(f.fault, Fault::Loose { .. })), "{found:?}");
    }

    #[test]
    fn a_hole_near_an_edge_is_told_and_a_tube_is_none() {
        let plate = |x: f32| extrude(&square(1.0, 0.0), &[circle(0.3, x)], 0.5, 0.0);
        assert!(one(Milled, &[plate(0.67)]).iter().all(|f| matches!(f, Fault::Hole { wide, wall, least } if near(*wide, 0.6) && (wall - 0.03).abs() < 1e-3 && near(*least, 0.1))));
        sound(Milled, &[plate(0.55)]);
        sound(Milled, &[extrude(&circle(0.36, 0.0), &[circle(0.3, 0.0)], 2.0, 0.0)]);
        // Faces of two holes may be level with each other and beside each other all the same.
        let around = (0..6).map(|k| (k as f32 / 6.0 * std::f32::consts::TAU).sin_cos()).map(|(s, c)| circle(0.21, 0.0).into_iter().map(|(x, y)| (x + 1.99 * s, y + 1.99 * c)).collect());
        sound(Milled, &[extrude(&circle(2.7, 0.0), &[circle(1.52, 0.0)].into_iter().chain(around).collect::<Vec<_>>(), 0.5, 0.0)]);
    }

    #[test]
    fn a_shelf_hangs_over_nothing_and_a_foot_does_not() {
        let post = |h: f32| block(v3(0.6, h, 1.0), V3::ZERO);
        let shelf = |half: f32| [post(2.0), block(v3(2.0 * half, 0.4, 1.0), v3(0.0, 1.9, 0.0))];
        let hang = one(Printed, &shelf(1.3));
        assert!(hang.iter().all(|f| matches!(f, Fault::Hangs { far: Some(far), bridge: false, area, instead: Some(_) } if (far - 1.0).abs() < 0.04 && (area - 1.6).abs() < 0.3)), "{hang:?}");
        sound(Printed, &shelf(0.45));
        // A lip on a wall that is thinner than lines are apart: that wall is what is wrong.
        let frame = |inner: f32, h: f32| extrude(&square(2.0, 0.0), &[square(inner, 0.0)], h, 0.0);
        let mut lip = frame(1.85, 0.3);
        lip.transform(&Xf::translate(v3(0.0, 1.9, 0.0)));
        assert!(one(Printed, &[frame(1.9955, 2.0), lip]).iter().all(|f| matches!(f, Fault::Thin { thick, .. } if near(*thick, 0.0045))));
        // From wall to wall it may go farther.
        let gate = |wide: f32| [-1.0f32, 1.0].map(|s| block(v3(0.6, 2.0, 1.0), v3(s * (0.5 * wide + 0.3), 0.0, 0.0))).into_iter().chain([block(v3(wide + 1.2, 0.4, 1.0), v3(0.0, 1.9, 0.0))]).collect::<Vec<_>>();
        sound(Printed, &gate(1.2));
        let hang = one(Printed, &gate(3.0));
        assert!(hang.iter().all(|f| matches!(f, Fault::Hangs { far: Some(far), bridge: true, instead: Some((1, true)), .. } if (far - 3.0).abs() < 0.05)), "{hang:?}");
    }

    #[test]
    fn thin_shelves_are_told_to_hold_up_what_is_on_them() {
        // Only on the edges of its shelves does this stand: they go by between lines that are
        // farther apart. All other sides have something that sticks out.
        let mut rack: Vec<Mesh> = (0..6).map(|k| block(v3(2.5, 0.1, 4.0), v3(1.25, 1.3 * k as f32, 2.0))).collect();
        rack.push(block(v3(0.3, 6.6, 4.0), v3(0.15, 0.0, 2.0)));
        rack.push(block(v3(0.3, 0.3, 0.3), v3(-0.14, 3.9, 0.0)));
        rack.extend([4.4, -0.4].map(|z| block(v3(2.5, 1.3, 1.0), v3(1.25, 2.2, z))));
        let hang = one(Printed, &rack);
        assert!(hang.iter().all(|f| matches!(f, Fault::Hangs { instead: Some((0, true)), .. })), "{hang:?}");
    }

    #[test]
    fn a_square_pocket_has_corners_that_no_cutter_gets_into() {
        let frame = |hole: Vec<P2>| extrude(&square(2.0, 0.0), &[hole], 1.0, 0.0);
        assert!(one(Milled, &[frame(square(1.0, 0.0))]).iter().all(|f| matches!(f, Fault::Corners { count: 4, long } if near(*long, 1.0))));
        assert!(one(Milled, &[frame(vec![(-1.0, -1.0), (1.0, -1.0), (0.0, 1.0)])]).iter().all(|f| matches!(f, Fault::Corners { count: 3, .. })));
        sound(Milled, &[frame(circle(1.0, 0.0))]);
        sound(Printed, &[frame(square(0.7, 0.0))]);
        // A step is open to one side.
        let step = [(0.0, 0.0), (3.0, 0.0), (3.0, 1.0), (1.0, 1.0), (1.0, 3.0), (0.0, 3.0)];
        sound(Milled, &[extrude(&step, &[], 1.0, 0.0)]);
        // A slot that is wider below, for a cutter with a head on a neck: under a narrow lip,
        // and under one that is too wide for that.
        let slot = |neck: f32| {
            let half = [(neck, 2.0), (neck, 1.1), (0.8, 1.1), (0.8, 0.6)];
            let hollow = half.into_iter().chain(half.into_iter().rev().map(|(x, y)| (-x, y)));
            extrude(&hollow.chain([(-2.0, 2.0), (-2.0, 0.0), (2.0, 0.0), (2.0, 2.0)]).collect::<Vec<_>>(), &[], 4.0, 0.0)
        };
        sound(Milled, &[slot(0.4)]);
        assert!(one(Milled, &[slot(0.1)]).iter().all(|f| matches!(f, Fault::Corners { count: 4, long } if near(*long, 4.0))));
    }

    #[test]
    fn what_is_not_closed_is_told_and_nothing_else() {
        let mut m = block(v3(1.0, 1.0, 1.0), V3::ZERO);
        m.tri.truncate(m.tri.len() - 2);
        assert!(one(Printed, &[m]).iter().all(|f| matches!(f, Fault::Open(4))));
    }

    #[test]
    fn two_things_touch_or_are_apart() {
        let [a, b] = [0.0, 1.0002].map(|y| crate::Body::new(&block(v3(1.0, 1.0, 1.0), v3(0.0, y, 0.0))));
        let piece = |body, up: f32| Piece { body, xf: Xf::translate(v3(0.0, up, 0.0)), crafts: vec![Some(Milled)] };
        let gap = |up: f32| between(Form::of(&[piece(&a, 0.0), piece(&b, up)], V3::ZERO), 1).map(|f| f.fault);
        assert!(matches!(gap(0.0), Some(Fault::Gap { wide }) if (wide - 2e-4).abs() < 1e-5), "{:?}", gap(0.0));
        assert!([-0.0002, -0.1, 0.01].iter().all(|up| gap(*up).is_none()));
    }
}
