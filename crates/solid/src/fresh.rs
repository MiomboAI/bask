//! Faces of triangles that somebody brings in.

use crate::face::{Face, Side, LEFT, RIGHT};
use crate::fill::fill;
use crate::space::{cross, less, Space};

/// A triangle on its plane.
struct Piece {
    plane: u32,
    up: bool,
    of: u32,
    sides: [Edge; 3],
}

/// One of its sides, from the end that comes first to the other.
#[derive(Copy, Clone)]
struct Edge {
    ends: [u32; 2],
    on: u8,
    /// The line that it is on, unless all triangles there lie in one plane.
    line: Option<u32>,
    /// The triangle that goes on behind it in the same plane, if it is the only one there.
    mate: Option<u32>,
}

/// The faces of these triangles, by the numbers of their corners in space, and with them their
/// sides, and numbers that are the same for faces that are known to meet only along the sides that
/// both have. Triangles that lie beside each other in one plane as they should, with one number,
/// are one face. What has no area is left out: its sides lie on those of others.
pub fn faces(space: &mut Space, corners: &[u32], tri: &[[u32; 3]], of: &[u32]) -> (Vec<Face>, Vec<Side>, Vec<u32>) {
    let pieces = pieces(space, corners, tri, of);
    let (mut faces, mut sides, mut known) = (vec![], vec![], vec![]);
    let mut seen = vec![false; pieces.len()];
    for first in 0..pieces.len() {
        if std::mem::replace(&mut seen[first], true) {
            continue;
        }
        let mut sheet = vec![first];
        let mut at = 0;
        while at < sheet.len() {
            sheet.extend(pieces[sheet[at]].sides.iter().filter_map(|s| s.mate).map(|i| i as usize).filter(|i| !std::mem::replace(&mut seen[*i], true)));
            at += 1;
        }
        sheet.sort_unstable_by_key(|i| (pieces[*i].of, *i));
        // If what they cover together has an outline that does not meet itself, each place in it is
        // covered once, for all of them are turned to the same side. Two are always beside each
        // other.
        let whole = sheet.len() <= 2 || {
            let outline = border(space, &pieces, &sheet, |_| true);
            fill(space, pieces[first].plane, &outline).is_some()
        };
        for own in sheet.chunk_by(|a, b| whole && pieces[*a].of == pieces[*b].of) {
            let Piece { plane, up, of, .. } = pieces[own[0]];
            let from = sides.len();
            sides.extend(border(space, &pieces, own, |p| whole && p.of == of));
            known.push(if whole { first } else { own[0] } as u32);
            faces.push(Face::new(space, (plane, up, of), &sides, from..sides.len()));
        }
    }
    (faces, sides, known)
}

/// The sides of some of the pieces that are not between two with which it `goes`.
fn border(space: &mut Space, pieces: &[Piece], own: &[usize], goes: impl Fn(&Piece) -> bool) -> Vec<Side> {
    let mut border = vec![];
    for piece in own.iter().map(|i| &pieces[*i]) {
        for side in piece.sides.iter().filter(|s| !s.mate.is_some_and(|m| goes(&pieces[m as usize]))) {
            let line = side.line.unwrap_or_else(|| {
                let across = space.across(piece.plane, side.ends);
                space.side_line(side.ends, [piece.plane, across])
            });
            border.push(Side { line, ends: side.ends, on: side.on });
        }
    }
    border
}

/// The triangles that have an area.
fn pieces(space: &mut Space, corners: &[u32], tri: &[[u32; 3]], of: &[u32]) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::with_capacity(tri.len());
    // By the ends of sides and the planes, the number of the piece and that of the side.
    let mut all: Vec<([u32; 2], u32, bool, u8, u32, u8)> = Vec::with_capacity(3 * tri.len());
    for (t, of) in tri.iter().zip(of) {
        let t = t.map(|i| corners[i as usize]);
        let c = t.map(|p| space.whole(p));
        let normal = cross(less(c[1], c[0]), less(c[2], c[0]));
        if normal == [0; 3] {
            continue;
        }
        let (plane, up) = space.plane(normal, c[0]);
        let sides = [0, 1, 2].map(|k| {
            let j = (k + 1) % 3;
            let ahead = c[k] < c[j];
            let ends = if ahead { [t[k], t[j]] } else { [t[j], t[k]] };
            let on = if ahead == up { LEFT } else { RIGHT };
            all.push((ends, plane, up, on, pieces.len() as u32, k as u8));
            Edge { ends, on, line: None, mate: None }
        });
        pieces.push(Piece { plane, up, of: *of, sides });
    }
    all.sort_unstable();
    for side in all.chunk_by(|a, b| a.0 == b.0) {
        let (first, last) = (side[0].1, side[side.len() - 1].1);
        if first != last {
            let line = space.side_line(side[0].0, [first, last]);
            side.iter().for_each(|s| pieces[s.4 as usize].sides[s.5 as usize].line = Some(line));
        }
        for two in side.chunk_by(|a, b| (a.1, a.2) == (b.1, b.2)) {
            if let [(_, _, _, LEFT, a, j), (_, _, _, RIGHT, b, k)] = *two {
                pieces[a as usize].sides[j as usize].mate = Some(b);
                pieces[b as usize].sides[k as usize].mate = Some(a);
            }
        }
    }
    pieces
}
