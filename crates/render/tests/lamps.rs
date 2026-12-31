//! The disc of a lamp out of focus is as clean where something cuts it or where it
//! is smeared as anywhere else.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Settings, ShotCache};
use em_scene::*;

const SIDE: usize = 96;

/// Light in the rows of a picture with one small lamp whose disc is 74 pixels wide.
/// During the exposure the camera turns until the lamp is `panned` pixels further
/// left. Some of it is behind a board, if there is one, so many cm from the lens,
/// which has its edge at the first or the last number of cm as the shutter opens or
/// closes.
fn disc(panned: f32, board: Option<(f32, [f32; 2])>) -> Vec<f32> {
    let lamp = v3(0.0, 0.0, -100.0);
    let bulb = Item { light: Some(0), xf: [Xf::translate(lamp); 2], ..item(shapes::sphere(0.05, 16), Default::default(), 1) };
    let mut items = vec![bulb];
    if let Some((far, edges)) = board {
        let black = material(&[(Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0), (Slot::Spec, 0.0)], |_| {});
        let xf = edges.map(|x| Xf::translate(v3(x + 10.0, -20.0, -far)));
        items.push(Item { xf, ..item(shapes::rounded_box(v3(20.0, 40.0, 0.01), 0.0, 0), black, 2) });
    }
    let mut camera = Camera { focal: 85.0, sensor: 5.0, fstop: 1.4, focus: [400.0; 2], blades: 0, flaws: 0.0, ..Camera::default() };
    let turn = panned * 2.0 / SIDE as f32 * camera.half_width();
    camera.xf = [Xf::ID, Xf::look_at(V3::ZERO, v3(turn, 0.0, -1.0), V3::Y)];
    let scene = Scene { items, lights: vec![Light::new(LightShape::Sphere { c: lamp, r: 0.05 }, V3::splat(1000.0))], camera, ..Scene::default() };
    let set = Settings { w: SIDE, h: SIDE, spp: 1, bounces: 2, ..Settings::default() };
    render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.y).collect()
}

