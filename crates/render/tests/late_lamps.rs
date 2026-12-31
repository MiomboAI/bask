//! Lamps of all kinds while their light is under way: in water, out of focus, behind thin
//! glass, or none that is said to be one; and what they look like when they are out.

mod common;
#[path = "common/flight.rs"]
mod flight;

use common::{item, material};
use em_base::{v3, V3};
use em_geo::shapes;
use em_render::late::{first_light, LIGHT};
use em_render::{render, Moment, Settings, ShotCache};
use em_scene::*;
use flight::*;
use std::sync::Arc;

fn paper() -> Arc<Material> {
    material(&[(Slot::Spec, 0.0), (Slot::Through, 1.0)], |_| {})
}

/// Light with an edge, which no filter may touch.
fn edged(m: &Moment) -> Vec<V3> {
    let n = m[3].len();
    (0..n).map(|i| m[3..].iter().fold(V3::ZERO, |s, l| s + l[i])).collect()
}

/// The mean of squares of `side` pixels.
fn blocks(px: &[V3], w: usize, side: usize) -> Vec<V3> {
    let (across, down) = (w / side, px.len() / w / side);
    let mut out = vec![V3::ZERO; across * down];
    for (i, c) in px.iter().enumerate().filter(|(i, _)| i / w / side < down && i % w / side < across) {
        out[i / w / side * across + i % w / side] += *c / (side * side) as f32;
    }
    out
}

/// Lamp and floor are both under water: all of the way down from the lamp takes as long
/// as water makes it.
#[test]
fn under_water_light_is_slow_from_the_lamp_on() {
    const SIDE: usize = 96;
    let (lamp, deep, eye, r) = (20.0f32, 30.0f32, 60.0f32, 0.4f32);
    let (light, ball) = bulb(v3(0.0, lamp, 0.0), r);
    let water = at(shapes::rounded_box(v3(300.0, deep + 5.0, 300.0), 0.0, 1), v3(0.0, -5.0, 0.0));
    let scene = Scene {
        items: vec![item(shapes::plane(280.0, 280.0), matte([0.5; 3]), 1), item(water, clear(1.333), 2), ball],
        lights: vec![light],
        camera: Camera { focal: 24.0, ..camera(v3(0.0, eye, 0.0), V3::ZERO, V3::Z) },
        ..Scene::default()
    };
    let g = steps(3.0, 0.01, 200);
    let lit = when(&shoot(&scene, &set(SIDE, SIDE, 64), &g), &g, 0.5, whole);
    let slows = 1.351;
    for x in (50..92).step_by(3) {
        // Down through the water as Snell has it.
        let t = (x as f32 + 0.5 - SIDE as f32 / 2.0) * 2.0 * 18.0 / 24.0 / SIDE as f32;
        let sin = t / t.hypot(1.0) / 1.333;
        let tan = sin / (1.0 - sin * sin).sqrt();
        let to = (eye - deep) * t + deep * tan;
        let want = ((eye - deep) * t.hypot(1.0) + slows * (deep * tan.hypot(1.0) + to.hypot(lamp) - r)) / LIGHT;
        let got = lit[SIDE / 2 * SIDE + x].expect("light comes everywhere");
        assert!((got - want).abs() < 0.03, "{to:.1} cm from the foot of the lamp: light after {got:.3} ns, not {want:.3}");
    }
}

/// What glass gathers of the sun has been there before any lamp went on.
#[test]
fn sunlight_through_glass_has_always_been_there() {
    let (w, h) = (96, 64);
    let (mut light, lamp) = bulb(v3(25.0, 20.0, 0.0), 0.5);
    light.emit = V3::splat(500.0);
    let ball = item(at(shapes::sphere(4.0, 96), v3(0.0, 4.2, 0.0)), clear(1.5), 2);
    let floor = item(shapes::plane(60.0, 60.0), matte([0.5; 3]), 1);
    let env = Env::Sky(Sky { sun: v3(0.6, 0.7, -0.3).norm(), ..Sky::default() });
    let camera = Camera { focal: 50.0, ..camera(v3(0.0, 45.0, 60.0), v3(-3.0, 0.0, 0.0), V3::Y) };
    let scene = Scene { items: vec![floor.clone(), ball.clone(), lamp], lights: vec![light], camera: camera.clone(), env: env.clone(), ..Scene::default() };
    let g = steps(first_light(&scene).unwrap() - 0.5, 10.0, 2);
    let l = shoot(&scene, &set(w, h, 64), &g);
    let mut came = l.begin();
    l.go_to(0, &mut came);
    let before = blocks(&whole(&came.moment(false)), w, 4);
    let unlit = Scene { items: vec![floor, ball], camera, env, ..Scene::default() };
    let usual = blocks(&render(&unlit, &mut ShotCache::default(), &Settings { seed: 9, ..set(w, h, 64) }).beauty(), w, 4);
    let brightest = |v: &[V3]| v.iter().map(|c| c.luma()).fold(0.0, f32::max);
    println!("brightest {} before the lamp goes on, {} without any", brightest(&before), brightest(&usual));
    for (i, (a, b)) in before.iter().zip(&usual).enumerate() {
        assert!((a.luma() / b.luma() - 1.0).abs() < 0.12, "square {i}: {a:?} before the lamp goes on, {b:?} without any");
    }
}

