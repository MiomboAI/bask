//! Where the outlines of two things run along each other in the picture. In a
//! good picture things stand clearly apart, or clearly one before the other;
//! where their edges merely touch, depth is lost and the eye sticks to the spot.

use crate::group::Solid;
use crate::listed::shows_named;
use crate::names::{Named, Names};
use crate::survey::{spread, Grid};
use em_base::Aabb;
use em_scene::Camera;
use std::collections::HashMap;

/// Rays across the picture. Edges touch if no more than one lies between them.
const COLUMNS: usize = 96;
/// Along so many rays any two outlines that cross are close.
const CROSSING: usize = 8;
/// More than this of one kind are a heap or a row, in which all things touch.
const FEW: usize = 3;
/// A thing whose edge is spread over more than this share of the picture's
/// width has none that could touch another.
const SOFT: f32 = 0.01;

/// Pairs of things that stand side by side and whose outlines run along each
/// other.
pub fn touching(names: &Names, cam: &Camera, aspect: f32) -> Vec<(String, String)> {
    let mut kinds: HashMap<&str, usize> = HashMap::new();
    names.values().for_each(|n| *kinds.entry(&n.name).or_default() += 1);
    let (eye, ahead) = (cam.xf[0].o, -cam.xf[0].z);
    let sharp = |n: &Named| spread(cam, ahead.dot(n.bounds().center() - eye)) < SOFT;
    let mut count: HashMap<&str, usize> = HashMap::new();
    let mut things: Vec<(String, &Named)> = vec![];
    for n in names.values() {
        let k = count.entry(&n.name).or_default();
        *k += 1;
        if shows_named(n) && !n.blends && kinds[&*n.name] <= FEW && sharp(n) {
            let name = if *k == 1 { n.name.to_string() } else { format!("{} {k}", n.name) };
            things.push((name, n));
        }
    }
    if things.len() < 2 {
        return vec![];
    }
    let grid = Grid::new(cam, COLUMNS, aspect);
    let mut outlines: Vec<Option<Outline>> = things.iter().map(|_| None).collect();
    let mut out = vec![];
    for i in 0..things.len() {
        for j in i + 1..things.len() {
            if !beside(&things[i].1.bounds(), &things[j].1.bounds()) {
                continue;
            }
            for k in [i, j] {
                outlines[k].get_or_insert_with(|| Outline::new(&things[k].1.whole, &grid));
            }
            let (Some(a), Some(b)) = (&outlines[i], &outlines[j]) else { continue };
            if a.rays.iter().filter(|k| b.near[**k]).count() > CROSSING {
                out.push((things[i].0.clone(), things[j].0.clone()));
            }
        }
    }
    out
}

/// Do two things stand on the same ground, neither of them within the other?
fn beside(a: &Aabb, b: &Aabb) -> bool {
    let (tall, both) = (a.size().y.min(b.size().y), a.union(b));
    let holds = |o: &Aabb| (both.size() - o.size()).max_comp() < 0.05 * o.size().max_comp();
    (a.lo.y - b.lo.y).abs() < 0.1 * tall && !holds(a) && !holds(b)
}

/// Where a thing ends in a picture.
struct Outline {
    /// The rays that meet it next to one that does not.
    rays: Vec<usize>,
    /// Whether a ray is one of these or next to one, be it across a corner.
    near: Vec<bool>,
}

impl Outline {
    /// Where the picture ends there is no outline.
    fn new(thing: &Solid, grid: &Grid) -> Outline {
        let (w, h) = (grid.w, grid.h);
        let met = grid.met(thing);
        let ends = |&k: &usize| {
            let (x, y) = (k % w, k / w);
            met[k] && (x > 0 && !met[k - 1] || x + 1 < w && !met[k + 1] || y > 0 && !met[k - w] || y + 1 < h && !met[k + w])
        };
        let rays: Vec<usize> = (0..w * h).filter(ends).collect();
        let mut near = vec![false; w * h];
        for &k in &rays {
            let (x, y) = (k % w, k / w);
            for row in y.saturating_sub(1)..(y + 2).min(h) {
                near[row * w + x.saturating_sub(1)..row * w + (x + 2).min(w)].fill(true);
            }
        }
        Outline { rays, near }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cache, Film};

    fn touching(src: &str) -> Vec<(String, String)> {
        let film = Film::compile(src).unwrap();
        let mut stage = film.stage(0, Cache::default()).unwrap();
        stage.survey().unwrap().touching
    }

    #[test]
    fn edges_that_run_along_each_other_are_noticed() {
        let two = |x: f32, how: &str| {
            touching(&format!("a = box 10,16,4 at 0,0\nb = box 6,9,4 at {x},9\nshot 2s 85mm still on a medium {how} level shift 0"))
        };
        assert_eq!(two(7.2, "around 0"), [("a".to_string(), "b".to_string())]);
        assert!(two(12.0, "around 0").is_empty() && two(3.0, "around 0").is_empty());
        // Nobody asked for exactly this side.
        assert!(two(7.2, "front").is_empty() && two(7.2, "").is_empty());
    }

    /// All around the rim there is one ray that misses, but not where the picture cuts a
    /// thing off.
    #[test]
    fn an_outline_goes_round_a_thing_and_ends_with_the_picture() {
        let film = Film::compile("ball 9 at -9,0,0\nshot 1s 85mm still from 0,9,70 to 9,9,0").unwrap();
        let cam = film.stage(0, Cache::default()).unwrap().scene(0).unwrap().camera;
        let (ball, grid) = (Solid::new(film.things()), Grid::new(&cam, 45, 1.5));
        let (w, o) = (grid.w as i32, Outline::new(&ball, &grid));
        let at = |k: usize| (k as i32 % w, k as i32 / w);
        let meets = |x: i32, y: i32| ball.cast(grid.eye, grid.way((y * w + x) as usize)).is_some();
        let within = |x: i32, y: i32| (0..w).contains(&x) && (0..grid.h as i32).contains(&y);
        let next = |(x, y): (i32, i32)| [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)];
        for k in 0..grid.w * grid.h {
            let (x, y) = at(k);
            let rim = meets(x, y) && next((x, y)).into_iter().any(|(x, y)| within(x, y) && !meets(x, y));
            assert_eq!(o.rays.contains(&k), rim, "{x} {y}");
            assert_eq!(o.near[k], o.rays.iter().map(|k| at(*k)).any(|(a, b)| (a - x).abs() <= 1 && (b - y).abs() <= 1), "{x} {y}");
        }
        assert!(o.rays.len() > 20 && (0..grid.h as i32).any(|y| meets(0, y)), "it is cut off on the left");
    }

    #[test]
    fn what_is_out_of_focus_has_no_edge_to_touch() {
        let behind = |stop: &str| {
            touching(&format!("a = box 10,16,4 at 0,0\nb = box 6,12,4 at 10.3,-60\nshot 2s 85mm {stop} still on a medium around 0 level shift 0"))
        };
        assert!(behind("f22").len() == 1 && behind("f1.8").is_empty());
    }

    #[test]
    fn what_stands_on_a_thing_or_is_one_of_many_does_not_touch_it() {
        assert!(touching("table oak\n  p = plate\n    mug\nshot 2s on p").is_empty());
        assert!(touching("for i 6\n  box 4,12,4 at i*4.2,0\nshot 2s on box around 0").is_empty());
    }
}