/// How far the rows of the picture `of` differ from each other along a column, at
/// most, and how far each fourth of them does on the whole, next to its light.
fn uneven(rows: std::ops::Range<usize>, of: &dyn Fn(usize, usize) -> f32, columns: std::ops::Range<usize>) -> (f32, f32) {
    let mean = |x: usize, from: usize, step: usize| {
        let all: Vec<f32> = rows.clone().skip(from).step_by(step).map(|y| of(x, y)).collect();
        all.iter().sum::<f32>() / all.len() as f32
    };
    let most = (0..SIDE).map(|x| mean(x, 0, 1)).fold(0.0, f32::max);
    let one = columns.clone().map(|x| rows.clone().map(|y| (of(x, y) - mean(x, 0, 1)).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
    let fourth = columns.map(|x| (0..4).map(|k| (mean(x, k, 4) - mean(x, 0, 1)).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
    (one / most, fourth / most)
}

#[test]
fn what_stands_before_a_lamp_cuts_its_disc_cleanly() {
    let whole = disc(0.0, None);
    // At rest, and moving by 8 pixels of the disc.
    for edges in [[0.1, 0.1], [0.0, 0.26]] {
        let cut = disc(0.0, Some((60.0, edges)));
        let left = |x: usize, y: usize| cut[y * SIDE + x] / whole[y * SIDE + x];
        let (one, fourth) = uneven(36..60, &left, 24..72);
        assert!(one < 0.07 && fourth < 0.015, "{edges:?}: {one} {fourth}");
        // It lets through all on one side and nothing on the other.
        let (a, b) = (left(26, 48), left(70, 48));
        assert!(a.min(b) < 0.01 && a.max(b) > 0.99, "{edges:?}: {a} {b}");
    }
}

/// A lit window as large as its blur looks the same whether it is a lamp or something
/// that glows and has to be found. It is there once, and the wall behind it is not.
#[test]
fn a_blurred_window_is_the_picture_of_a_window() {
    let glow = |e: f32| material(&[(Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0), (Slot::Spec, 0.0), (Slot::EmitR, e), (Slot::EmitG, e), (Slot::EmitB, e)], |_| {});
    let (wide, high, far) = (10.0, 17.0, 400.0);
    let picture = |lamp: bool, spp: u32| {
        let xf = |foot: f32, z: f32| [Xf::translate(v3(4.0, foot, z)); 2];
        let pane = Item { light: lamp.then_some(0), xf: xf(-high, -far), ..item(shapes::rounded_box(v3(2.0 * wide, 2.0 * high, 0.01), 0.0, 0), glow(if lamp { 0.0 } else { 2.0 }), 1) };
        let wall = Item { xf: xf(-450.0, -far - 9.0), ..item(shapes::rounded_box(v3(900.0, 900.0, 0.01), 0.0, 0), glow(0.5), 2) };
        let shape = LightShape::Rect { c: v3(4.0, 0.0, 0.01 - far), u: v3(wide, 0.0, 0.0), v: v3(0.0, high, 0.0) };
        let lights = if lamp { vec![Light::new(shape, V3::splat(2.0))] } else { vec![] };
        let camera = Camera { focal: 85.0, sensor: 36.0, fstop: 1.4, focus: [100.0; 2], flaws: 0.0, xf: [Xf::ID; 2], ..Camera::default() };
        let scene = Scene { items: vec![pane, wall], lights, camera, ..Scene::default() };
        render(&scene, &mut ShotCache::default(), &Settings { w: SIDE, h: SIDE, spp, bounces: 2, ..Settings::default() })
    };
    let block = |f: &em_render::Frame, i: usize| {
        let light = f.beauty();
        (0..64).map(|k| light[(i / 12 * 8 + k / 8) * SIDE + i % 12 * 8 + k % 8].y).sum::<f32>() / 64.0
    };
    let (drawn, found) = (picture(true, 32), picture(false, 256));
    for i in 0..144 {
        let (a, b) = (block(&drawn, i), block(&found, i));
        assert!((a - b).abs() < 0.03, "block {i}: {a} for {b}");
    }
}

/// From some size on a lamp is drawn as many small ones. One that grows, or that a lens goes
/// towards, does not jump there, whatever side of it is the brighter one.
#[test]
fn a_lamp_looks_the_same_in_parts() {
    let picture = |id: u32, r: f32, flaws: f32| -> Vec<f32> {
        let at = v3(0.0, 0.0, -100.0);
        let bulb = Item { light: Some(0), xf: [Xf::translate(at); 2], ..item(shapes::sphere(r, 32), Default::default(), id as _) };
        let camera = Camera { focal: 85.0, sensor: 8.0, fstop: 1.4, focus: [400.0; 2], blades: 0, flaws, xf: [Xf::ID; 2], ..Camera::default() };
        let scene = Scene { items: vec![bulb], lights: vec![Light::new(LightShape::Sphere { c: at, r }, V3::splat(10.0))], camera, ..Scene::default() };
        let light: Vec<f32> = render(&scene, &mut ShotCache::default(), &Settings { w: SIDE, h: SIDE, spp: 1, bounces: 2, ..Settings::default() }).beauty().iter().map(|p| p.y).collect();
        let all: f32 = light.iter().sum();
        light.into_iter().map(|v| v / all).collect()
    };
    // Pixels from the middle of the picture to that of the light.
    let aside = |light: &[f32]| light.iter().enumerate().fold((0.0, 0.0), |(x, y), (i, v)| (x + v * ((i % SIDE) as f32 - 47.5), y + v * ((i / SIDE) as f32 - 47.5)));
    let mut far = 0f32;
    for id in 1..5 {
        // The blur is 2.28 cm wide where the lamp is.
        let (one, many) = (picture(id, 1.70, 1.0), picture(id, 1.72, 1.0));
        let most = one.iter().fold(0.0, |a: f32, b| a.max(*b));
        let off = one.iter().zip(&many).map(|(a, b)| (a - b).abs() / most).fold(0.0, f32::max);
        let (a, b, even) = (aside(&one), aside(&many), aside(&picture(id, 1.70, 0.0)));
        assert!(off < 0.04 && (a.0 - b.0).hypot(a.1 - b.1) < 0.1, "{id}: {off}, {a:?} and {b:?}");
        far = far.max((a.0 - even.0).hypot(a.1 - even.1));
    }
    assert!(far > 0.4, "{far}");
}

/// Right behind a leaf every pixel sees a little of the lamp, and as much as the
/// pixel next to it.
#[test]
fn a_lamp_behind_an_edge_has_no_dots() {
    let whole = disc(0.0, None);
    let cut = disc(0.0, Some((99.0, [-0.03, -0.03])));
    let left = |x: usize, y: usize| cut[y * SIDE + x] / whole[y * SIDE + x];
    let shows = [30, 40, 48, 56, 66].map(|x| {
        let all: Vec<f32> = (30..66).map(|y| left(x, y)).collect();
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        (mean, (all.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / all.len() as f32).sqrt())
    });
    assert!(shows.iter().all(|(mean, noise)| *noise < 0.004 + 0.07 * mean), "{shows:?}");
    // From one side of the lens to the other more and more of it does, in the middle
    // the seventh part of its face that is not behind the edge.
    assert!(shows.windows(2).all(|w| w[0].0 < w[1].0), "{shows:?}");
    assert!((0.015..0.03).contains(&shows[0].0) && (0.13..0.16).contains(&shows[2].0) && shows[4].0 < 0.6, "{shows:?}");
}

/// Each place of the disc shows as much of the lamp as a line from there past the edge
/// leaves of its face, whether the board is close to the lamp and that changes slowly or
/// far from it and the edge is sharp.
#[test]
fn an_edge_takes_away_what_it_covers_of_a_lamp() {
    let whole = disc(0.0, None);
    // The disc of a point 100 cm away where 400 are in focus, and the lens behind it.
    let (radius, wide, lamp, focus) = (37.16, 8.5 / 1.4 / 2.0, 100.0, 400.0);
    for far in [99.0, 97.0, 94.0, 90.0, 60.0] {
        let cut = disc(0.0, Some((far, [0.0; 2])));
        let share = |x: usize| {
            let (start, at) = (-(x as f32 + 0.5 - 48.0) / radius * wide, far / lamp);
            // Lines that end beside the middle of the lamp meet the others in focus.
            let beside = at + (1.0 - at) * focus / (focus - lamp);
            let c = (-start * (1.0 - at) / beside / 0.05).clamp(-1.0, 1.0);
            0.5 + (c * (1.0 - c * c).sqrt() + c.asin()) / std::f32::consts::PI
        };
        let shows = |x: usize| (40..56).map(|y| cut[y * SIDE + x] / whole[y * SIDE + x]).collect::<Vec<f32>>();
        let wrong = |x: usize| shows(x).iter().map(|s| (s - share(x)).abs()).fold(0.0, f32::max);
        // Close to the edge of what is not close to the lamp light bends: see below.
        let bent = if far == 60.0 { 44..52 } else { 0..0 };
        let all: Vec<f32> = (16..80).filter(|x| !bent.contains(x)).map(wrong).collect();
        let (mean, most) = (all.iter().sum::<f32>() / all.len() as f32, all.iter().fold(0.0f32, |a, b| a.max(*b)));
        assert!(mean < 0.01 && most < 0.04, "{far}: {mean} {most}");
        // Of what little shows, a tenth of the lamp and less, no light is lost.
        let little: Vec<f32> = (16..80).filter(|x| (0.03..0.12).contains(&share(*x))).map(wrong).collect();
        assert!(little.iter().sum::<f32>() <= 0.02 * little.len() as f32, "{far}: {little:?}");
    }
}

/// Light bends at the edge of a twig close before the lens: from a fifth to four fifths of it is
/// as wide on the disc as Fresnel's integrals say, .74 units of them, a quarter gets to the edge
/// itself, and beside the shadow it is brighter than where there is no twig.
#[test]
fn light_bends_around_a_twig_before_a_lamp() {
    const WIDE: usize = 384;
    // An opening of 22 mm, in cm: in focus are 80, the twig is at 240 and the lamp at 1000.
    let (radius, focus, twig, lamp) = (1.1f32, 80.0f32, 240.0f32, 1000.0f32);
    let eye = v3(300.0, 150.0, -200.0);
    let picture = |board: bool| -> Vec<f32> {
        let at = eye + v3(0.0, 0.0, -lamp);
        let mut items = vec![Item { light: Some(0), xf: [Xf::translate(at); 2], ..item(shapes::sphere(0.05, 16), Default::default(), 1) }];
        if board {
            let black = material(&[(Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0), (Slot::Spec, 0.0)], |_| {});
            items.push(Item { xf: [Xf::translate(eye + v3(20.0, -20.0, -twig)); 2], ..item(shapes::rounded_box(v3(40.0, 40.0, 0.01), 0.0, 0), black, 2) });
        }
        let camera = Camera { focal: 50.0, sensor: 1.6, fstop: 50.0 / 22.0, focus: [focus; 2], blades: 0, cat_eye: 0.0, flaws: 0.0, xf: [Xf::translate(eye); 2], ..Camera::default() };
        let scene = Scene { items, lights: vec![Light::new(LightShape::Sphere { c: at, r: 0.05 }, V3::splat(1000.0))], camera, ..Scene::default() };
        let light = render(&scene, &mut ShotCache::default(), &Settings { w: WIDE, h: WIDE, spp: 1, bounces: 2, ..Settings::default() }).beauty();
        (0..WIDE).map(|x| (WIDE / 2 - 12..WIDE / 2 + 12).map(|y| light[y * WIDE + x].y).sum::<f32>()).collect()
    };
    let (cut, whole) = (picture(true), picture(false));
    let wide = whole.iter().filter(|v| **v > 0.5 * whole[WIDE / 2]).count() as f32 / 2.0;
    // The shadow is on one side or the other, as the place in focus is before the twig or behind it.
    let mut left: Vec<f32> = cut[60..WIDE - 60].iter().zip(&whole[60..]).map(|(a, b)| a / b).collect();
    if left[0] > 0.5 {
        left.reverse();
    }
    let place = |want: f32| {
        let x = left.iter().position(|v| *v > want).unwrap();
        x as f32 - (left[x] - want) / (left[x] - left[x - 1])
    };
    let unit = (5.4e-5 / 2.0 * lamp * lamp * (twig - focus) / ((lamp - focus) * (lamp - twig))).sqrt() / radius;
    let (step, edge) = ((place(0.8) - place(0.2)) / wide, left.len() as f32 / 2.0 - 0.5);
    assert!((step - 0.74 * unit).abs() < 0.1 * unit && (0.05..0.056).contains(&(0.74 * unit)), "{step} for {}", 0.74 * unit);
    assert!((place(0.25) - edge).abs() < 0.12 * unit * wide, "{} for {edge}", place(0.25));
    let most = left.iter().fold(0.0, |a: f32, b| a.max(*b));
    assert!((1.3..1.4).contains(&most), "{most}");
}

/// Where a fine screen right before a lamp lets a thirtieth of its light through, or a
/// hundredth, that goes for all of its disc: no part of it is missing because a few lines
/// met bars alone.
#[test]
fn a_lamp_behind_a_screen_has_no_holes() {
    const WIDE: usize = 768;
    let lamp = v3(0.0, 0.0, -100.0);
    let picture = |screen: Option<f32>| {
        let mut items = vec![Item { light: Some(0), xf: [Xf::translate(lamp); 2], ..item(shapes::sphere(0.5, 32), Default::default(), 1) }];
        let black = || material(&[(Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0), (Slot::Spec, 0.0)], |_| {});
        for (k, open) in (-12..=12).filter_map(|k| Some((k, screen?))) {
            let bar = shapes::rounded_box(v3(0.1 * (1.0 - open), 4.0, 0.001), 0.0, 0);
            items.push(Item { xf: [Xf::translate(v3(0.1 * k as f32, -2.0, -90.0)); 2], ..item(bar, black(), 2) });
        }
        let camera = Camera { focal: 85.0, sensor: 5.0, fstop: 1.4, focus: [400.0; 2], blades: 0, flaws: 0.0, xf: [Xf::ID; 2], ..Camera::default() };
        let scene = Scene { items, lights: vec![Light::new(LightShape::Sphere { c: lamp, r: 0.5 }, V3::splat(1000.0))], camera, ..Scene::default() };
        let set = Settings { w: WIDE, h: WIDE, spp: 1, bounces: 2, ..Settings::default() };
        let light = render(&scene, &mut ShotCache::default(), &set).beauty();
        // In blocks of sixteen pixels, as far as the disc is even.
        let middle = |k: usize| (k * 16) as f32 + 8.0 - WIDE as f32 / 2.0;
        let blocks = (0..WIDE / 16).flat_map(|j| (0..WIDE / 16).map(move |i| (i, j))).filter(|&(i, j)| middle(i).hypot(middle(j)) < 190.0);
        blocks.map(|(i, j)| (0..256).map(|k| light[(j * 16 + k / 16) * WIDE + i * 16 + k % 16].y).sum::<f32>()).collect::<Vec<f32>>()
    };
    let whole = picture(None);
    for (open, usual) in [(0.03, 0.02..0.04), (0.01, 0.005..0.013)] {
        let left: Vec<f32> = picture(Some(open)).iter().zip(&whole).map(|(a, b)| a / b).collect();
        let mean = left.iter().sum::<f32>() / left.len() as f32;
        let least = left.iter().fold(1.0f32, |a, b| a.min(*b));
        assert!(usual.contains(&mean) && least > 0.4 * mean, "{open}: {} blocks, {mean} on average, {least} at the least", left.len());
    }
}

/// A lamp whose front one sees only as the shutter opens is drawn in some rows alone,
/// whatever stands before it.
#[test]
fn a_lamp_seen_for_a_moment_behind_an_edge_is_drawn() {
    let glow = |far: f32| {
        // The camera goes past the plane of a pane that shines to one side.
        let at = v3(0.0, 0.0, -100.0);
        let shape = LightShape::Rect { c: at, u: v3(0.0, 0.0, 0.1), v: v3(0.0, 0.1, 0.0) };
        let pane = Item { light: Some(0), xf: [Xf::translate(at); 2], ..item(shapes::rounded_box(v3(0.002, 0.2, 0.2), 0.0, 0), Default::default(), 1) };
        let black = material(&[(Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0), (Slot::Spec, 0.0)], |_| {});
        let board = Item { xf: [Xf::translate(v3(20.0, -20.0, -far)); 2], ..item(shapes::rounded_box(v3(40.0, 40.0, 0.01), 0.0, 0), black, 2) };
        let from = |x: f32| Xf::look_at(v3(x, 0.0, 0.0), at, V3::Y);
        let camera = Camera { focal: 85.0, sensor: 5.0, fstop: 1.4, focus: [400.0; 2], blades: 0, flaws: 0.0, xf: [from(-1.0), from(15.0)], ..Camera::default() };
        let scene = Scene { items: vec![pane, board], lights: vec![Light::new(shape, V3::splat(1e6))], camera, ..Scene::default() };
        let set = Settings { w: SIDE, h: SIDE, spp: 1, bounces: 2, ..Settings::default() };
        render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.y).sum::<f32>()
    };
    let all: Vec<f32> = (30..100).step_by(3).map(|far| glow(far as f32)).collect();
    assert!(all.iter().all(|v| *v > 0.0), "{all:?}");
}

/// A lens that bends straight lines never shows what is far aside. Lamps there are
/// neither drawn nor cost anything: one of them had a disc 200 pictures wide.
#[test]
fn lamps_far_aside_do_not_show() {
    let at = |x: f32| {
        let lamp = v3(x, 20.0, -100.0);
        let bulb = Item { light: Some(0), xf: [Xf::translate(lamp); 2], ..item(shapes::sphere(0.05, 16), Default::default(), 1) };
        let camera = Camera { focal: 50.0, sensor: 12.0, fstop: 1.4, focus: [400.0; 2], distortion: -0.012, xf: [Xf::ID, Xf::look_at(V3::ZERO, v3(1e-4, 0.0, -1.0), V3::Y)], ..Camera::default() };
        let scene = Scene { items: vec![bulb], lights: vec![Light::new(LightShape::Sphere { c: lamp, r: 0.05 }, V3::splat(1000.0))], camera, ..Scene::default() };
        let set = Settings { w: SIDE, h: SIDE, spp: 1, bounces: 2, ..Settings::default() };
        render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.y).fold(0.0, f32::max)
    };
    assert!(at(-20.0) == 0.0 && at(-60.0) == 0.0 && at(-400.0) == 0.0 && at(9.0) == 0.0);
}

#[test]
fn a_disc_is_smeared_without_a_comb() {
    for far in [3.0, 9.0, 30.0] {
        let smear = disc(far, None);
        // Next to the rim rows differ, as the disc is round.
        let at = |x: usize, y: usize| smear[y * SIDE + x];
        let line = |k: usize| (32..64).filter(|y| y % 4 == k).map(|y| (0..SIDE).map(|x| at(x, y)).sum::<f32>()).sum::<f32>();
        let all = (0..4).map(line).sum::<f32>() / 4.0;
        assert!((0..4).all(|k| (line(k) / all - 1.0).abs() < 0.01), "{far}");
        // Down a column through the middle light changes by little from row to row.
        let x = SIDE / 2 - (far * 0.5) as usize;
        let most = (30..65).map(|y| (at(x, y + 1) - at(x, y)).abs()).fold(0.0, f32::max);
        assert!(most < 0.05 * at(x, 48), "{far}: {most} of {}", at(x, 48));
        // And along the way it comes and goes without steps.
        let bend = (1..SIDE - 1).map(|x| (at(x - 1, 48) + at(x + 1, 48) - 2.0 * at(x, 48)).abs()).fold(0.0, f32::max);
        assert!(far < 9.0 || bend < 0.12 * at(x, 48), "{far}: {bend} of {}", at(x, 48));
    }
}
