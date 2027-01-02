//! How plants answer the wind. What is soft leans as a whole, every stem at a
//! pitch of its own; what has springs in it bends: leaves and petals tremble,
//! twigs nod, limbs sway, and a trunk hardly moves.

use super::{Viewpoint, Wind};
use em_base::{hash, par, v3, Xf, V3};
use em_geo::{Mesh, Shape, Spring};
use em_scene::Item;
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::Arc;

/// Swings per second of a stem 1 cm high; taller ones are slower, as the root
/// of their height: 1 for a poppy, 2 for a tuft of grass.
const NODS: f32 = 7.5;
/// What a stem remembers of the wind: share of the critical damping, swings
/// until it has forgotten, and moments looked at in that time.
const DAMPED: f32 = 0.16;
const SWINGS: f32 = 1.75;
const PAST: usize = 14;
/// How far it leans in a wind of 1 m/s, as a tangent, and how far it swings
/// about that, along the wind and across it. The push grows with the square of
/// the wind.
const LEANS: f32 = 0.018;
const SWAYS: (f32, f32) = (0.75, 0.5);

/// Swings per second of a spring 1 cm long; longer ones are slower, as the
/// root of their length: 5 for a leaf, 1 for a twig, .4 for a tree.
const PITCH: f32 = 14.0;
/// By how many radians its end turns in a wind of 1 m/s, and with which power
/// of its length it grows stiffer.
const GIVES: f32 = 0.42;
const STIFFENS: f32 = 0.92;
/// What is shorter than this, cm, feels the same wind as what it hangs from.
const SMALL: f32 = 16.0;
/// A leaf also twists on its stalk, by this share of how far it gives way.
const TWISTS: f32 = 0.7;
/// What leans by less than this, as a tangent, does not lean.
const UPRIGHT: f32 = 1e-4;

/// A thing that bends: its shape, where it stands as the shutter opens and
/// closes, and a number of its own.
struct Bending {
    shape: Arc<Shape>,
    xf: [Xf; 2],
    who: u32,
}

/// How far the wind has pushed the top of a thing out of the upright of its own
/// frame, for each cm of height. What was only turned, like a stem in a
/// bouquet, does not lean.
fn lean_of(xf: &Xf) -> V3 {
    let up = xf.z.cross(xf.x).norm();
    xf.y - up * up.dot(xf.y)
}

/// Let everything that can bend do so while the shutter is open, from the
/// first to the second of two instants, in seconds. What leans bends by itself.
/// Copies of a thing that stands upright, as trees do, bend alike: they are
/// turned every which way, and nobody compares them.
pub fn stir(items: &mut [Item], wind: &Wind, view: &Viewpoint, shutter: [f32; 2]) {
    if wind.over_land() <= 0.0 {
        return;
    }
    // Shapes that bend: how near they have to be for that to show, how large
    // they are, and which of those that do show they are.
    let mut known: HashMap<*const Shape, (f32, f32, Option<usize>)> = HashMap::new();
    let mut each: Vec<Bending> = vec![];
    let mut which = vec![];
    for (i, x) in items.iter().enumerate().filter(|(_, x)| !x.shape.mesh.springs.is_empty()) {
        let (near, size, alike) = known.entry(Arc::as_ptr(&x.shape)).or_insert_with(|| {
            let b = x.shape.bounds();
            (view.loses(wind.moves(&x.shape.mesh)), b.lo.len().max(b.hi.len()), None)
        });
        if view.distance(x.xf[0].o) < *near && view.sees(x.xf[0].o, *size) {
            // Heavy sown shapes already sway per spot through `xf`; share one bent
            // spring copy per unique shape instead of cloning millions of moving triangles.
            let leans = x.shape.mesh.tri.len() <= 8_000 && lean_of(&x.xf[0]).len() > UPRIGHT * x.xf[0].y.len();
            let mut one = |who, upright: bool| {
                let xf = if upright { [Xf::translate(x.xf[0].o); 2] } else { x.xf };
                each.push(Bending { shape: x.shape.clone(), xf, who });
                each.len() - 1
            };
            let k = if leans { one(x.id as u32, false) } else { *alike.get_or_insert_with(|| one(0, x.shape.mesh.tri.len() > 8_000)) };
            which.push((i, k));
        }
    }
    let bent = par::map(each.len(), |k| Arc::new(each[k].shape.moved(wind.bends(&each[k], shutter))));
    which.into_iter().for_each(|(i, k)| items[i].shape = bent[k].clone());
}

