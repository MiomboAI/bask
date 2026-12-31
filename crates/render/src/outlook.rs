//! Which lights can be seen from where, by place.
//!
//! Lights are asked for by how brightly they would shine with nothing in the
//! way. In a room that is mostly wrong: the sun is a hundred times stronger
//! than all else and yet reaches only patches of the floor, and a window round
//! the corner shines on nobody. Of ten paths in the shade nine would ask in
//! vain, and the tenth would find all the light there is and be far too bright.
//!
//! So a few paths go ahead as scouts and find out where lights will be asked
//! for. From each of these places some lines of sight are tried to every branch
//! of the tree of lights, and paths that come there go by what share of its
//! light got through. That only guides them: what they find is weighed by how
//! likely they were to ask for it, so where a place is wrong about a light
//! there is noise, but not less light.
//!
//! Places are wide. What matters is that nobody asks for a light that all of
//! the neighbourhood is hidden from, and the more tries tell about that the
//! better; to follow the edge of a shadow gains nothing.

use crate::cells::{side, Cell, Cells};
use crate::frame::Settings;
use crate::lights::{Facing, Sees, BRANCHES};
use crate::matter::Sight;
use crate::media::offsets;
use crate::path::{self, Store};
use crate::places::{scouted, Asked};
use crate::prepare::Prepared;
use em_base::sampler::evenly;
use em_base::{par, Fx8, V3x8, LANES, V3};
use em_field::Machine;
use std::array::from_fn;

const SCOUTS: usize = 4096;
/// Edge of a place as a share of what the picture shows across there, and in
/// radii of what a path can tell apart that has been scattered on its way.
const EDGE: f32 = 0.1;
const APART: f32 = 2.0;
/// Lines of sight that are tried from a place to each branch.
const TRIES: usize = 4 * LANES;
/// No branch is given up: what most of a place cannot see may be in sight from
/// its corner, and would then be far too bright.
const LEAST: f32 = 0.01;
/// Places handed to a thread at a time.
const LOAD: usize = 16;

#[derive(Default)]
pub struct Outlook {
    cells: Cells<BRANCHES>,
    any: bool,
}

/// The place for a point `p` that gets light from the side of `n`, or from all
/// around if that is zero. The picture shows `width` across there, and the path
/// can tell things apart that are `foot` away from each other. Random numbers
/// `u` interpolate.
pub fn place(p: V3, n: V3, width: f32, foot: f32, u: [f32; 3]) -> Cell {
    let cell = Cell::around(p, n, (width * EDGE).max(foot * APART), u);
    if n == V3::ZERO { cell } else { cell.of(side(n).1) }
}

impl Outlook {
    pub fn new(r: &Prepared, set: &Settings) -> Outlook {
        if set.exact || r.lights.is_empty() {
            return Outlook::default();
        }
        let asked = scouted(SCOUTS, |which| path::scout(r, set, Store::Outlook, which));
        let places: Vec<&[Asked]> = asked.chunk_by(|a, b| a.cell == b.cell).collect();
        let shares = par::map(places.len().div_ceil(LOAD), |k| shares(r, &places[k * LOAD..places.len().min((k + 1) * LOAD)])).concat();
        let cells = Cells::new(places.len() * 4);
        for (place, shares) in places.iter().zip(shares) {
            cells.get(place[0].cell, |_| shares);
        }
        Outlook { any: !places.is_empty(), cells }
    }

    pub fn is_empty(&self) -> bool {
        !self.any
    }

    /// What can be seen from a place.
    pub fn at(&self, place: Cell) -> Sees {
        self.cells.peek(place).map_or(Sees::ALL, Sees::new)
    }
}

/// A line of sight that is tried: from which place, to which branch, and the
/// light that would come along it.
struct Try {
    place: usize,
    branch: usize,
    light: f32,
}

