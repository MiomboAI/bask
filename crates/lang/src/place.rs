//! Layout: turning "on the table, left of the mug" into a transform.
//!
//! Objects are modelled standing on y = 0 around the origin. Placing one
//! means choosing a spot and lowering it until it touches what is below.
//! Directions are the viewer's: the camera looks from +z, so left is -x and
//! front is +z.

use crate::ast::Span;
use crate::build::{Builder, Names, GROUND, LAST, TABLE};
use crate::error::{err, Result};
use crate::group::{Group, Solid};
use crate::material::MatRef;
use crate::scenery::HANDY;
use crate::sims::Free;
use crate::worked::Work;
use em_base::{hash, v3, Aabb, Xf, V3};
use std::rc::Rc;

pub const RELATIONS: &[&str] = &["on", "in", "under", "above", "left", "right", "front", "behind", "beside"];

/// How far something is turned, in degrees, that is put down without a
/// thought, and how far out of line, as a share of its size: at most.
const ASKEW: f32 = 11.0;
const OUT_OF_LINE: f32 = 0.3;

/// Where things can be put down, and what stands there already.
struct Room<'a> {
    bounds: Aabb,
    middle: V3,
    taken: &'a [Aabb],
    /// Is there anything to stand on at this point?
    over: &'a dyn Fn(f32, f32) -> bool,
}

/// How full something is.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Level {
    /// Share of the height it could be filled to.
    Share(f32),
    /// Depth of the liquid, in cm.
    Deep(f32),
}

impl Default for Level {
    /// As full as a cup that has to be carried.
    fn default() -> Level {
        Level::Share(0.8)
    }
}

/// Where an object goes, as its statement says it.
#[derive(Clone)]
pub struct Place {
    pub at: Option<Vec<f32>>,
    pub turn: Option<f32>,
    /// How far out of line with what it stands beside, in shares of its size.
    pub aside: f32,
    pub tilt: V3,
    /// Put down by the film: where nothing is said, it goes where there is room.
    pub put: bool,
    /// Modelled hanging from its origin rather than standing on it.
    pub hangs: bool,
    pub scale: V3,
    /// Uniform scaling to an overall height, width or largest extent.
    pub tall: Option<f32>,
    pub wide: Option<f32>,
    pub size: Option<f32>,
    /// Room left free, in x, y and z.
    pub gap: Option<V3>,
    /// Relation word and the object it refers to.
    pub relation: Option<(String, Option<String>)>,
    /// What carries it, where the relation says another thing: `on table left
    /// plate`.
    pub upon: Option<String>,
    /// A liquid filling the object, and how full.
    pub with: Option<(MatRef, Level)>,
    /// Physics takes over from here.
    pub free: Option<Free>,
    /// What is done to it as a whole, one after the other.
    pub worked: Vec<Work>,
}

impl Default for Place {
    fn default() -> Self {
        Place {
            at: None,
            turn: None,
            aside: 0.0,
            tilt: V3::ZERO,
            put: false,
            hangs: false,
            scale: V3::ONE,
            tall: None,
            wide: None,
            size: None,
            gap: None,
            relation: None,
            upon: None,
            with: None,
            free: None,
            worked: vec![],
        }
    }
}

impl Place {
    /// Scale, lean and turn about the object's foot.
    pub fn pose(&self, b: &Aabb) -> Xf {
        let size = b.size();
        let k = match (self.tall, self.wide) {
            (Some(t), _) => t / size.y.max(1e-6),
            (_, Some(w)) => w / size.x.max(size.z).max(1e-6),
            _ => self.size.map_or(1.0, |s| s / size.max_comp().max(1e-6)),
        };
        let rad = std::f32::consts::PI / 180.0;
        Xf::rotate(V3::Y, -self.turn.unwrap_or(0.0) * rad)
            * Xf::rotate(V3::X, self.tilt.x * rad)
            * Xf::rotate(V3::Z, self.tilt.z * rad)
            * Xf::scale(self.scale * k)
    }

