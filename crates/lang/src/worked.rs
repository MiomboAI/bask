//! What is done to a finished thing as a whole, whatever it is: `twist 90`, `bend
//! 45`, `taper .6`, `hollow 3mm`. It is done in the order in which the line says it,
//! before the thing is scaled, tilted and put in its place.

use crate::ast::{Span, Unit};
use crate::build::Builder;
use crate::error::{err, Error, Result};
use crate::eval::Voice;
use crate::group::Group;
use crate::place::Place;
use em_base::{hash, Xf};
use em_geo::bends::Bend;
use em_geo::hollow::{hollow, Fault};
use em_geo::Mesh;

/// The words for it, and what their numbers count.
pub(crate) const WORKS: &[(&str, Unit)] = &[("twist", Unit::Angle), ("bend", Unit::Angle), ("taper", Unit::Percent), ("hollow", Unit::Length)];
/// Said behind `hollow 3mm` it takes away the top.
pub(crate) const OPEN: &str = "open";

#[derive(Copy, Clone)]
pub enum Work {
    Bend(Bend),
    /// Only a wall so thick stays of it, and no top if it is open.
    Hollow { wall: f32, open: bool },
}

/// What one of these words does with its number, or what that has to be.
pub(crate) fn meant(word: &str, v: f32, open: bool) -> std::result::Result<Work, &'static str> {
    match word {
        "twist" => Ok(Work::Bend(Bend::Twist(v.to_radians()))),
        "bend" => Ok(Work::Bend(Bend::Over(v.to_radians()))),
        "hollow" if v > 0.0 => Ok(Work::Hollow { wall: v, open }),
        "hollow" => Err("hollow takes the thickness of the wall: hollow 3mm"),
        _ if v >= 0.0 => Ok(Work::Bend(Bend::Taper(v))),
        _ => Err("taper takes the width of the top as a share of that of the foot: taper .6"),
    }
}

/// Why nothing became of `hollow`.
fn told(f: Fault) -> &'static str {
    match f {
        Fault::Gap => "hollow is for bodies that are closed all round: this one has a gap, or is a mere sheet",
        Fault::Full => "nothing of it lies deeper than the wall: hollow takes less than half of what it measures through",
        Fault::Top => "open takes away a level top, and this has none: leave it out",
        Fault::Knot => "its surface runs through itself, so what is within it cannot be told: make hollow what it is made of, one by one",
    }
}

impl Builder<'_> {
    /// Do to `own`, which stands where it was made, all that is to be done before it
    /// gets to its place.
    pub(crate) fn work(&mut self, own: &mut Group, place: &Place, at: Span) -> Result<()> {
        for how in &place.worked {
            let solid = own.lights.is_empty() && own.volumes.is_empty() && own.sims.is_empty() && own.vistas.is_empty();
            if self.env.voice != Voice::Library && !solid {
                return err(at, "twist, bend, taper and hollow are for what is solid: this holds a lamp, a flame, land or something loose");
            }
            match *how {
                Work::Bend(how) => self.bent(own, how, at)?,
                Work::Hollow { wall, open } => {
                    // It is as thick as said when the thing has its size.
                    let size = place.pose(&own.bounds());
                    self.hollowed(own, wall / size.x.len().min(size.y.len()).min(size.z.len()), open, at)?;
                }
            }
        }
        Ok(())
    }

    fn bent(&mut self, own: &mut Group, how: Bend, at: Span) -> Result<()> {
        let (asked, b) = (self.env.voice != Voice::Library, own.bounds());
        if asked && b.hi.y < 1e-3 {
            return err(at, "it lies flat: what is twisted, bent or tapered goes by its height, so make it standing and lay it down by tilt 90");
        }
        if asked && how.folds(b.hi.y, [b.lo.x, b.hi.x]) {
            return err(at, "it cannot bend so far: its inner side is wider than the arc, so it would run into itself");
        }
        let high = b.hi.y.max(1e-3);
        for p in &mut own.pieces {
            let (shape, xf) = (p.shape.clone(), p.xf);
            let key = hash::bytes64(format!("{how:?} {high} {xf:?} {}", key(&shape.mesh)).as_bytes());
            let bent = || {
                let mut m = shape.mesh.clone();
                m.bend(how, high, &xf);
                Ok(m)
            };
            p.shape = self.shape(key, &[], bent).map_err(|msg| Error { span: at, msg })?;
        }
        own.parts.iter_mut().flat_map(|p| &mut p.1).for_each(|q| *q = how.moved(*q, high));
        Ok(())
    }

    /// Leave of each of its bodies the wall alone. One that is too thin for that stays
    /// as it is, unless all of them are.
    fn hollowed(&mut self, own: &mut Group, wall: f32, open: bool, at: Span) -> Result<()> {
        let highest = |m: &Mesh, xf: &Xf| m.p.iter().map(|p| xf.point(*p).y).fold(f32::NEG_INFINITY, f32::max);
        let (top, size) = (own.solids().map(|(p, xf)| highest(&p.shape.mesh, &xf)).fold(f32::NEG_INFINITY, f32::max), own.bounds().size().len());
        let (mut done, mut fault) = (false, None);
        for p in &mut own.pieces {
            let (shape, xf) = (p.shape.clone(), p.xf);
            let mut m = shape.mesh.clone();
            m.transform(&xf);
            // What does not reach up to the top of the whole stays closed.
            let open = Some(top).filter(|y| open && highest(&m, &Xf::ID) > y - 1e-5 * size);
            let key = hash::bytes64(format!("hollow {wall} {open:?} {xf:?} {}", key(&shape.mesh)).as_bytes());
            let walls = || {
                let mut h = hollow(&m, wall, open).map_err(|f| told(f).to_string())?;
                h.transform(&xf.inverse());
                Ok(h)
            };
            match self.shape(key, &[], walls) {
                Ok(s) => (p.shape, done) = (s, true),
                Err(msg) if msg == told(Fault::Top) => return err(at, msg),
                Err(msg) => fault = fault.or(Some(msg)),
            }
        }
        fault.filter(|_| !done).map_or(Ok(()), |msg| err(at, msg))
    }
}

/// The same for the same mesh.
fn key(m: &Mesh) -> u64 {
    let places = m.p.iter().chain(&m.n).flat_map(|v| [v.x, v.y, v.z]).map(f32::to_bits);
    let all = places.chain(m.tri.iter().flatten().copied()).chain(m.slot.iter().map(|s| *s as u32));
    all.fold(m.p.len() as u64, |k, v| hash::combine64(k, v as u64))
}
