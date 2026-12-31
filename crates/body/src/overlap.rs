//! What of a body is there more than once: solids that stand in each other, as the
//! spokes of a wheel end within its rim, and one that goes through itself. A picture
//! does not show that; what adds up their volumes finds too much.

use crate::body::Body;
use crate::groups::Groups;
use crate::lines::{Crossing, Lines};
use crate::wide::{sub, wide, W3};
use em_base::{Xf, V3};

/// A body is looked at along about so many lines for each of its triangles, but not
/// along fewer than `LEAST` or more than `MOST`.
const EACH: f64 = 4.0;
const LEAST: f64 = 1024.0;
const MOST: f64 = 16_384.0;
/// How much the rows of these lean across the body: no row runs along a straight wall
/// then, and the few lines tell how much is on either side of it as well as many.
const LEAN: f64 = 0.236;
/// So many rows go across a long body: more would have nearly all of their lines beside it.
const ACROSS: f64 = 128.0;
/// Solids that share no more than this part of the way through a body only touch.
const TOUCH: f64 = 1e-4;

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Overlap {
    /// How many solids stand in each other. None may, and still one goes through
    /// itself.
    pub solids: usize,
    /// How much they fill, and how much more than that their volumes add up to.
    pub filled: f64,
    pub more: f64,
}

impl Overlap {
    /// That of a body that is closed.
    pub fn of(body: &Body) -> Option<Overlap> {
        let reach = body.bounds(&Xf::ID);
        let (lo, size) = (wide(reach.lo), wide(reach.size()));
        // The lines go the shortest way through: across it there is most to see.
        let along = (0..3).min_by(|a, b| size[*a].total_cmp(&size[*b])).expect("there are three");
        let [u, v] = [(along + 1) % 3, (along + 2) % 3];
        let grain = (size[u] * size[v] / (EACH * body.tri.len() as f64).clamp(LEAST, MOST)).sqrt();
        if !body.is_solid() || grain <= 0.0 {
            return None;
        }
        let (lean, many) = laid(size[u], size[v], grain);
        let place = |p: &V3| -> W3 {
            let p = sub(wide(*p), lo).map(|c| c / grain);
            [p[u] + lean * p[v], p[v] - lean * p[u] + lean * size[u] / grain, p[along]]
        };
        let p: Vec<W3> = body.p.iter().map(place).collect();
        let lines = Lines::of(&p, &body.tri, 2, many);
        // Along each of them, from one wall to the next: how many times it is within.
        let times = |line: &[Crossing]| {
            let mut times = 0;
            line.windows(2).map(|w| {
                times += if w[0].out { -1 } else { 1 };
                (times, w[1].far - w[0].far)
            }).filter(|(times, _)| *times > 0).fold((0.0, 0.0), |(sum, filled), (times, long)| (sum + times as f64 * long, filled + long))
        };
        let (sum, filled) = lines.each().map(times).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
        // As far apart as the lines are when the rows lean.
        let each = grain.powi(3) / (1.0 + lean * lean);
        let solids = if sum > filled { stand(body, &lines, TOUCH * size[along] / grain) } else { 0 };
        Some(Overlap { solids, filled: each * filled, more: each * (sum - filled) })
    }
}

/// How much the rows of lines that are `grain` apart lean across a body, and how many
/// lines it takes either way to have all of it among them.
fn laid(wide: f64, deep: f64, grain: f64) -> (f64, [usize; 2]) {
    let lean = LEAN.min(ACROSS * grain / wide.max(deep));
    (lean, [wide + lean * deep, deep + lean * wide].map(|s| (s / grain).ceil() as usize))
}

/// How many solids of a body have some of another within them for longer than `touch`
/// along one of the lines.
fn stand(body: &Body, lines: &Lines, touch: f64) -> usize {
    let (solid, many) = solids(body);
    let mut stands = vec![false; many];
    for line in lines.each() {
        // Within which it is, and how many times.
        let mut within: Vec<(u32, i32)> = vec![];
        for w in line.windows(2) {
            let own = solid[w[0].of as usize];
            let step = if w[0].out { -1 } else { 1 };
            match within.iter_mut().find(|w| w.0 == own) {
                Some(w) => w.1 += step,
                None => within.push((own, step)),
            }
            let now = || within.iter().filter(|w| w.1 > 0);
            if w[1].far - w[0].far > touch && now().count() > 1 && within.iter().map(|w| w.1).sum::<i32>() > 1 {
                now().for_each(|w| stands[w.0 as usize] = true);
            }
        }
    }
    stands.into_iter().filter(|s| *s).count()
}