/// A lamp far out of focus is a disc, that is there as in any other picture, but only once
/// its light is.
#[test]
fn lamps_out_of_focus_go_on_when_their_light_comes() {
    let (w, h) = (96, 64);
    let (away, r) = (210.0, 1.5);
    let (light, lamp) = bulb(v3(12.0, 0.0, -away), r);
    let camera = Camera { focal: 85.0, fstop: 1.4, focus: [60.0; 2], ..camera(V3::ZERO, -V3::Z, V3::Y) };
    let wall = item(at(shapes::rounded_box(v3(300.0, 300.0, 1.0), 0.0, 1), v3(0.0, -150.0, -away - 60.0)), matte([0.3; 3]), 1);
    let scene = Scene { items: vec![wall, lamp], lights: vec![light], camera, ..Scene::default() };
    let g = steps(first_light(&scene).unwrap() - 0.05, 0.005, 40);
    let l = shoot(&scene, &set(w, h, 16), &g);
    let usual = render(&scene, &mut ShotCache::default(), &set(w, h, 16));
    let sum = |v: &[V3]| v.iter().fold(0.0, |s, c| s + c.luma());
    let disc: f32 = usual.overlay.iter().map(|o| o.light.luma()).sum();
    let mut came = l.begin();
    let all = sum(&whole(&came.standing()));
    println!("{all} in all, {} in the usual picture, {disc} of that in the disc", sum(&usual.beauty()));
    assert!(disc > 0.5 * all, "the disc is most of the picture");
    assert!((all / sum(&usual.beauty()) - 1.0).abs() < 0.01);
    let far = v3(12.0, 0.0, -away).len();
    let mut half = None;
    for k in 0..g.ends.len() {
        l.go_to(k, &mut came);
        let now = sum(&whole(&came.moment(false)));
        assert!(now == 0.0 || g.ends[k] > (far - r) / LIGHT - 0.01, "light after {} ns", g.ends[k]);
        // By then half of what one sees of a ball has sent its light.
        half = half.or((now > 0.5 * disc).then_some(g.ends[k]));
    }
    let want = (far - r * 0.5f32.sqrt()) / LIGHT;
    let got = half.expect("the lamp goes on");
    assert!((got - want).abs() < 0.01, "{got} ns, not {want}");
}

/// What glows throws light with an edge like a lamp, and hardly any of it is found by
/// chance.
#[test]
fn what_glows_throws_an_edge_like_a_lamp() {
    const SIDE: usize = 96;
    let (up, eye, r) = (40.0f32, 60.0f32, 2.0f32);
    let glowing = material(&[(Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0), (Slot::EmitR, 900.0), (Slot::EmitG, 900.0), (Slot::EmitB, 900.0)], |_| {});
    let scene = Scene {
        items: vec![item(shapes::plane(300.0, 300.0), paper(), 1), item(at(shapes::sphere(r, 48), v3(0.0, up, 0.0)), glowing, 2)],
        camera: Camera { focal: 24.0, ..camera(v3(0.0, -eye, 0.0), V3::ZERO, V3::Z) },
        ..Scene::default()
    };
    let g = steps((up - r + eye) / LIGHT - 0.1, 0.01, 200);
    let l = shoot(&scene, &set(SIDE, SIDE, 64), &g);
    let all = l.begin().standing();
    let sum = |v: Vec<V3>| v.iter().fold(0.0, |s, c| s + c.luma());
    let share = sum(edged(&all)) / sum(whole(&all));
    assert!(share > 0.99, "only {share} of the light has an edge");
    let lit = when(&l, &g, 0.5, edged);
    for x in (4..SIDE).step_by(6) {
        let i = SIDE / 2 * SIDE + x;
        let to = l.standing.place(i).x.hypot(l.standing.place(i).z);
        // One ball covers itself half up: what comes first is from its near side.
        let (near, mid) = ((up.hypot(to) - r + eye.hypot(to)) / LIGHT, (up.hypot(to) + eye.hypot(to)) / LIGHT);
        let got = lit[i].expect("light comes everywhere");
        assert!((near - 0.02..mid + 0.02).contains(&got), "{to:.1} cm: {got:.3} ns, not from {near:.3} to {mid:.3}");
    }
}

