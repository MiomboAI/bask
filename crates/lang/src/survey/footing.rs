//! Whether things stand where one would expect: on something, neither above it
//! nor in it. A picture shows such a slip as a missing shadow or a cut-off
//! foot, which is easily overlooked in a small one.

use super::within;
use crate::group::Solid;
use crate::listed::Listed;
use crate::place::contact;
use em_base::{v3, Aabb, V3};
use std::collections::HashMap;

/// Things that are closer than this share of their size touch.
const CLOSE: f32 = 0.02;
/// More than this share of its height in the floor is no longer the foot of a
/// wall or a leg that was made a little too long.
const DEEP: f32 = 0.12;
/// What is so many times as wide as a thing is ground for it.
const WIDE: f32 = 4.0;
/// So many of one kind in the air are bubbles or snow.
pub(crate) const SWARM: usize = 6;
/// Lines each way through the space that two things share.
const LINES: usize = 12;

/// A thing that hangs in the air, or is in what it should stand on.
#[derive(Clone, Debug, PartialEq)]
pub struct Adrift {
    pub name: String,
    pub off: Off,
    /// The thing was drawn that way, about its own middle or up in the air,
    /// rather than put there.
    pub drawn: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Off {
    /// So many cm above what is under it, if there is anything.
    Above(Option<(f32, String)>),
    /// So many cm of its height are in what is under it.
    In(f32, f32, String),
}

/// Something with a top that things stand on, by its name. A place has a
/// table, a floor and more around it, all in one.
pub(crate) struct Ground<'a> {
    pub name: &'a str,
    pub solid: &'a Solid,
    /// Things may be let into it, as stones are into the earth.
    pub soft: bool,
}

/// Those of the `things` that do not stand on any other, nor on the `grounds`,
/// nor hang or lean anywhere. `asked` says whether a kind of thing is of the
/// film's own making: what the library lets into the ground belongs there.
pub(crate) fn adrift(things: &[Listed], grounds: &[Ground], asked: impl Fn(&str) -> bool) -> Vec<Adrift> {
    let mut many: HashMap<&str, usize> = HashMap::new();
    things.iter().for_each(|l| *many.entry(&l.it.name).or_default() += 1);
    let few = |l: &Listed| many[&*l.it.name] <= SWARM;
    things.iter().filter(|l| is_judged(l) && few(l)).filter_map(|l| astray(l, things, grounds, &asked)).collect()
}

/// Lamps, letters and what moves may be anywhere, and what hangs has its body
/// below the point it is held by.
pub(crate) fn is_judged_named(n: &crate::names::Named) -> bool {
    let s = &n.solid;
    let hangs = s.origin.y > s.bounds.center().y + 0.2 * s.bounds.size().y;
    let shines = !s.group.shining().is_empty();
    crate::listed::shows_named(n) && !n.blends && !n.timed && !s.group.pieces.is_empty() && !hangs && !shines && *n.kind != *"text"
}

fn is_judged(l: &Listed) -> bool {
    is_judged_named(&l.it)
}

