//! The moment in which a lamp goes on or out.
//!
//! The rim of a flame is seen by some of the samples of a pixel and missed by
//! others. By its own noise such a pixel cannot tell for certain that the flame
//! is gone in the next frame, and light is a thousand times as bright as what is
//! dark: a little of it, taken over from the frame before, still shows as the
//! hollow outline of a flame that is out. But the scene knows. What was taken by
//! another light is another picture, as if there were a cut.

use super::plate::Plate;
use em_render::Projection;
use std::ops::Range;

/// So many times as bright as in the other frame a lamp has been switched. What
/// flickers or is dimmed slowly changes less within a window.
const TIMES: f32 = 4.0;
/// Share of the light of all lamps in the picture that one has to have.
const SHARE: f32 = 0.01;
/// Lamps closer to the edge of the picture than this share of it may have gone out
/// of the picture instead.
const EDGE: f32 = 0.08;
/// How far a lamp may get from one frame to another if there are not as many as
/// before, as a share of its distance.
const NEAR: f32 = 0.04;

/// The frames around number `mid` up to where a lamp is switched.
pub fn around(window: &[Plate], mid: usize) -> Range<usize> {
    let shown: Vec<Vec<(usize, f32)>> = window.iter().map(shown).collect();
    let same = |i: &usize| !(misses(window, &shown, mid, *i) || misses(window, &shown, *i, mid));
    let before = (0..mid).rev().take_while(same).count();
    let after = (mid + 1..window.len()).take_while(same).count();
    mid - before..mid + after + 1
}

/// The lamps well inside a picture that count, and how bright they are.
fn shown(p: &Plate) -> Vec<(usize, f32)> {
    let view = Projection::new(&p.camera, p.w, p.h);
    let (w, h) = (p.w as f32, p.h as f32);
    let inside = |x: f32, n: f32| x > EDGE * n && x < (1.0 - EDGE) * n;
    let is_shown = |(_, (c, _)): &(usize, &(em_base::V3, f32))| view.of(*c).is_some_and(|(x, y)| inside(x, w) && inside(y, h));
    let all: Vec<(usize, f32)> = p.lamps.iter().enumerate().filter(is_shown).map(|(i, l)| (i, l.1)).collect();
    let least = SHARE * all.iter().map(|l| l.1).sum::<f32>();
    all.into_iter().filter(|l| l.1 > least).collect()
}

/// Is a lamp that frame `a` shows not lit in frame `b`?
fn misses(window: &[Plate], shown: &[Vec<(usize, f32)>], a: usize, b: usize) -> bool {
    let (here, there) = (&window[a].lamps, &window[b].lamps);
    shown[a].iter().any(|&(i, light)| {
        let c = here[i].0;
        let near = NEAR * (c - window[a].camera.xf[0].o).len();
        // Lamps keep their order as long as there are as many.
        let left = match here.len() == there.len() {
            true => there[i].1,
            false => there.iter().filter(|l| (l.0 - c).len() < near).map(|l| l.1).sum(),
        };
        light > TIMES * left
    })
}

#[cfg(test)]
mod tests {
    use super::super::merge::merge;
    use super::*;
    use em_base::{hash, v3, V3};
    use em_render::Frame;

    const W: usize = 64;
    const H: usize = 36;
    const FLAME: f32 = 1e4;

    /// A flame in a dark room, or one that is out: its rim is seen by some samples only.
    fn frame(seed: usize, lamps: &[(V3, f32)]) -> Plate {
        let mut f = Frame::new(W, H);
        f.lamps = lamps.to_vec();
        let lit = !lamps.is_empty() && lamps[0].1 > 0.0;
        for i in 0..W * H {
            let (x, y) = ((i % W) as f32 + 0.5 - W as f32 * 0.5, (i / W) as f32 + 0.5 - H as f32 * 0.5);
            let share = if lit { (0.5 + (6.0 - x.hypot(y)) / 5.0).clamp(0.0, 1.0) } else { 0.0 };
            let met = (0..4).filter(|k| hash::Rng::new(((seed * W * H + i) * 4 + k) as u32).f() < share).count() as f32 / 4.0;
            f.air.light.mean[i] = V3::splat(1.0 + FLAME * met);
            (f.air.light.count[i], f.air.var[i]) = (4, FLAME * FLAME * met * (1.0 - met) / 3.0);
            f.pos[i] = v3(x, -y, -100.0);
        }
        Plate::new(&f)
    }

    #[test]
    fn a_flame_that_is_out_leaves_no_outline() {
        let at = v3(0.0, 0.0, -100.0);
        let window: Vec<Plate> = (0..6).map(|k| frame(k, &vec![(at, 50.0); (k < 3) as usize])).collect();
        let ghost = |w: &[Plate], mid: usize| {
            let merged = merge(w, mid);
            (0..W * H).map(|i| merged.air.mean.pixel(i).x).fold(0.0, f32::max)
        };
        assert_eq!((around(&window, 2), around(&window, 3)), (0..3, 3..6));
        let (all, alike) = (ghost(&window, 3), ghost(&window[3..6], 0));
        assert!(all > 20.0 && alike < 1.01, "{all} from all frames, {alike} from those without it");
    }

    #[test]
    fn what_flickers_moves_or_leaves_is_not_switched() {
        let lamps = |of: &dyn Fn(usize) -> Vec<(V3, f32)>| {
            let window: Vec<Plate> = (0..5).map(|k| frame(k, &of(k))).collect();
            around(&window, 2)
        };
        let at = |x: f32| v3(x, 0.0, -100.0);
        assert_eq!(lamps(&|k| vec![(at(0.0), [50.0, 40.0, 60.0, 45.0, 55.0][k])]), 0..5);
        assert_eq!(lamps(&|k| vec![(at(4.0 * k as f32), 50.0)]), 0..5);
        // One passes the edge of the picture, and is no longer told of. One of a hundred goes out.
        let edge = Projection::new(&em_scene::Camera::default(), W, H).of(at(1.0)).map(|(x, _)| x - W as f32 * 0.5).unwrap();
        let side = 0.47 * W as f32 / edge;
        assert_eq!(lamps(&|k| [vec![(at(0.0), 50.0)], if k < 3 { vec![(at(side), 50.0)] } else { vec![] }].concat()), 0..5);
        let small = |k: usize| [vec![(at(0.0), 50.0)], if k < 3 { vec![(at(3.0), 0.3)] } else { vec![] }].concat();
        assert_eq!(lamps(&small), 0..5);
        // One of two goes out, and another is dimmed to nothing at once.
        assert_eq!(lamps(&|k| [vec![(at(0.0), 50.0)], if k < 3 { vec![(at(9.0), 50.0)] } else { vec![] }].concat()), 0..3);
        assert_eq!(lamps(&|k| vec![(at(0.0), if k < 3 { 50.0 } else { 0.5 })]), 0..3);
    }
}
