//! Light under way: it arrives when geometry says it does, and when all of it has
//! come there is the picture that there would be anyway.

mod common;

use common::{item, material};
use em_base::{par, v3, Xf, V3};
use em_geo::{shapes, Mesh};
use em_render::late::{first_light, Gate, Kind, LIGHT};
use em_render::{late, render, Late, Moment, Settings, ShotCache};
use em_scene::*;
use std::sync::Arc;

/// Air that has nothing in it.
const CLEAR: Haze = Haze {
    scatter: V3::ZERO,
    absorb: V3::ZERO,
    g: 0.6,
    round: 0.0,
    through: 0.0,
    base: 0.0,
    half_height: f32::INFINITY,
    wisps: 0.0,
    drift: V3::ZERO,
};

fn at(mut m: Mesh, p: V3) -> Mesh {
    m.transform(&Xf::translate(p));
    m
}

fn matte(c: [f32; 3]) -> Arc<Material> {
    material(&[(Slot::ColorR, c[0]), (Slot::ColorG, c[1]), (Slot::ColorB, c[2]), (Slot::Spec, 0.0), (Slot::Rough, 1.0)], |_| {})
}

fn clear(ior: f32) -> Arc<Material> {
    material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
        m.ior = ior;
        m.interior = Some(Medium::VACUUM);
    })
}

/// A ball that shines, and the item that shows it.
fn bulb(c: V3, r: f32) -> (Light, Item) {
    (Light::new(LightShape::Sphere { c, r }, V3::splat(5000.0)), Item { light: Some(0), ..item(at(shapes::sphere(r, 48), c), matte([0.5; 3]), 900) })
}

fn camera(from: V3, to: V3, up: V3) -> Camera {
    Camera { xf: [Xf::look_at(from, to, up); 2], fstop: 64.0, focus: [(to - from).len(); 2], ..Camera::default() }
}

/// Everything of a moment, by pixels.
fn whole(m: &Moment) -> Vec<V3> {
    let n = m[Kind::Apart as usize].len();
    (0..n).map(|i| m.iter().filter_map(|l| l.get(i)).fold(V3::ZERO, |s, l| s + *l)).collect()
}

/// A room of 2 m with a coloured wall, a glass ball, a mirror and a glazed ball in
/// it, and `more`.
fn room(more: Option<Haze>) -> Scene {
    let wall = |c: [f32; 3], turn: Xf| {
        let mut m = shapes::plane(200.0, 200.0);
        m.transform(&turn);
        item(m, matte(c), 0)
    };
    let facing = |n: V3, p: V3| {
        let (x, z) = n.basis();
        Xf { x, y: n, z: z * x.cross(n).dot(z).signum(), o: p }
    };
    let (light, lamp) = bulb(v3(10.0, 60.0, 0.0), 4.0);
    let glazed = material(&[(Slot::ColorR, 0.6), (Slot::ColorG, 0.6), (Slot::ColorB, 0.2), (Slot::Rough, 0.15)], |_| {});
    let mirror = material(&[(Slot::Rough, 0.0), (Slot::Metal, 1.0), (Slot::ColorR, 0.9), (Slot::ColorG, 0.9), (Slot::ColorB, 0.9)], |_| {});
    let mut items = vec![
        wall([0.7, 0.7, 0.7], facing(V3::Y, v3(0.0, -100.0, 0.0))),
        wall([0.7, 0.7, 0.7], facing(-V3::Y, v3(0.0, 100.0, 0.0))),
        wall([0.7, 0.1, 0.05], facing(V3::X, v3(-100.0, 0.0, 0.0))),
        wall([0.7, 0.7, 0.7], facing(-V3::X, v3(100.0, 0.0, 0.0))),
        wall([0.7, 0.7, 0.7], facing(V3::Z, v3(0.0, 0.0, -100.0))),
        wall([0.7, 0.7, 0.7], facing(-V3::Z, v3(0.0, 0.0, 100.0))),
        item(at(shapes::sphere(22.0, 64), v3(30.0, -78.0, 10.0)), clear(1.5), 0),
        item(at(shapes::sphere(18.0, 64), v3(-35.0, -82.0, 0.0)), glazed, 0),
        item(at(shapes::rounded_box(v3(25.0, 30.0, 1.0), 0.0, 1), v3(20.0, 10.0, -97.0)), mirror, 0),
        lamp,
    ];
    items.iter_mut().enumerate().for_each(|(i, it)| it.id = i as u64 + 1);
    let camera = camera(v3(-20.0, 10.0, 95.0), v3(0.0, -20.0, 0.0), V3::Y);
    Scene { items, lights: vec![light], camera, haze: more, ..Scene::default() }
}

