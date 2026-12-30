//! A model by the true faces of its bodies, for programs that construct things: a
//! hole there is round and not a row of flat pieces.

mod faces;
pub mod line;
mod pieces;
pub mod solid;
mod solve;
pub mod surface;

use crate::body::Body;
use crate::model::{Model, Part};
use crate::stuff::Stuff;
use em_base::{par, Xf, V3};
use solid::Solid;
use std::collections::HashMap;
use surface::Surface;

pub struct Exact {
    /// What the model is called.
    pub name: String,
    pub stuffs: Vec<Stuff>,
    /// Each once, however many parts have it.
    pub pieces: Vec<Piece>,
    /// Every part comes after the one it belongs to.
    pub parts: Vec<Placed>,
}

/// A solid that is made of something.
pub struct Piece {
    /// That of the first part that has it.
    pub name: String,
    pub solid: Solid,
    /// What each of the runs of its body is made of.
    pub stuffs: Vec<usize>,
}

pub struct Placed {
    pub name: String,
    pub of: Option<usize>,
    /// Within that one. This only moves and turns.
    pub xf: Xf,
    /// None if it only holds others together.
    pub piece: Option<usize>,
}

impl Exact {
    pub fn new(model: &Model) -> Exact {
        let mut known = HashMap::new();
        let mut first: Vec<(&Part, usize, Xf)> = vec![];
        let place = |part| {
            let local = model.local(part);
            let Some(body) = part.body else { return Placed { name: part.name.clone(), of: part.of, xf: local, piece: None } };
            // These programs move and turn things; whatever else is done to one makes
            // another of it. One by itself is made where it stands.
            let (change, xf) = match model.parts.len() {
                1 => (local, Xf::ID),
                _ if only_turns(&local) => (Xf::ID, local),
                _ => (Xf { o: V3::ZERO, ..local }, Xf::translate(local.o)),
            };
            let key = (body, &part.stuffs, [change.x, change.y, change.z, change.o].map(|v| v.to_array().map(f32::to_bits)));
            let piece = *known.entry(key).or_insert_with(|| {
                first.push((part, body, change));
                first.len() - 1
            });
            Placed { name: part.name.clone(), of: part.of, xf, piece: Some(piece) }
        };
        let parts = model.parts.iter().map(place).collect();
        let solids = par::map(first.len(), |k| {
            let (_, body, change) = first[k];
            let body = &model.bodies[body];
            if change == Xf::ID { Solid::of(body) } else { Solid::of(&body.changed(&change)) }
        });
        let pieces = solids.into_iter().zip(first).map(|(solid, (part, ..))| Piece { name: part.name.clone(), solid, stuffs: part.stuffs.clone() }).collect();
        Exact { name: model.name.clone(), stuffs: model.stuffs.clone(), pieces, parts }
    }

    /// How many faces it has, copies left out, and how many of these are round.
    pub fn faces(&self) -> [usize; 2] {
        let all = || self.pieces.iter().flat_map(|p| &p.solid.faces);
        [all().count(), all().filter(|f| matches!(f.surface, Surface::Round { .. })).count()]
    }
}

/// Does it leave sizes and sides as they are?
fn only_turns(xf: &Xf) -> bool {
    let all = [xf.x, xf.y, xf.z];
    let square = (0..3).all(|i| (0..=i).all(|k| (all[i].dot(all[k]) - f32::from(i == k)).abs() < 3e-6));
    square && xf.det() > 0.0
}

impl Body {
    /// The same after `xf`, facing outwards again if that is a mirror.
    fn changed(&self, xf: &Xf) -> Body {
        let mirrored = xf.det() < 0.0;
        let back = xf.inverse();
        Body {
            p: self.p.iter().map(|p| xf.point(*p)).collect(),
            n: self.n.iter().map(|n| back.normal_by_inverse(*n).norm()).collect(),
            tri: self.tri.iter().map(|&[a, b, c]| if mirrored { [a, c, b] } else { [a, b, c] }).collect(),
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::sample;

    #[test]
    fn copies_are_one_unless_they_are_larger_or_mirrored() {
        let exact = Exact::new(&sample());
        assert_eq!(exact.pieces.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["oak", "steel", "glass", "steel", "steel 3", "note \"A & B\" <1>"]);
        let nuts: Vec<&Placed> = exact.parts.iter().filter(|p| p.name.starts_with("steel") && p.piece > Some(1)).collect();
        assert_eq!(nuts.iter().map(|p| p.piece).collect::<Vec<_>>(), [Some(3), Some(3), Some(4)]);
        assert!(nuts.iter().all(|p| only_turns(&p.xf)));
        // Its mirror image is as good a solid, and twice as wide.
        let sides = |k: usize| exact.pieces[k].solid.corners.iter().map(|p| p[0]).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [a.min(x), b.max(x)]);
        assert_eq!((sides(3), sides(4)), ([-1.0, 1.0], [-2.0, 2.0]));
        assert!(exact.pieces[..5].iter().all(|p| p.solid.hulls.iter().all(|h| h.closed && h.hollows.is_empty())));
    }
}