    /// Nobody lines things up on a table: what is said to go nowhere exactly
    /// lies as it was put down. `kind` makes two things lie differently.
    pub fn put_down(&mut self, thing: &Group, kind: u32) {
        let (b, size) = (thing.bounds(), thing.bounds().size());
        self.put = size.x <= HANDY.x && size.y <= HANDY.y && size.z <= HANDY.z;
        let exact = self.at.is_some() || self.turn.is_some() || self.tilt != V3::ZERO || self.free.is_some();
        if exact || !self.put {
            return;
        }
        let chance = |k: u32| 2.0 * hash::unit(hash::combine(kind, k)) - 1.0;
        self.aside = OUT_OF_LINE * chance(1);
        // What is round is the same from all sides.
        let (c, reach) = (b.center(), 0.53 * size.x.max(size.z));
        let mut points = thing.solids().flat_map(|(p, xf)| p.shape.mesh.p.iter().map(move |q| xf.point(*q)));
        if points.any(|p| (p.x - c.x).hypot(p.z - c.z) > reach) {
            self.turn = Some(ASKEW * chance(0));
        }
    }

    /// Level of the object's own ground. What is modelled below it, such as a
    /// puddle or a root, is let into the support; a leaning thing has none.
    fn floor(&self) -> f32 {
        if self.tilt == V3::ZERO { 0.0 } else { f32::NEG_INFINITY }
    }

    /// Take in one more word about where it goes. What carries it and what it
    /// stands beside are two different things to say; anything else would be
    /// a second place.
    pub fn relate(&mut self, word: &str, target: Option<String>) -> std::result::Result<(), String> {
        let carries = |w: &str| matches!(w, "on" | "in");
        let said = |w: &str, t: &Option<String>| t.as_ref().map_or(w.to_string(), |t| format!("{w} {t}"));
        match self.relation.take() {
            None => {}
            Some((w, Some(base))) if carries(&w) && !carries(word) => self.upon = Some(base),
            Some(first) if carries(word) && !carries(&first.0) && target.is_some() && self.upon.is_none() => {
                self.upon = target;
                self.relation = Some(first);
                return Ok(());
            }
            Some((w, t)) => return Err(format!("it can only stand in one place: {}, or {}", said(&w, &t), said(word, &target))),
        }
        self.relation = Some((word.into(), target));
        Ok(())
    }

    /// Way from the middle of the support to where it goes, seen from above.
    pub fn spot(&self) -> (f32, f32) {
        match self.at.as_deref() {
            Some([x]) => (*x, 0.0),
            Some([x, z] | [x, _, z]) => (*x, *z),
            _ => (0.0, 0.0),
        }
    }

    /// The words it says about size, lean, contents or distance: only what is
    /// moved as a whole can follow them.
    pub fn posture(&self) -> impl Iterator<Item = &'static str> {
        let said = [
            (self.turn.is_some_and(|a| a != 0.0), "turn"),
            (self.tilt != V3::ZERO, "tilt"),
            (self.scale != V3::ONE, "scale"),
            (self.tall.is_some(), "tall"),
            (self.wide.is_some(), "wide"),
            (self.size.is_some(), "size"),
            (self.with.is_some(), "with"),
            (self.free.is_some(), "loose, push or spin"),
            (self.gap.is_some(), "gap"),
            (!self.worked.is_empty(), "twist, bend, taper, hollow, halved or mirrored"),
        ];
        said.into_iter().filter(|s| s.0).map(|s| s.1)
    }

    /// Does the statement say anything about where the object goes?
    pub fn is_open(&self) -> bool {
        self.at.is_none() && self.relation.is_none()
    }
}