fn astray(l: &Listed, things: &[Listed], grounds: &[Ground], asked: &impl Fn(&str) -> bool) -> Option<Adrift> {
    let own = &l.it.solid;
    let (b, tall) = (own.bounds, own.bounds.size().y);
    let near = CLOSE * b.size().max_comp() + 0.02;
    let ours = asked(&l.it.kind);
    let floor = if ours { f32::NEG_INFINITY } else { own.origin.y };
    let others = || things.iter().filter(|o| o.name != l.name && !o.it.solid.group.pieces.is_empty());
    // A floor that the film has made itself is one too.
    let made = others().filter(|o| asked(&o.it.kind) && !o.it.blends && o.it.solid.area() > WIDE * own.area());
    let made = made.map(|o| Ground { name: &o.name, solid: &o.it.solid, soft: false });
    // How far it would have to be lifted to stand on each of them, below 0 if
    // it is above that. What is higher than itself is over it.
    let mut lifts: Vec<(f32, &str, bool)> = vec![];
    for g in grounds.iter().map(|g| Ground { ..*g }).chain(made) {
        lifts.extend(lift(own, g.solid, floor).filter(|up| *up <= tall).map(|up| (up, g.name, !g.soft)));
    }
    let stands = |all: &[(f32, &str, bool)]| all.iter().any(|l| l.0.abs() <= near);
    // It may go through a table top and stand on the floor.
    if stands(&lifts) {
        return None;
    }
    // Its own ground is as far off as its feet are, or it was drawn so.
    let drawn = (own.origin.y - own.lowest().max(floor)).abs() > near;
    let off = |by: Off| Some(Adrift { name: l.name.clone(), off: by, drawn });
    let deep = lifts.iter().filter(|l| l.2 && l.0 > (DEEP * tall).max(0.03)).min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((up, name, _)) = deep {
        return off(Off::In(*up, tall, name.to_string()));
    }
    for o in others().filter(|o| above(&b, &o.it.solid.bounds)) {
        lifts.extend(contact(own, &o.it.solid, 0.0, 0.0, floor).filter(|up| *up <= tall).map(|up| (up, o.name.as_str(), false)));
        // What reaches into another thing is held by it.
        if lifts.last().is_some_and(|l| l.0 > -near) {
            return None;
        }
    }
    let held = |s: &Solid| touch(own, s, near) || within(s, b.center());
    // In empty space there is no above, and what the library draws up in the
    // air, a spoon that drips, is held by somebody.
    if lifts.is_empty() && grounds.is_empty() || drawn && !ours || grounds.iter().any(|g| held(g.solid)) || others().any(|o| held(&o.it.solid)) {
        return None;
    }
    let under = lifts.into_iter().max_by(|a, b| a.0.total_cmp(&b.0));
    off(Off::Above(under.map(|(up, name, _)| (-up, name.into()))))
}

/// Is one over some of the other, seen from above?
pub(crate) fn above(a: &Aabb, b: &Aabb) -> bool {
    a.lo.x < b.hi.x && b.lo.x < a.hi.x && a.lo.z < b.hi.z && b.lo.z < a.hi.z
}

/// How far a thing has to go up to stand on what faces up below its own top:
/// the floor of a room rather than its roof.
pub(crate) fn lift(own: &Solid, ground: &Solid, floor: f32) -> Option<f32> {
    let top = own.bounds.hi.y + 0.01;
    let surface = |f: &V3| {
        let mut o = v3(f.x, top, f.z);
        for _ in 0..16 {
            let Some((p, up)) = ground.touch(o, -V3::Y) else { break };
            if up.y > 0.0 {
                return Some(p.y);
            }
            o = p - V3::Y * 1e-3;
        }
        ground.group.ground(f.x, f.z)
    };
    own.feet().iter().filter_map(|f| Some(surface(f)? - f.y.max(floor))).reduce(f32::max)
}

/// Do two things touch or run through each other? Lines are drawn along all
/// three axes through where both are: on one of them a surface of the one has
/// a surface of the other next to it.
pub(crate) fn touch(a: &Solid, b: &Solid, near: f32) -> bool {
    let both = Aabb::new(a.bounds.lo.max(b.bounds.lo) - V3::splat(near), a.bounds.hi.min(b.bounds.hi) + V3::splat(near));
    let size = both.size();
    if size.x.min(size.y).min(size.z) < 0.0 {
        return false;
    }
    let met = |s: &Solid, mut o: V3, d: V3, long: f32| {
        let (mut at, mut all) = (0.0, vec![]);
        while let Some(t) = s.cast(o, d).filter(|t| at + t < long && all.len() < 32) {
            at += t + 1e-3;
            o += d * (t + 1e-3);
            all.push(at);
        }
        all
    };
    [V3::X, V3::Y, V3::Z].into_iter().any(|d| {
        // The other two axes, and the line's start and length.
        let (u, v) = (v3(d.y, d.z, d.x), v3(d.z, d.x, d.y));
        let long = size.dot(d);
        (0..LINES * LINES).any(|k| {
            let f = |k: usize| (k as f32 + 0.5) / LINES as f32;
            let o = both.lo + u * (size.dot(u) * f(k % LINES)) + v * (size.dot(v) * f(k / LINES));
            let (x, y) = (met(a, o, d, long), met(b, o, d, long));
            x.iter().any(|x| y.iter().any(|y| (x - y).abs() < near))
        })
    })
}