fn set(w: usize, h: usize, spp: u32) -> Settings {
    Settings { w, h, spp, bounces: 64, seed: 3, exact: true, ..Settings::default() }
}

/// So many moments, one `step` after another, from the first light on.
fn gate(scene: &Scene, step: f32, n: usize) -> Gate {
    let first = first_light(scene);
    Gate { ends: (0..n).map(|k| first + k as f32 * step).collect(), open: 0.0, to_the_last: true }
}

fn shoot(scene: &Scene, set: &Settings, gate: &Gate) -> Late {
    late(scene, &mut ShotCache::default(), set, gate)
}

/// The picture is the same to the last bit whether or not somebody asks how old
/// its light is, as long as paths may end by the same chance.
#[test]
fn to_ask_changes_nothing() {
    let (scene, set) = (room(None), set(48, 32, 8));
    let usual = render(&scene, &mut ShotCache::default(), &set).beauty();
    let asked = shoot(&scene, &set, &Gate { ends: vec![0.0], open: 0.0, to_the_last: true }).standing.beauty();
    assert!(usual == asked);
}

/// When all light has come, there is as much of it everywhere as in a picture of
/// the same room for which nobody asked when, glass and mirror included.
#[test]
fn all_light_together_is_the_picture() {
    const BLOCK: usize = 16;
    let (w, h) = (96, 64);
    for haze in [None, Some(Haze { scatter: V3::splat(4e-4), ..CLEAR })] {
        let scene = room(haze);
        let l = shoot(&scene, &set(w, h, 256), &gate(&scene, 1.0, 60));
        let mut came = l.begin();
        l.go_to(59, &mut came);
        let (all, last) = (whole(&came.standing()), whole(&came.moment(false)));
        // Every piece is in some step: the same paths have made both.
        for (i, (a, b)) in all.iter().zip(l.standing.beauty()).enumerate() {
            assert!((*a - b).map(f32::abs).max_comp() <= 2e-3 * b.max_comp() + 1e-6, "pixel {i}: {a:?} in steps, {b:?} at once");
        }
        let other = render(&scene, &mut ShotCache::default(), &Settings { seed: 77, ..set(w, h, 256) }).beauty();
        let blocks = |px: &[V3]| {
            let mut out = vec![V3::ZERO; (w / BLOCK) * (h / BLOCK)];
            // A lamp in the picture would drown all else.
            px.iter().enumerate().for_each(|(i, c)| out[i / w / BLOCK * (w / BLOCK) + i % w / BLOCK] += c.map(|v| v.min(100.0)));
            out
        };
        let (a, b, late) = (blocks(&all), blocks(&other), blocks(&last));
        let sum = |v: &[V3]| v.iter().fold(V3::ZERO, |s, c| s + *c);
        let off = sum(&a) / sum(&b) - V3::ONE;
        println!("all blocks differ by {off:?}, after 60 ns there is {:?} of the light", sum(&late) / sum(&a));
        assert!(off.map(f32::abs).max_comp() < 0.01, "{off:?}");
        for (k, (a, b)) in a.iter().zip(&b).enumerate() {
            assert!((*a - *b).map(f32::abs).max_comp() < 0.05 * b.max_comp(), "block {k}: {a:?} in steps, {b:?} at once");
        }
        assert!((sum(&last) / sum(&all) - V3::ONE).map(f32::abs).max_comp() < 0.02, "after 60 ns next to nothing is still to come");
    }
}

