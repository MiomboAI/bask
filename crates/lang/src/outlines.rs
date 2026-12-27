//! Where the outlines of two things run along each other in the picture. In a
//! good picture things stand clearly apart, or clearly one before the other;
//! where their edges merely touch, depth is lost and the eye sticks to the spot.

use crate::listed::{shown, Listed};
use crate::names::{Named, Names};
use crate::survey::{crosses, direction, spread};
use em_base::Aabb;
use em_scene::Camera;
use std::collections::HashMap;

/// Rays across the picture. Edges touch if no more than one lies between them.
const COLUMNS: i32 = 96;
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
    let single = |n: &Named| !n.blends && kinds[&*n.name] <= FEW;
    let things: Vec<Listed> = shown(names).into_iter().filter(|l| single(&l.it) && sharp(&l.it)).collect();
    let mut edges: Vec<Option<Vec<(i32, i32)>>> = vec![None; things.len()];
    let mut out = vec![];
    for i in 0..things.len() {
        for j in i + 1..things.len() {
            if !beside(&things[i].it.bounds(), &things[j].it.bounds()) {
                continue;
            }
            for k in [i, j] {
                edges[k].get_or_insert_with(|| edge(&things[k].it, cam, aspect));
            }
            let (Some(a), Some(b)) = (&edges[i], &edges[j]) else { continue };
            let near = |p: &&(i32, i32)| b.iter().any(|q| (p.0 - q.0).abs() <= 1 && (p.1 - q.1).abs() <= 1);
            if a.iter().filter(near).count() > CROSSING {
                out.push((things[i].name.clone(), things[j].name.clone()));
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

/// The rays that meet a thing next to one that does not. Where the picture
/// ends there is no outline.
fn edge(n: &Named, cam: &Camera, aspect: f32) -> Vec<(i32, i32)> {
    let (w, h) = (COLUMNS, (COLUMNS as f32 / aspect) as i32);
    let eye = cam.xf[0].o;
    let meets = |k: i32| {
        let d = direction(cam, (k % w) as f32 + 0.5, (k / w) as f32 + 0.5, w as usize, h as usize);
        crosses(&n.whole.bounds, eye, d) && n.whole.cast(eye, d).is_some()
    };
    let met: Vec<bool> = (0..w * h).map(meets).collect();
    let open = |x: i32, y: i32| (0..w).contains(&x) && (0..h).contains(&y) && !met[(y * w + x) as usize];
    let ends = |&(x, y): &(i32, i32)| {
        met[(y * w + x) as usize] && (open(x - 1, y) || open(x + 1, y) || open(x, y - 1) || open(x, y + 1))
    };
    (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).filter(ends).collect()
}

#[cfg(test)]
mod tests {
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