/// Light that nobody could ask for, as it is thrown back in the thin glass around a lamp,
/// is found by few paths. It would be white dots, and so it is no light with an edge.
#[test]
fn what_is_found_by_chance_has_no_edge() {
    const SIDE: usize = 64;
    // Not in the middle, or all that the glass throws back would end on the lamp.
    let (light, lamp) = bulb(v3(0.0, 36.0, 0.0), 1.0);
    let glass = material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| m.thin = true);
    let scene = Scene {
        items: vec![item(shapes::plane(300.0, 300.0), matte([0.5; 3]), 1), item(at(shapes::sphere(8.0, 64), v3(0.0, 32.0, 0.0)), glass, 2), lamp],
        lights: vec![light],
        camera: Camera { focal: 35.0, ..camera(v3(0.0, 40.0, 60.0), v3(0.0, 0.0, 0.0), V3::Y) },
        ..Scene::default()
    };
    let l = shoot(&scene, &set(SIDE, SIDE, 128), &gate(&scene, 0.5, 20));
    let all = l.begin().standing();
    let light = edged(&all);
    let mut dots = 0;
    for (y, x) in (40..SIDE - 1).flat_map(|y| (1..SIDE - 1).map(move |x| (y, x))) {
        let mut near: Vec<f32> = (0..9).filter(|k| *k != 4).map(|k| light[(y + k / 3 - 1) * SIDE + x + k % 3 - 1].luma()).collect();
        near.sort_by(f32::total_cmp);
        dots += (light[y * SIDE + x].luma() > 1.25 * near[4]) as usize;
    }
    let sum = |v: Vec<V3>| v.iter().fold(0.0, |s, c| s + c.luma());
    println!("{dots} dots; {} of the light has an edge", sum(edged(&all)) / sum(whole(&all)));
    assert!(dots == 0, "{dots} pixels stand out of the light with an edge");
}

/// A lamp that is out is no hole in the picture: it is made of something, and that is lit
/// by what light there is.
#[test]
fn a_lamp_that_is_out_shows_what_it_is_made_of() {
    let (light, lamp) = bulb(v3(0.0, 0.0, 0.0), 5.0);
    let scene = Scene {
        items: vec![Item { materials: vec![matte([0.5; 3])], ..lamp }],
        lights: vec![light],
        env: Env::Uniform(V3::splat(3.0)),
        camera: camera(v3(0.0, 0.0, 20.0), V3::ZERO, V3::Y),
        ..Scene::default()
    };
    let plain = Scene { items: vec![Item { light: None, ..scene.items[0].clone() }], lights: vec![], ..scene.clone() };
    let want = blocks(&render(&plain, &mut ShotCache::default(), &set(32, 32, 256)).beauty(), 32, 4)[27].luma();
    let l = shoot(&scene, &set(32, 32, 256), &gate(&scene, 1.0, 9));
    let mut came = l.begin();
    l.go_to(8, &mut came);
    // The mean of a square in the middle of it.
    let [on, off] = [false, true].map(|off| blocks(&whole(&came.moment(off)), 32, 4)[27].luma());
    println!("{on} where it is on, {off} where it is out, {want} on a ball of the same that is no lamp");
    assert!((on - off - 5000.0).abs() < 5.0, "{on} and {off}");
    assert!((off / want - 1.0).abs() < 0.02, "{off} where a lamp is out, not {want}");
}