/// How long light is under way from a small lamp above a floor to an eye below
/// it, by way of the spot `x` of the floor, over which there may be a slab.
fn under_way(lamp: f32, eye: f32, x: f32, slab: Option<(f32, f32, f32)>) -> f32 {
    let down = match slab {
        None => lamp.hypot(x),
        Some((thick, index, slows)) => {
            // The place where it goes in, by halves: angles as Snell has them.
            let (mut lo, mut hi) = (0.0f32, x);
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                let sin = |across: f32, deep: f32| across / across.hypot(deep);
                if sin(mid, lamp - thick) < index * sin(x - mid, thick) { lo = mid } else { hi = mid }
            }
            lo.hypot(lamp - thick) + slows * (x - lo).hypot(thick)
        }
    };
    (down + eye.hypot(x)) / LIGHT
}

/// The edge of the light that a small lamp throws on a floor is where geometry has
/// it, at every moment, and in half of the picture behind a slab of water, where it
/// lags.
#[test]
fn the_edge_stands_where_light_can_be() {
    const SIDE: usize = 128;
    const THICK: f32 = 12.0;
    let (lamp, eye, r) = (40.0, 60.0, 0.4);
    let (light, ball) = bulb(v3(0.0, lamp, 0.0), r);
    let paper = material(&[(Slot::Spec, 0.0), (Slot::Through, 1.0)], |_| {});
    let water = clear(1.333);
    // Pulses are slower in it than its index says.
    let slows = 1.351;
    let slab = at(shapes::rounded_box(v3(120.0, THICK, 120.0), 0.0, 1), v3(60.0, 0.01, 0.0));
    let scene = Scene {
        items: vec![item(shapes::plane(400.0, 400.0), paper, 1), item(slab, water, 2), ball],
        lights: vec![light],
        camera: Camera { focal: 24.0, ..camera(v3(0.0, -eye, 0.0), V3::ZERO, V3::Z) },
        ..Scene::default()
    };
    // What the lens looks at in a pixel, cm to the side.
    let size = 60.0 * 36.0 / 24.0 / SIDE as f32;
    const STEP: f32 = 0.01;
    let first = under_way(lamp, eye, 0.0, None) - 0.1;
    let g = Gate { ends: (0..140).map(|k| first + k as f32 * STEP).collect(), open: 0.0, to_the_last: true };
    let l = shoot(&scene, &set(SIDE, SIDE, 64), &g);
    let mut came = l.begin();
    let all: Vec<f32> = whole(&came.standing()).iter().map(|c| c.luma()).collect();
    let mut lit = vec![None; SIDE * SIDE];
    for k in 0..g.ends.len() {
        l.go_to(k, &mut came);
        for (i, c) in whole(&came.moment(false)).iter().enumerate() {
            if lit[i].is_none() && c.luma() > 0.5 * all[i] {
                lit[i] = Some(g.ends[k]);
            }
        }
    }
    let (mut worst, mut count) = ([0.0f32; 2], [0; 2]);
    let row = SIDE / 2;
    for x in (0..SIDE).filter(|x| (8..56).contains(x) || (72..120).contains(x)) {
        let off = (x as f32 + 0.5 - SIDE as f32 / 2.0) * size;
        let to = l.standing.place(row * SIDE + x).x;
        assert!((to.abs() - off.abs()).abs() < size, "{to} and {off} cm");
        let wet = to > 0.0;
        let want = under_way(lamp, eye, off.hypot(0.5 * size), wet.then_some((THICK, 1.333, slows))) - r / LIGHT;
        let got = lit[row * SIDE + x].unwrap_or_else(|| panic!("no light at {to} cm"));
        let e = got - want;
        // A step, and what the way changes by across a pixel and the lamp.
        assert!((-0.02..0.035).contains(&e), "{to:.1} cm, slab {wet}: light after {got:.3} ns, not {want:.3}");
        worst[wet as usize] = worst[wet as usize].max(e.abs());
        count[wet as usize] += 1;
    }
    println!("off by at most {worst:?} ns, in the open and behind water; {count:?} places");
    assert!(count.iter().all(|n| *n == 48));
    let lag = under_way(lamp, eye, 20.0, Some((THICK, 1.333, slows))) - under_way(lamp, eye, 20.0, None);
    assert!(lag > 0.1, "water holds light up by {lag} ns, which is more than the errors above");
}

