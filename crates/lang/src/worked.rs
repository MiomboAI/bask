//! What is done to a finished thing as a whole, whatever it is: `twist 90`, `bend
//! 45`, `taper .6`. It is done in the order in which the line says it, before the
//! thing is scaled, tilted and put in its place.

use crate::ast::{Span, Unit};
use crate::build::Builder;
use crate::error::{err, Error, Result};
use crate::eval::Voice;
use crate::group::Group;
use em_base::hash;
use em_geo::bends::Bend;
use em_geo::Mesh;

/// The words for it, and what their numbers count.
pub(crate) const WORKS: &[(&str, Unit)] = &[("twist", Unit::Angle), ("bend", Unit::Angle), ("taper", Unit::Percent)];

/// What one of these words does with its number, or what that has to be.
pub(crate) fn meant(word: &str, v: f32) -> std::result::Result<Bend, &'static str> {
    match word {
        "twist" => Ok(Bend::Twist(v.to_radians())),
        "bend" => Ok(Bend::Over(v.to_radians())),
        _ if v >= 0.0 => Ok(Bend::Taper(v)),
        _ => Err("taper takes the width of the top as a share of that of the foot: taper .6"),
    }
}

impl Builder<'_> {
    /// Do all of it to `own`, which stands where it was made.
    pub(crate) fn work(&mut self, own: &mut Group, all: &[Bend], at: Span) -> Result<()> {
        let asked = self.env.voice != Voice::Library;
        for how in all {
            let b = own.bounds();
            let solid = own.lights.is_empty() && own.volumes.is_empty() && own.sims.is_empty() && own.vistas.is_empty();
            if asked && !solid {
                return err(at, "twist, bend and taper are for what is solid: this holds a lamp, a flame, land or something loose");
            }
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
                    m.bend(*how, high, &xf);
                    Ok(m)
                };
                p.shape = self.shape(key, &[], bent).map_err(|msg| Error { span: at, msg })?;
            }
            own.parts.iter_mut().flat_map(|p| &mut p.1).for_each(|q| *q = how.moved(*q, high));
        }
        Ok(())
    }
}

/// The same for the same mesh.
fn key(m: &Mesh) -> u64 {
    let places = m.p.iter().chain(&m.n).flat_map(|v| [v.x, v.y, v.z]).map(f32::to_bits);
    let all = places.chain(m.tri.iter().flatten().copied()).chain(m.slot.iter().map(|s| *s as u32));
    all.fold(m.p.len() as u64, |k, v| hash::combine64(k, v as u64))
}
