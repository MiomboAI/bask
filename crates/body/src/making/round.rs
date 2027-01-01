//! The walls of round holes. Most of them are plain, and then they are quickly told by what
//! they are; all others are left to those who tell what every face of a body is.

use super::form::Form;
use crate::groups::Groups;
use crate::sides::LONE;
use crate::solid;
use crate::wide::{wide, W3};
use em_base::V3;
use std::array::from_fn;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::TAU;

/// What goes on all around looks at least so much both ways along two of the axes, wherever its
/// own goes, but for a gap that it may have, and somewhere all but straight across the third.
const BOTH: f64 = 0.5;
const STRAIGHT: f64 = 0.02;
/// What is plain looks towards all of so many parts of the way around, but one.
const PARTS: u32 = 12;
/// It has so many faces at least, and from corner to corner of them it is round to the eye.
const FACES: usize = 48;
/// What goes along an axis looks no more along that than this, and what is not quite so but all
/// but may be a part of the same hole. What is round looks towards its middle, as a cosine.
const ALONG: f64 = 1e-4;
const NEARLY: f64 = 0.05;
const INWARD: f64 = 0.9999;

/// How wide the round holes of a form are that go straight on, and which of them each triangle
/// is on, `LONE` if none. Only those are looked at that some of these triangles are on.
pub fn holes(form: &Form, near: impl Iterator<Item = u32>) -> (Vec<f64>, Vec<u32>) {
    let tri = &form.body.tri;
    let near: BTreeSet<u32> = near.collect();
    let look = |t: u32| form.looks[t as usize];
    let mut left: Vec<u32> = (0..tri.len() as u32).filter(|t| form.hollow(*t).is_some()).collect();
    let (mut wide, mut of) = (vec![], vec![LONE; tri.len()]);
    for along in 0..3 {
        let straight: Vec<u32> = left.iter().copied().filter(|t| look(*t)[along].abs() < NEARLY).collect();
        for own in pieces(form, &straight).into_iter().filter(|own| own.len() >= FACES && own.iter().any(|t| near.contains(t))) {
            if let Some(w) = plain(form, &own, along) {
                own.iter().for_each(|t| of[*t as usize] = wide.len() as u32);
                wide.push(w);
            }
        }
        left.retain(|t| of[*t as usize] == LONE);
    }
    let others: Vec<Vec<u32>> = pieces(form, &left).into_iter().filter(|own| own.iter().any(|t| near.contains(t)) && may_go_around(own.iter().map(|t| look(*t)))).collect();
    if !others.is_empty() {
        // They are told together with all that goes on from them without an edge.
        let mut smooth = Groups::new(form.body.p.len());
        tri.iter().for_each(|t| (1..3).for_each(|k| smooth.unite(t[0], t[k])));
        let own: BTreeSet<u32> = others.iter().flatten().map(|t| smooth.first(tri[*t as usize][0])).collect();
        let count: Vec<bool> = tri.iter().map(|t| own.contains(&smooth.first(t[0]))).collect();
        let (more, on) = solid::holes(&form.body, &count);
        let first = wide.len() as u32;
        on.iter().zip(&mut of).filter(|(on, _)| **on != LONE).for_each(|(on, of)| *of = first + on);
        wide.extend(more);
    }
    // The one that begins first is the first.
    let mut number = vec![LONE; wide.len()];
    let mut all = vec![];
    for of in of.iter_mut().filter(|of| **of != LONE) {
        let own = &mut number[*of as usize];
        if *own == LONE {
            *own = all.len() as u32;
            all.push(wide[*of as usize]);
        }
        *of = *own;
    }
    (all, of)
}

/// Those of these triangles together that have a corner in common.
fn pieces(form: &Form, own: &[u32]) -> Vec<Vec<u32>> {
    let mut groups = Groups::new(own.len());
    let mut at = HashMap::new();
    for (k, t) in (0..).zip(own) {
        for i in form.body.tri[*t as usize] {
            let p = form.body.p[i as usize];
            // 0 and -0 are one place.
            groups.unite(*at.entry([p.x, p.y, p.z].map(|c| (c + 0.0).to_bits())).or_insert(k), k);
        }
    }
    let mut all: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    (0..).zip(own).for_each(|(k, t)| all.entry(groups.first(k)).or_default().push(*t));
    all.into_values().collect()
}