/// In a mirror the lamp goes on later, by as much as the way over the mirror is
/// longer.
#[test]
fn in_a_mirror_the_lamp_goes_on_later() {
    let lamp = v3(-10.0, 0.0, -100.0);
    let (light, ball) = bulb(lamp, 3.0);
    let mirror = material(&[(Slot::Rough, 0.0), (Slot::Metal, 1.0)], |_| {});
    let glass = at(shapes::rounded_box(v3(1.0, 60.0, 180.0), 0.0, 1), v3(30.5, -30.0, -100.0));
    let scene = Scene {
        items: vec![item(glass, mirror, 1), ball],
        lights: vec![light],
        camera: Camera { focal: 20.0, ..camera(V3::ZERO, v3(0.0, 0.0, -100.0), V3::Y) },
        ..Scene::default()
    };
    const STEP: f32 = 0.01;
    let g = gate(&scene, STEP, 300);
    let l = shoot(&scene, &set(160, 90, 16), &g);
    // Behind the mirror, which stands at 30.
    let image = v3(60.0 - lamp.x, lamp.y, lamp.z);
    let mut came = l.begin();
    let mut on = [None; 2];
    for k in 0..g.ends.len() {
        l.go_to(k, &mut came);
        let now = whole(&came.moment(false));
        // The lamp itself, and the mirror where the lamp is in it.
        for (on, item) in on.iter_mut().zip([1, 0]) {
            if on.is_none() && now.iter().zip(&l.standing.item).any(|(c, i)| *i == item && c.x > 100.0) {
                *on = Some(g.ends[k]);
            }
        }
    }
    let [lens, by_mirror] = on.map(|t| t.expect("both lamps go on"));
    let longer = (image.len() - lamp.len()) / LIGHT;
    println!("{lens:.3} ns, and {by_mirror:.3} in the mirror; {longer:.3} longer");
    assert!((lens - (lamp.len() - 3.0) / LIGHT).abs() <= 1.5 * STEP);
    assert!((by_mirror - lens - longer).abs() <= 1.5 * STEP, "{} instead of {longer}", by_mirror - lens);
}

/// Lamps that go on and lamps that go out are together lamps that burn, at every
/// moment, and no picture depends on how many threads there were or which
/// moment somebody began with.
#[test]
fn on_and_off_are_all_there_is() {
    let scene = room(Some(Haze { scatter: V3::splat(4e-4), ..CLEAR }));
    let (set, gate) = (set(48, 32, 16), Gate { open: 0.4, ..gate(&scene, 1.5, 20) });
    let l = shoot(&scene, &set, &gate);
    let mut came = l.begin();
    let all = whole(&came.standing());
    let mut moments = vec![];
    for k in 0..20 {
        l.go_to(k, &mut came);
        let [on, off] = [false, true].map(|off| whole(&came.moment(off)));
        for ((a, b), c) in on.iter().zip(&off).zip(&all) {
            assert!((*a + *b - *c).map(f32::abs).max_comp() <= 1e-6 * c.max_comp(), "{a:?} and {b:?} are not {c:?}");
        }
        moments.push([on, off]);
    }
    let lit = |k: usize| moments[k][0].iter().map(|c| c.map(|v| v.min(50.0)).luma()).sum::<f32>();
    assert!(lit(0) < 0.5 * lit(3) && lit(3) < lit(8) && lit(8) < lit(19));
    let threads = par::threads();
    par::set_threads(1);
    let again = shoot(&scene, &set, &gate);
    par::set_threads(threads);
    let mut late = again.begin();
    for k in [7, 19] {
        again.go_to(k, &mut late);
        assert!([false, true].map(|off| whole(&late.moment(off))) == moments[k], "moment {k}");
    }
}
