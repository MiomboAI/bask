//! What the wind does to things with springs in them, trees above all: leaves
//! tremble, twigs nod, limbs sway, and the trunk hardly moves.

use super::{Viewpoint, Wind};
use em_base::{hash, par, Xf, V3};
use em_geo::{Mesh, Shape, Spring};
use em_scene::Item;
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::Arc;

/// Swings per second of a spring 1 cm long; longer ones are slower, as the
/// root of their length: 5 for a leaf, 1 for a twig, .4 for a tree.
const PITCH: f32 = 14.0;
/// By how many radians its end turns in a wind of 1 m/s, and with which power
/// of its length it grows stiffer. The push grows with the square of the wind.
const GIVES: f32 = 0.6;
const STIFFENS: f32 = 1.16;
/// What is shorter than this, cm, feels the same wind as what it hangs from.
const SMALL: f32 = 16.0;
/// A leaf also twists on its stalk, by this share of how far it gives way.
const TWISTS: f32 = 0.7;

/// Let everything that can bend do so while the shutter is open, from the
/// first to the second of two instants, in seconds. Copies of one thing bend
/// alike: they are turned every which way, and nobody compares them.
pub fn stir(items: &mut [Item], wind: &Wind, view: &Viewpoint, shutter: [f32; 2]) {
    if wind.over_land() <= 0.0 {
        return;
    }
    // Shapes that bend: how near they have to be for that to show, and which
    // of those that do show they are.
    let mut known: HashMap<*const Shape, (f32, Option<usize>)> = HashMap::new();
    let mut each: Vec<(Arc<Shape>, Xf)> = vec![];
    let mut which = vec![];
    for (i, x) in items.iter().enumerate().filter(|(_, x)| !x.shape.mesh.springs.is_empty()) {
        let (near, k) = known.entry(Arc::as_ptr(&x.shape)).or_insert_with(|| (view.loses(wind.moves(&x.shape.mesh)), None));
        if view.distance(x.xf[0].o) < *near {
            let k = *k.get_or_insert_with(|| {
                each.push((x.shape.clone(), x.xf[0]));
                each.len() - 1
            });
            which.push((i, k));
        }
    }
    let bent = par::map(each.len(), |k| {
        let (shape, xf) = &each[k];
        Arc::new(shape.moved(wind.bends(&shape.mesh, xf, shutter)))
    });
    which.into_iter().for_each(|(i, k)| items[i].shape = bent[k].clone());
}

impl Wind {
    /// By how many radians the end of a spring turns in a wind of `speed` m/s
    /// that blows across it.
    fn gives(speed: f32, s: &Spring) -> f32 {
        let push = GIVES * s.soft * speed * speed / s.len.powf(STIFFENS);
        push / (1.0 + push)
    }

    /// About how far, in cm, the ends of its springs move.
    fn moves(&self, mesh: &Mesh) -> f32 {
        mesh.springs.iter().map(|s| 0.5 * Wind::gives(self.over_land(), s) * s.len).fold(0.0, f32::max)
    }

    /// `mesh`, which stands where `xf` puts it, from one time to another.
    fn bends(&self, mesh: &Mesh, xf: &Xf, times: [f32; 2]) -> Mesh {
        let back = xf.inverse();
        let sides = [self.dir, self.dir.cross(V3::Y)].map(|d| back.vector(d).norm());
        let mut felt: Vec<[f32; 2]> = Vec::with_capacity(mesh.springs.len());
        mesh.bent(|k, s| {
            let gusts = match s.on {
                Some(i) if s.len < SMALL => felt[i as usize],
                _ => times.map(|t| self.gust(xf.point(s.at), t)),
            };
            felt.push(gusts);
            [0, 1].map(|end| turn(s, k as u32, Wind::gives(gusts[end], s), sides, times[end]))
        })
    }
}