/// May there be a hole among what looks these ways? One that rounds an inner corner is none, nor
/// is the rounded end of one.
fn may_go_around(looks: impl Iterator<Item = W3>) -> bool {
    let [lo, hi] = looks.fold([[1.0; 3], [-1.0; 3]], |[a, b], l| [from_fn(|k| l[k].min(a[k])), from_fn(|k| l[k].max(b[k]))]);
    (0..3).filter(|k| lo[*k] < -BOTH && hi[*k] > BOTH).count() > 1 && (0..3).all(|k| lo[k] < STRAIGHT && hi[k] > -STRAIGHT)
}

/// How wide it is if it is a plain hole along this axis: all corners are as far from the middle,
/// the surface looks there, and it goes on all around.
fn plain(form: &Form, own: &[u32], along: usize) -> Option<f64> {
    if own.iter().any(|t| form.looks[*t as usize][along].abs() > ALONG) {
        return None;
    }
    let parts = own.iter().map(|t| form.looks[*t as usize]).fold(0u32, |parts, l| {
        let turn = l[(along + 1) % 3].atan2(l[(along + 2) % 3]).rem_euclid(TAU) / TAU;
        parts | 1 << ((turn * PARTS as f64) as u32).min(PARTS - 1)
    });
    if parts.count_ones() + 1 < PARTS {
        return None;
    }
    let flat = |v: V3| -> [f64; 2] { from_fn(|k| wide(v)[(along + 1 + k) % 3]) };
    let corners = || own.iter().flat_map(|t| form.body.tri[*t as usize]).map(|i| (flat(form.body.p[i as usize]), form.body.n[i as usize]));
    let many = corners().count() as f64;
    let from = corners().fold([0.0; 2], |s, (p, _)| from_fn(|k| s[k] + p[k] / many));
    // The circle that is nearest to all of them.
    let mut sums = [0.0; 5];
    for (p, _) in corners() {
        let [x, y] = from_fn(|k| p[k] - from[k]);
        let far = x * x + y * y;
        sums.iter_mut().zip([x * x, x * y, y * y, 0.5 * far * x, 0.5 * far * y]).for_each(|(s, v)| *s += v);
    }
    let [xx, xy, yy, x, y] = sums;
    let all = xx * yy - xy * xy;
    let middle = [from[0] + (x * yy - y * xy) / all, from[1] + (y * xx - x * xy) / all];
    let far = |p: [f64; 2]| (p[0] - middle[0]).hypot(p[1] - middle[1]);
    let r = corners().map(|(p, _)| far(p)).sum::<f64>() / many;
    let is_round = |(p, n): ([f64; 2], V3)| {
        let to = [middle[0] - p[0], middle[1] - p[1]].map(|c| c / r);
        (far(p) - r).abs() < form.touch && (0..2).map(|k| to[k] * flat(n)[k]).sum::<f64>() > INWARD
    };
    corners().all(is_round).then_some(2.0 * r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::form::Piece;
    use em_base::Xf;
    use em_geo::shapes;

    #[test]
    fn a_plain_hole_is_as_wide_as_others_tell() {
        let ring: Vec<(f32, f32)> = (0..64).map(|k| (k as f32 * std::f32::consts::TAU / 64.0).sin_cos()).map(|(s, c)| (0.3 + 0.2 * c, 0.2 * s - 0.1)).collect();
        let body = crate::body::Body::new(&shapes::extrude(&[(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)], &[ring], 0.5, 0.0));
        let form = Form::of(&[Piece { body: &body, xf: Xf::ID, crafts: vec![None; body.runs.len()] }], V3::ZERO);
        let every = 0..form.body.tri.len() as u32;
        let (wide, of) = holes(&form, every.clone());
        let (told, on) = solid::holes(&form.body, &vec![true; every.len()]);
        assert_eq!((wide.len(), told.len()), (1, 1));
        assert!((wide[0] - 0.4).abs() < 1e-5 && (wide[0] - told[0]).abs() < 1e-5, "{wide:?} {told:?}");
        assert_eq!(of, on);
    }
}