impl Builder<'_> {
    /// The table for something of this `size` that is not said to stand on
    /// anything, as if it were indented under it: nobody means the floor beside
    /// the table, or between its legs. `place` then counts from the middle of
    /// the table, no longer from that of the room.
    pub(crate) fn table_under(&self, size: V3, place: &mut Place, names: &Names) -> Option<Rc<Solid>> {
        let table = &names.get(TABLE).filter(|_| self.depth == 1)?.solid;
        let top = table.bounds.size();
        if size.y > HANDY.y || size.x > top.x || size.z > top.z {
            return None;
        }
        let over = |x: f32, z: f32| table.top_at(x, z).is_some();
        if let Some((word, other)) = &place.relation {
            // Next to something it goes where that stands.
            let other = names.get(other.as_deref().unwrap_or(LAST))?.bounds();
            let level = other.lo.y > table.bounds.hi.y - 3.0;
            let beside = !matches!(word.as_str(), "on" | "in" | "above" | "under");
            return (beside && level && over(other.center().x, other.center().z)).then(|| table.clone());
        }
        if let Some(at) = &place.at {
            // A height is one above the floor.
            let ((x, z), m) = (place.spot(), table.middle());
            if at.len() > 2 || !over(x, z) {
                return None;
            }
            place.at = Some(vec![x - m.x, z - m.z]);
        }
        Some(table.clone())
    }

    /// Offset that puts a posed object where `place` says. `free` objects,
    /// which say nothing, look for an open spot on their support.
    pub(crate) fn settle(
        &mut self,
        obj: &Solid,
        place: &Place,
        support: Option<&Rc<Solid>>,
        names: &Names,
        at: Span,
    ) -> Result<V3> {
        let b = obj.bounds;
        let ground = names.get(GROUND).filter(|_| self.depth == 1).map(|n| &n.solid);
        let (dx, dy, dz) = match place.at.as_deref() {
            Some([x]) => (*x, None, 0.0),
            Some([x, z]) => (*x, None, *z),
            Some([x, y, z]) => (*x, Some(*y), *z),
            _ => (0.0, None, 0.0),
        };
        let (word, target) = match &place.relation {
            Some((w, t)) => (w.as_str(), t.as_ref()),
            None => ("", None),
        };
        let other = match target {
            Some(n) => {
                let o = &names[n];
                self.env.timed |= o.timed;
                Some(o)
            }
            None => None,
        };
        let support = place.upon.as_ref().map(|n| &names[n].solid).or(support).or(ground);
        let base = match (word, other) {
            ("on" | "in", Some(o)) => Some(&o.solid),
            ("on" | "in" | "", _) => support,
            _ => {
                let Some(o) = other.or_else(|| names.get(LAST)) else {
                    return err(at, format!("{word} of what?"));
                };
                let (o, d) = (o.bounds(), v3(dx, dy.unwrap_or(0.0), dz));
                let word = if word == "beside" { self.side(obj, &o, place, support, d) } else { word };
                let p = next_to(obj, word, &o, place, support, d);
                if let (Some(s), false) = (support, matches!(word, "above" | "under")) {
                    s.taken.borrow_mut().push(Aabb::new(b.lo + p, b.hi + p));
                }
                return Ok(p);
            }
        };
        let Some(base) = base.filter(|_| obj.group.vistas.is_empty()) else {
            // Bare ground, or inside a definition: plain coordinates.
            let (x, z) = if place.put && place.at.is_none() && self.depth == 1 { self.bare_spot(&b) } else { (dx, dz) };
            // A tilted thing lies on the ground, unless it hangs.
            let lies = place.tilt != V3::ZERO && !place.hangs;
            return Ok(v3(x, dy.unwrap_or(if lies { -obj.lowest() } else { 0.0 }), z));
        };
        let base = &base.top();
        let c = base.middle();
        if let Some(y) = dy {
            return Ok(v3(c.x + dx, base.top_at(c.x + dx, c.z + dz).unwrap_or(base.bounds.hi.y) + y, c.z + dz));
        }
        let (x, z) = if place.at.is_some() || obj.group.set {
            (c.x + dx, c.z + dz)
        } else {
            let over = |x: f32, z: f32| base.top_at(x, z).is_some();
            self.open_spot(&b, &Room { bounds: base.bounds, middle: c, taken: &base.taken.borrow(), over: &over })
        };
        let y = rest(obj, base, x, z, place.floor());
        base.taken.borrow_mut().push(Aabb::new(b.lo + v3(x, y, z), b.hi + v3(x, y, z)));
        Ok(v3(x, y, z))
    }

    /// The side of `o` that `beside` means: the first where nothing else stands
    /// and there is something to stand on. Decided once per shot, as any spot.
    fn side(&mut self, obj: &Solid, o: &Aabb, place: &Place, support: Option<&Rc<Solid>>, d: V3) -> &'static str {
        const SIDES: [&str; 4] = ["right", "left", "front", "behind"];
        let (b, m) = (obj.bounds, obj.bounds.center());
        let clear = |p: V3, taken: &[Aabb]| !taken.iter().any(|t| t.meets(&Aabb::new(b.lo + p, b.hi + p)));
        let free = |side: &&str| {
            let p = next_to(obj, side, o, place, support, d);
            match support {
                Some(s) => clear(p, &s.taken.borrow()) && s.top_at(m.x + p.x, m.z + p.z).is_some(),
                None => self.depth > 1 || clear(p, &self.standing),
            }
        };
        let side = self.cache.sides.get(&self.env.seed).copied();
        let side = side.unwrap_or_else(|| SIDES.into_iter().find(free).unwrap_or(SIDES[0]));
        self.cache.sides.insert(self.env.seed, side);
        side
    }

    /// A spot for something that the film puts down where it names nothing to
    /// stand on. There the furniture of the place will be, so all of it
    /// together may take up no more than belongs on that.
    fn bare_spot(&mut self, b: &Aabb) -> (f32, f32) {
        let taken = std::mem::take(&mut self.standing);
        let bounds = Aabb::new(HANDY * -0.5, HANDY * 0.5);
        let spot = self.open_spot(b, &Room { bounds, middle: V3::ZERO, taken: &taken, over: &|_, _| true });
        self.standing = taken;
        spot
    }

    /// Nearest place to the middle of the `room` that is not taken; the middle
    /// itself when nothing is free, as for rings lying inside each other.
    /// It is the object's own origin that goes there: the axis of a cup, not
    /// the middle between its handle and the other side. Decided once per shot
    /// so that moving objects do not hop between spots.
    fn open_spot(&mut self, b: &Aabb, room: &Room) -> (f32, f32) {
        if let Some(&s) = self.cache.spots.get(&self.env.seed) {
            return s;
        }
        let (c, middle) = (room.bounds.center(), room.middle);
        let (half, m) = (b.size() * 0.5, b.center());
        let pad = 0.12 * half.x.max(half.z);
        // A little may stand over the edge.
        let reach = (room.bounds.size() * 0.5 - half * 0.8).max(V3::ZERO);
        let free = |x: f32, z: f32| {
            let (x, z) = (x + m.x, z + m.z);
            (x - c.x).abs() <= reach.x
                && (z - c.z).abs() <= reach.z
                && room.taken.iter().all(|t| {
                    let (o, r) = (t.center(), t.size() * 0.5);
                    (x - o.x).abs() > half.x + r.x + pad || (z - o.z).abs() > half.z + r.z + pad
                })
                && (room.over)(x, z)
        };
        let step = (half.x.min(half.z) * 0.5).max(0.05);
        let (x, z) = (0..4000)
            .map(|k| {
                // Sunflower spiral, flattened a little: pictures are wider than deep.
                let (r, a) = (step * (k as f32).sqrt(), k as f32 * 2.399_963);
                (middle.x + r * a.cos() * 1.3, middle.z + r * a.sin() * 0.8)
            })
            .take_while(|&(x, z)| (x - middle.x).hypot(z - middle.z) <= 1.3 * reach.x.hypot(reach.z) + step)
            .find(|&(x, z)| free(x, z))
            .unwrap_or((middle.x, middle.z));
        let spot = (x, z);
        self.cache.spots.insert(self.env.seed, spot);
        spot
    }
}