/// How long light is under way on average that `scene` shows, ns.
fn mean_way(scene: &Scene, set: &Settings, g: &em_render::late::Gate) -> (f32, f32) {
    let l = shoot(scene, set, g);
    let mut came = l.begin();
    let sum = |m: &Moment| whole(m).iter().map(|c| c.luma() as f64).sum::<f64>();
    let (all, mut before, mut mean) = (sum(&came.standing()), 0.0, 0.0);
    for (k, end) in g.ends.iter().enumerate() {
        l.go_to(k, &mut came);
        let now = sum(&came.moment(false));
        mean += (now - std::mem::replace(&mut before, now)) * *end as f64;
    }
    assert!(before > 0.999 * all, "{} of the light has come by the end", before / all);
    ((mean / before) as f32, (all / (set.w * set.h) as f64) as f32)
}

/// A cloudy ball in even light from all sides. However often it throws light about, light
/// is inside for as long on average as it takes to go four thirds of the radius, and just
/// so much shorter is its way outside: all in all it comes as if no ball were there.
/// (Mean chords, as Dirac and Blanco and Fournier have them.)
#[test]
fn a_cloudy_ball_keeps_light_for_four_thirds_of_its_radius() {
    let (r, far, eye) = (20.0f32, 800.0f32, 500.0f32);
    let shell = material(&[(Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0), (Slot::Spec, 0.0), (Slot::EmitR, 10.0), (Slot::EmitG, 10.0), (Slot::EmitB, 10.0)], |_| {});
    let cloudy = |per_cm: f32| {
        material(&[(Slot::Rough, 0.0), (Slot::Clear, 1.0)], |m| {
            m.ior = 1.0;
            m.interior = Some(Medium { scatter: V3::splat(per_cm), absorb: V3::ZERO, g: 0.0 });
        })
    };
    let mut inside = shapes::sphere(far, 96);
    // It shines inwards.
    inside.tri.iter_mut().for_each(|t| t.swap(1, 2));
    inside.n.iter_mut().for_each(|n| *n = -*n);
    let of = |ball: Option<Arc<Material>>| {
        let mut items = vec![item(inside.clone(), shell.clone(), 1)];
        items.extend(ball.map(|m| item(shapes::sphere(r, 96), m, 2)));
        // A square that the ball fills from side to side.
        let camera = Camera { focal: 18.0 * eye / r, ..camera(v3(0.0, 0.0, eye), V3::ZERO, V3::Y) };
        let scene = Scene { items, camera, ..Scene::default() };
        mean_way(&scene, &set(32, 32, 64), &steps(40.0, 0.1, 300))
    };
    let (straight, bright) = of(None);
    println!("{straight} ns and {bright} without a ball; {} ns are four thirds of it", 4.0 / 3.0 * r / LIGHT);
    assert!((straight - (far + eye) / LIGHT).abs() < 0.06);
    for per_cm in [0.02, 0.1] {
        let (way, now) = of(Some(cloudy(per_cm)));
        println!("thrown about every {} cm: {way} ns, {now}", 1.0 / per_cm);
        assert!((now / bright - 1.0).abs() < 0.02);
        assert!((way - straight).abs() < 0.04, "{} ns later than without a ball", way - straight);
    }
}

/// Light goes about in wax before it leaves it. The further it goes from one grain to the
/// next, the longer it takes, in proportion.
#[test]
fn light_takes_its_time_in_wax() {
    let of = |radius: f32| {
        let wax = material(&[(Slot::ColorR, 0.8), (Slot::ColorG, 0.8), (Slot::ColorB, 0.8), (Slot::Spec, 0.0), (Slot::Rough, 1.0), (Slot::Sss, (radius > 0.0) as u32 as f32)], |m| m.sss_radius = V3::splat(radius));
        let (light, lamp) = bulb(v3(40.0, 200.0, 0.0), 2.0);
        let scene = Scene {
            items: vec![item(at(shapes::rounded_box(v3(400.0, 100.0, 400.0), 0.0, 1), v3(0.0, -100.0, 0.0)), wax, 1), lamp],
            lights: vec![light],
            camera: Camera { focal: 200.0, ..camera(v3(0.0, 200.0, 0.0), V3::ZERO, V3::Z) },
            ..Scene::default()
        };
        mean_way(&scene, &set(24, 24, 256), &steps(13.0, 0.02, 4000)).0
    };
    let [none, one, two] = [0.0, 0.5, 1.0].map(of);
    let [one, two] = [one - none, two - none];
    println!("{none} ns off what lets no light in; {one} and {two} ns longer in wax");
    // It meets at least one grain, and the way there and back is as long as from one to the next.
    assert!(one > 0.5 / LIGHT, "{one} ns");
    assert!((two / one - 2.0).abs() < 0.1, "{one} and {two} ns");
}