/// Which solid each triangle of a body belongs to, and how many there are. They are
/// told by their corners, of which no two solids have one in common.
fn solids(body: &Body) -> (Vec<u32>, usize) {
    let mut groups = Groups::new(body.p.len());
    let one = |i: u32| body.one[i as usize];
    body.tri.iter().for_each(|t| {
        groups.unite(one(t[0]), one(t[1]));
        groups.unite(one(t[0]), one(t[2]));
    });
    let mut number = vec![u32::MAX; body.p.len()];
    let mut many = 0;
    let of = body.tri.iter().map(|t| {
        let n = &mut number[groups.first(one(t[0])) as usize];
        if *n == u32::MAX {
            *n = many;
            many += 1;
        }
        *n
    });
    (of.collect(), many as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;
    use em_geo::{shapes, Mesh};

    fn block(size: V3, at: V3) -> Mesh {
        let mut m = shapes::rounded_box(size, 0.0, 1);
        m.transform(&Xf::translate(at));
        m
    }

    fn of(all: &[Mesh]) -> Option<Overlap> {
        let mut m = Mesh::default();
        all.iter().for_each(|a| m.append(a));
        Overlap::of(&Body::new(&m))
    }

    #[test]
    fn solids_that_stand_in_each_other_are_counted_and_so_is_what_they_share() {
        let [a, b] = [0.0, 2.0].map(|x| block(v3(4.0, 2.0, 3.0), v3(x, 0.0, 0.0)));
        // Two of 24 share 12, and the third stands beside them.
        let o = of(&[a.clone(), b, block(v3(1.0, 1.0, 1.0), v3(9.0, 0.0, 0.0))]).unwrap();
        assert!(o.solids == 2 && (o.filled - 37.0).abs() < 0.3 && (o.more - 12.0).abs() < 0.1, "{o:?}");
        let none = |o: Option<Overlap>| o.is_some_and(|o| o.solids == 0 && o.more < 1e-4);
        assert!(none(of(&[a.clone(), block(v3(4.0, 2.0, 3.0), v3(4.0, 0.0, 0.0))])), "they only touch");
        // What is within a hollow is not within the walls around it.
        let mut hollow = block(v3(3.0, 1.0, 2.0), v3(0.0, 0.5, 0.0));
        hollow.tri.iter_mut().for_each(|t| t.swap(0, 1));
        assert!(none(of(&[a, hollow, block(v3(1.0, 0.5, 1.0), v3(0.0, 0.7, 0.0))])));
    }

    /// A cable from one end of a town to the other.
    #[test]
    fn what_is_very_long_takes_no_more_lines_than_it_is_worth() {
        let [a, b] = [0.0, 25_000.0].map(|x| block(v3(100_000.0, 1.0, 2.0), v3(x, 0.0, 0.0)));
        let o = of(&[a, b]).unwrap();
        assert!(o.solids == 2 && (o.more / o.filled - 0.6).abs() < 0.03, "{o:?}");
        for (wide, deep) in [(1e5, 1.0), (2.0, 1e6), (3.0, 3.0)] {
            let (_, many) = laid(wide, deep, (wide * deep / MOST).sqrt());
            assert!(many[0] * many[1] < 20_000_000, "{many:?} lines for {wide} by {deep}");
        }
    }

    #[test]
    fn a_wire_that_crosses_its_own_way_goes_through_itself() {
        let loop_at = |high: f32| (0..=60).map(|k| k as f32 * 0.1).map(|a| (v3(3.0 * a.sin(), high * a, 2.0 * (2.0 * a).sin()), 0.3)).collect::<Vec<_>>();
        let of = |high| of(&[shapes::tube(&loop_at(high), 1.0, 12, 0.0)]).map(|o| (o.solids, o.more / o.filled)).unwrap();
        assert!(of(0.0).0 == 0 && of(0.0).1 > 5e-3 && of(0.0).1 < 5e-2, "{:?}", of(0.0));
        assert_eq!(of(0.3), (0, 0.0), "it passes above itself");
    }
}