/// Offset for `obj` on the side of `o` that `word` says, and `d` from there. On
/// a `support` it stands on that.
fn next_to(obj: &Solid, word: &str, o: &Aabb, place: &Place, support: Option<&Rc<Solid>>, d: V3) -> V3 {
    let b = obj.bounds;
    let gap = place.gap.map_or(0.12 * (o.size().x.min(b.size().x)).max(1.0), |g| g.x);
    let c = o.center();
    let foot = o.lo.y - b.lo.y;
    let mut p = v3(c.x - b.center().x, foot, c.z - b.center().z);
    let aside = b.size() * place.aside;
    match word {
        "left" => (p.x, p.z) = (o.lo.x - gap - b.hi.x, p.z + aside.z),
        "right" => (p.x, p.z) = (o.hi.x + gap - b.lo.x, p.z + aside.z),
        "front" => (p.x, p.z) = (p.x + aside.x, o.hi.z + gap - b.lo.z),
        "behind" => (p.x, p.z) = (p.x + aside.x, o.lo.z - gap - b.hi.z),
        "above" => p.y = o.hi.y + place.gap.map_or(0.0, |g| g.y) - b.lo.y,
        _ => p.y = o.lo.y - place.gap.map_or(0.0, |g| g.y) - b.hi.y,
    }
    p += d;
    if let (Some(s), false) = (support, matches!(word, "above" | "under")) {
        p.y = rest(obj, s, p.x, p.z, place.floor()) + d.y;
    }
    p
}