/// The share of the light of every branch that gets through to `places`.
///
/// One stratified wave of `LANES` rays probes each branch first; unanimous
/// results (all clear, or all blocked with few scouts) stop there, and only
/// mixed or uncertain branches spend the remaining waves.
fn shares(r: &Prepared, places: &[&[Asked]]) -> Vec<[f32; BRANCHES]> {
    let mut machine = Machine::default();
    let branches = r.lights.branches();
    let mut sums = vec![[(0.0f32, 0.0f32); BRANCHES]; places.len()];
    let mut counts = vec![[(0u8, 0u8); BRANCHES]; places.len()];
    let (mut tries, mut sights) = (vec![], vec![]);

    // Wave 0: one stratified eight-wide probe per place and branch.
    for (k, place) in places.iter().enumerate() {
        let from: [&Asked; LANES] = from_fn(|l| &place[l % place.len()]);
        let u: [[f32; 5]; LANES] = from_fn(|l| evenly(place[0].cell.key() as u32, l as u32));
        let u = |j: usize| Fx8::from_array(u.map(|u| u[j]));
        look_out(r, &from, (u(0), (u(3), u(4))), |branch| branch < branches, |branch, light, sight| {
            tries.push(Try { place: k, branch, light });
            sights.push(sight);
        });
    }
    r.dim(&mut machine, &mut sights.iter_mut().collect::<Vec<_>>());
    for (t, s) in tries.iter().zip(&sights) {
        let (came, all) = &mut sums[t.place][t.branch];
        let passed = s.left.luma();
        *came += t.light * passed;
        *all += t.light;
        let (hit, n) = &mut counts[t.place][t.branch];
        *hit += (passed > 0.0) as u8;
        *n += 1;
    }

    // Refine only branches where the first wave disagreed or was partially
    // dimmed, or where a hot cell with many scouts may hide a small lit patch.
    tries.clear();
    sights.clear();
    for (k, place) in places.iter().enumerate() {
        let (mut full, mut extra) = (0u32, 0u32);
        for b in 0..branches {
            let (came, all) = sums[k][b];
            let (hit, n) = counts[k][b];
            if n == 0 {
                continue;
            }
            let mixed = (hit > 0 && hit < n) || (came > 0.0 && came < all * 0.999);
            if mixed {
                full |= 1 << b;
            } else if hit == 0 && place.len() >= 6 {
                // A hot cell with many scouts might still hide a sunlit corner if
                // all eight probes missed; refine with one extra wave (16 total).
                extra |= 1 << b;
            }
        }
        if (full | extra) == 0 {
            continue;
        }
        for first in (LANES..TRIES).step_by(LANES) {
            let active = if first == LANES { full | extra } else { full };
            if active == 0 {
                break;
            }
            let from: [&Asked; LANES] = from_fn(|l| &place[(first + l) % place.len()]);
            let u: [[f32; 5]; LANES] = from_fn(|l| evenly(place[0].cell.key() as u32, (first + l) as u32));
            let u = |j: usize| Fx8::from_array(u.map(|u| u[j]));
            look_out(r, &from, (u(0), (u(3), u(4))), |b| active >> b & 1 == 1, |branch, light, sight| {
                tries.push(Try { place: k, branch, light });
                sights.push(sight);
            });
        }
    }
    if !sights.is_empty() {
        r.dim(&mut machine, &mut sights.iter_mut().collect::<Vec<_>>());
        for (t, s) in tries.iter().zip(&sights) {
            let (came, all) = &mut sums[t.place][t.branch];
            *came += t.light * s.left.luma();
            *all += t.light;
        }
    }
    let share = |(came, all): (f32, f32)| if all > 0.0 { (came / all).max(LEAST) } else { 1.0 };
    sums.iter().map(|s| s.map(share)).collect()
}

/// Look from eight points at selected branches, at a light and a point on it
/// that `pick` and `at` choose.
fn look_out(
    r: &Prepared,
    from: &[&Asked; LANES],
    (pick, at): (Fx8, (Fx8, Fx8)),
    want: impl Fn(usize) -> bool,
    mut tell: impl FnMut(usize, f32, Sight),
) {
    let (p, n) = (V3x8::from_lanes(|l| from[l].p), V3x8::from_lanes(|l| from[l].n));
    let around = n.len2().eq(Fx8::zero());
    let lit = r.lights.at(p, &Facing::matte(n));
    for branch in 0..r.lights.branches() {
        if !want(branch) {
            continue;
        }
        let looks = lit.only(branch).sample(pick, at);
        let light = looks.radiance.luma() * around.select(Fx8::one(), looks.d.dot(n)) / looks.pdf;
        let step = V3x8::select(around, looks.d, n) * offsets(p);
        let o = p + step;
        for l in (looks.pdf.gt(Fx8::zero()) & light.gt(Fx8::zero())).each() {
            let (d, dist) = (looks.d.lane(l), looks.dist.lane(l));
            // Aim finite shadow rays from the offset origin to the actual target.
            let (ray_d, ray_dist) = if dist.is_finite() {
                let to = d * dist - step.lane(l);
                let len = to.len();
                if len > 0.0 && to.dot(d) > 0.0 { (to / len, len) } else { (d, 0.0) }
            } else {
                (d, dist)
            };
            tell(branch, light.lane(l), Sight::to_light(o.lane(l), ray_d, ray_dist, looks.goal(l), from[l].s, l as u32));
        }
    }
}