/// How the end of spring number `who` turns that gives way by `far`: it leans with the
/// wind and swings about that at a pitch of its own, a little to the sides
/// too.
fn turn(s: &Spring, who: u32, far: f32, [along, across]: [V3; 2], t: f32) -> V3 {
    let own = |k: u32| hash::unit(hash::combine(who, k));
    let pitch = TAU * PITCH / s.len.sqrt() * (0.75 + 0.5 * own(0));
    let swing = |k: u32, high: f32| (pitch * high * t + TAU * own(k)).sin();
    let push = along * (0.5 + 0.35 * swing(1, 1.0) + 0.25 * swing(2, 1.37)) + across * (0.45 * swing(3, 0.83));
    let twist = if s.len < SMALL { TWISTS * (0.6 * swing(4, 1.21) + 0.4 * swing(5, 1.73)) } else { 0.0 };
    (s.dir.cross(push) + s.dir * twist) * far
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;
    use em_geo::tree::{Foliage, Tree};

    fn beech() -> Mesh {
        let t = Tree {
            height: 1200.0,
            radius: 12.0,
            bare: 0.3,
            spread: 0.5,
            widest: 0.5,
            forks: 1,
            stubs: 4,
            roots: 4,
            limbs: 20,
            twigs: 8,
            sprigs: 5,
            leaves: 6,
            angle: 55.0,
            lift: 0.4,
            hang: 0.1,
            gnarl: 0.4,
            leaf: 9.0,
            slim: 0.6,
            foliage: Foliage::Leaves,
            coarse: 1.0,
            seed: 3,
        };
        t.mesh()
    }

    /// How far corners have moved: those of the trunk up to a height of 2 m,
    /// and the leaves on the whole.
    fn moved(a: &Mesh, b: &Mesh) -> (f32, f32) {
        let way = |i: usize| (a.p[i] - b.p[i]).len();
        let trunk = |p: V3| p.y < 200.0 && p.x.hypot(p.z) < 25.0;
        let foot = (0..a.p.len()).filter(|&i| trunk(a.p[i])).map(way).fold(0.0, f32::max);
        let leaves: Vec<f32> = (0..a.tri.len()).filter(|&t| a.slot_of(t) == 1).map(|t| way(a.tri[t][1] as usize)).collect();
        (foot, leaves.iter().sum::<f32>() / leaves.len() as f32)
    }

    #[test]
    fn leaves_tremble_and_the_trunk_stands() {
        let tree = beech();
        let xf = Xf::translate(v3(300.0, 0.0, -500.0));
        let at = |speed: f32, t: f32| Wind { dir: V3::X, speed: Some(speed) }.bends(&tree, &xf, [t, t + 1.0 / 48.0]);
        let mean = |speed: f32| (0..8).map(|k| moved(&tree, &at(speed, k as f32 * 0.7))).fold((0.0f32, 0.0), |m, w| (m.0.max(w.0), m.1 + w.1 / 8.0));
        let (light, fresh) = (mean(2.2), mean(8.0));
        assert!(light.0 < 0.3 && light.1 > 0.3 && light.1 < 4.0, "{light:?}");
        assert!(fresh.0 < 3.0 && fresh.1 > 4.0 * light.1 && fresh.1 < 60.0, "{fresh:?}");
        // From frame to frame everything goes only a part of its way, and
        // half of that while the shutter is open.
        let (now, next) = (at(2.2, 1.0), at(2.2, 1.0 + 1.0 / 24.0));
        let later = Mesh { p: now.p.iter().zip(&now.motion).map(|(p, m)| *p + *m).collect(), ..now.clone() };
        let (step, blur) = (moved(&now, &next).1, moved(&now, &later).1);
        assert!(step > 0.0 && step < 0.6 * light.1, "{step} {light:?}");
        assert!((blur / step - 0.5).abs() < 0.1, "{blur} {step}");
    }

    #[test]
    fn all_of_a_tree_hangs_together() {
        let tree = beech();
        let bent = Wind { dir: V3::Z, speed: Some(3.0) }.bends(&tree, &Xf::ID, [2.0; 2]);
        // No triangle is torn; leaves bend, which makes them a little longer.
        let edge = |m: &Mesh, t: usize| (0..3).map(|k| (m.p[m.tri[t][k] as usize] - m.p[m.tri[t][(k + 1) % 3] as usize]).len()).fold(0.0, f32::max);
        for t in 0..tree.tri.len() {
            assert!((edge(&bent, t) / edge(&tree, t).max(1e-3) - 1.0).abs() < 0.06 || edge(&tree, t) < 1e-3, "triangle {t}");
        }
        // Every spring grows out of the one that holds it.
        for s in tree.springs.iter() {
            let Some(on) = s.on.map(|i| &tree.springs[i as usize]) else { continue };
            let from = s.at - on.at;
            let beside = (from - on.dir * from.dot(on.dir)).len();
            assert!(from.len() < 1.6 * on.len + 5.0 && beside < on.len, "{s:?} on {on:?}");
        }
        let rest = tree.springs.iter().map(|s| s.corners.len()).sum::<usize>();
        assert!(rest < tree.p.len() && rest as f32 > 0.95 * tree.p.len() as f32, "all but the roots: {rest} of {}", tree.p.len());
    }
}