impl Wind {
    /// How far something soft at `p`, `tall` cm high, leans at time `t`, as the
    /// tangent of the angle in x and z. Gusts push it over, it swings back and
    /// past; and eddies, no two alike, keep it swinging at its own pitch, now
    /// more and now less.
    pub fn lean(&self, p: V3, t: f32, tall: f32, id: u64) -> V3 {
        let own = |k: u32| hash::unit(hash::combine(id as u32 ^ (id >> 32) as u32, k));
        let pitch = TAU * NODS / tall.max(1.0).sqrt() * (0.7 + 0.6 * own(0));
        let step = SWINGS * TAU / pitch / PAST as f32;
        let (mut push, mut all) = (0.0, 0.0);
        for k in 0..PAST {
            let ago = (k as f32 + 0.5) * step;
            let still = (-DAMPED * pitch * ago).exp() * (pitch * ago).sin();
            push += still * self.gust(p, t - ago);
            all += still;
        }
        let far = LEANS * (0.6 + 0.8 * own(1)) * (push / all).max(0.0).powi(2);
        // Two pitches close together swell and fade.
        let swing = |k: u32, high: f32| (pitch * high * t + TAU * own(k)).sin();
        let sways = |k: u32, high: f32| 0.6 * swing(k, high) + 0.4 * swing(k + 1, 1.19 * high);
        let side = v3(-self.dir.z, 0.0, self.dir.x);
        let give = far / (1.0 + far);
        self.dir * give + (self.dir * (SWAYS.0 * sways(2, 1.0)) + side * (SWAYS.1 * sways(4, 0.93))) * (give / (1.0 + far))
    }

    /// By how many radians the end of a spring turns in a wind of `speed` m/s
    /// that blows across it.
    fn gives(speed: f32, s: &Spring) -> f32 {
        let push = GIVES * s.soft * speed * speed / s.len.powf(STIFFENS);
        push / (1.0 + push)
    }

    /// About how far, in cm, the ends of its springs move.
    fn moves(&self, mesh: &Mesh) -> f32 {
        let way = |s: &Spring| 0.5 * Wind::gives(self.over_land() * Wind::stronger_at(s.at.y), s) * s.len;
        mesh.springs.iter().map(way).fold(0.0, f32::max)
    }

    /// The mesh of a thing on its way from one time to another.
    fn bends(&self, thing: &Bending, times: [f32; 2]) -> Mesh {
        let Bending { shape, xf, who } = thing;
        let (mesh, back) = (&shape.mesh, xf[0].inverse());
        let sides = [self.dir, self.dir.cross(V3::Y)].map(|d| back.vector(d).norm());
        let mut felt: Vec<[f32; 2]> = Vec::with_capacity(mesh.springs.len());
        let mut bent = mesh.bent(|k, s| {
            let gusts = match s.on {
                Some(i) if s.len < SMALL => felt[i as usize],
                _ => {
                    let at = xf[0].point(s.at);
                    times.map(|t| self.gust(at, t) * Wind::stronger_at(at.y - xf[0].o.y))
                }
            };
            felt.push(gusts);
            [0, 1].map(|end| turn(s, who.wrapping_add(k as u32), Wind::gives(gusts[end], s), sides, times[end]))
        });
        bent.curve(xf.map(|xf| back.vector(lean_of(&xf))));
        bent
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
            whole: em_geo::tree::WHOLE,
            stout: 1.0,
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
        let thing = Bending { shape: Arc::new(Shape::new(tree.clone())), xf: [xf; 2], who: 0 };
        let at = |speed: f32, t: f32| Wind { dir: V3::X, speed: Some(speed) }.bends(&thing, [t, t + 1.0 / 48.0]);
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
    fn a_stem_that_is_only_turned_keeps_its_shape() {
        let turned = Xf::translate(v3(3.0, 0.0, 9.0)) * Xf::rotate(v3(1.0, 0.0, 0.4).norm(), 0.5) * Xf::rotate(V3::Y, 1.1);
        assert!(lean_of(&turned).len() < 1e-6);
        let pushed = Xf { y: v3(0.2, 0.98, 0.0), ..Xf::rotate(V3::Y, 1.1) };
        assert!((lean_of(&pushed) - v3(0.2, 0.0, 0.0)).len() < 1e-6);
    }

    #[test]
    fn all_of_a_tree_hangs_together() {
        let tree = beech();
        let thing = Bending { shape: Arc::new(Shape::new(tree.clone())), xf: [Xf::ID; 2], who: 0 };
        let bent = Wind { dir: V3::Z, speed: Some(3.0) }.bends(&thing, [2.0; 2]);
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
