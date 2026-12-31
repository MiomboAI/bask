//! What is left of the faces of bodies: the pieces that have something solid on one side only.

use crate::face::{Face, Side, BOTH, LEFT, RIGHT};
use crate::levels::{above, Depth};
use crate::space::Space;
use crate::tree::{Reach, NONE};
use crate::weave::{Bodies, Weave};
use crate::Fault;
use em_base::hash::Map;

/// Pieces that are one face: of one plane, looking to one side of it, with one number.
type Kind = (u32, bool, u32);

/// Faces that are being put together, each with its sides.
#[derive(Default)]
struct Made {
    of: Map<Kind, u32>,
    kinds: Vec<Kind>,
    sides: Vec<Vec<Side>>,
}

impl Made {
    fn kind(&mut self, kind: Kind) -> u32 {
        let next = self.kinds.len() as u32;
        let own = *self.of.entry(kind).or_insert(next);
        if own == next {
            self.kinds.push(kind);
            self.sides.push(vec![]);
        }
        own
    }
}

/// The faces around all that `is_solid` finds solid by how deep it is there in either body. Those
/// of the second body begin at `second`. Faces with one number in `known` meet nowhere but along
/// the sides that both have, and no two of what is made do.
pub fn settle(space: &mut Space, faces: &[Face], sides: &[Side], second: usize, known: &[u32], is_solid: impl Fn(Depth) -> bool) -> Result<(Vec<Face>, Vec<Side>), Fault> {
    let reach = [&faces[..second], &faces[second..]].map(|own| Reach::of(own.iter().flat_map(|f| f.reach.0)));
    let alone = second == faces.len();
    let near = |i: usize| alone || faces[i].reach.meets(&reach[(i < second) as usize]);
    let bodies = Bodies { faces, sides, second, known, near: (0..faces.len() as u32).filter(|i| near(*i as usize)).collect(), reach };
    let weave = Weave::new(space, &bodies);
    let depths = above(space, &bodies, &weave)?;

    // Far from the other body all stays or goes as a whole.
    let far = [[1, 0], [0, 1]].map(|own| is_solid(own) != is_solid([0; 2]));
    let mut made = Made::default();
    let mut out = (vec![], vec![]);
    for (i, face) in faces.iter().enumerate().filter(|(i, _)| far[(*i >= second) as usize]) {
        let own = &sides[face.sides.clone()];
        if near(i) {
            let kind = made.kind((face.plane, face.up, face.of));
            made.sides[kind as usize].extend(own.iter().filter(|s| !bodies.is_near(space, i as u32, s)));
        } else {
            let from = out.1.len();
            out.1.extend_from_slice(own);
            out.0.push(Face { sides: from..out.1.len(), ..face.clone() });
        }
    }

    // What there is on each side of every edge.
    let kinds: Vec<u32> = weave.halves.iter().zip(&depths).map(|(half, above)| {
        let below = [above[0] + half.step[0], above[1] + half.step[1]];
        let up = is_solid(below);
        if up == is_solid(*above) {
            return NONE;
        }
        let of = half.faces[!up as usize].or(half.faces[up as usize]).expect("some face covers it");
        made.kind((half.plane, up, faces[of as usize].of))
    }).collect();
    let stays: Vec<Vec<(u32, u8)>> = weave.edges.iter().map(|edge| {
        let mut own = vec![];
        for sheet in edge.halves.clone().collect::<Vec<_>>().chunk_by(|a, b| weave.halves[*a].plane == weave.halves[*b].plane) {
            let on = |left: bool| sheet.iter().find(|i| weave.halves[**i].left == left).map_or(NONE, |i| kinds[*i]);
            match [on(true), on(false)] {
                [a, b] if a == b => own.push((a, BOTH)),
                [a, b] => own.extend([(a, LEFT), (b, RIGHT)]),
            }
        }
        own.retain(|s| s.0 != NONE);
        // Where no face ends there is no edge.
        if own.iter().all(|s| s.1 == BOTH) { vec![] } else { own }
    }).collect();

    // A point at which nothing happens but that one edge goes on as another in the same line is
    // none.
    let mut ends: Vec<(u32, u32)> = vec![(0, NONE); space.points.len()];
    for edge in weave.edges.iter().zip(&stays).filter(|e| !e.1.is_empty()).map(|e| e.0) {
        for p in edge.ends {
            let end = &mut ends[p as usize];
            *end = (end.0 + 1, if end.1 == NONE || end.1 == edge.line { edge.line } else { NONE - 1 });
        }
    }
    let goes_on = |p: u32| (alone || bodies.holds(space, p)) && ends[p as usize].0 == 2 && ends[p as usize].1 < NONE - 1;
    let mut i = 0;
    while i < weave.edges.len() {
        let (line, [from, mut to], own) = (weave.edges[i].line, weave.edges[i].ends, &stays[i]);
        i += 1;
        if own.is_empty() {
            continue;
        }
        while goes_on(to) && weave.edges.get(i).is_some_and(|next| next.line == line && next.ends[0] == to) {
            to = weave.edges[i].ends[1];
            i += 1;
        }
        for &(kind, on) in own {
            made.sides[kind as usize].push(Side { line, ends: [from, to], on });
        }
    }
    for (kind, own) in made.kinds.into_iter().zip(made.sides).filter(|m| !m.1.is_empty()) {
        let from = out.1.len();
        out.1.extend(own);
        out.0.push(Face::new(space, kind, &out.1, from..out.1.len()));
    }
    Ok(out)
}