/// Height at which `obj`, moved to `(x, z)`, stands on `base`. Its parts below
/// `floor` do not count.
pub fn rest(obj: &Solid, base: &Solid, x: f32, z: f32, floor: f32) -> f32 {
    let beside = || base.top_at(x, z).unwrap_or(base.bounds.hi.y) - obj.bounds.lo.y.max(floor);
    contact(obj, base, x, z, floor).unwrap_or_else(beside) + AIR
}

/// Height at which the two just touch: a corner of one meets the other, or two
/// faces meet somewhere between their corners. None if they are not over each
/// other anywhere.
pub fn contact(obj: &Solid, base: &Solid, x: f32, z: f32, floor: f32) -> Option<f32> {
    const N: usize = 5;
    let b = obj.bounds;
    let bottom_at = |x: f32, z: f32| obj.bottom_at(x, z).map(|y| y.max(floor));
    let feet = obj.feet().iter().filter_map(|f| Some(base.top_at(f.x + x, f.z + z)? - f.y.max(floor)));
    let over = |p: &&V3| (b.lo.x..b.hi.x).contains(&(p.x - x)) && (b.lo.z..b.hi.z).contains(&(p.z - z));
    let peaks = base.peaks().iter().filter(over).filter_map(|p| Some(p.y - bottom_at(p.x - x, p.z - z)?));
    let faces = (0..N * N).filter_map(|k| {
        let f = |k: usize| (k as f32 + 0.5) / N as f32;
        let (px, pz) = (b.lo.x + b.size().x * f(k % N), b.lo.z + b.size().z * f(k / N));
        Some(base.top_at(px + x, pz + z)? - bottom_at(px, pz)?)
    });
    let lift = feet.chain(peaks).chain(faces).fold(f32::NEG_INFINITY, f32::max);
    lift.is_finite().then_some(lift)
}

/// Things that touch have a little air between them, in cm, as real ones do.
/// Without it light would leave the foot of a glass in the very plane where it
/// meets the table, and rounding would decide which of the two comes first.
const AIR: f32 = 0.005;
