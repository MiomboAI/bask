//! Light passes windows, cut-outs, thin cloth and haze.

mod common;

use common::{item, material};
use em_base::{v3, Xf, V3};
use em_geo::shapes;
use em_render::{render, Settings, ShotCache};
use em_scene::*;
use std::sync::Arc;

const BLACK: [(Slot, f32); 4] = [(Slot::Spec, 0.0), (Slot::ColorR, 0.0), (Slot::ColorG, 0.0), (Slot::ColorB, 0.0)];

/// Light on a dark floor under a lamp and `veils`, stacked in between, seen
/// through black `lids` above the lamp. One large lamp nearby is found by
/// shadow rays and by paths about as often.
fn floor(veils: &[Arc<Material>], lids: usize, haze: Option<Haze>) -> f32 {
    let dark = material(&[(Slot::Spec, 0.0), (Slot::ColorR, 0.02), (Slot::ColorG, 0.02), (Slot::ColorB, 0.02)], |_| {});
    let c = v3(0.0, 30.0, 0.0);
    let shape = LightShape::Rect { c, u: v3(12.0, 0.0, 0.0), v: v3(0.0, 0.0, 12.0) };
    let mut panel = shapes::plane(24.0, 24.0);
    panel.transform(&Xf::translate(c));
    let lamp = Item { light: Some(0), off_camera: true, ..item(panel, Arc::new(Material::default()), 1) };
    let mut items = vec![item(shapes::plane(60.0, 60.0), dark, 2), lamp];
    let black = material(&BLACK, |_| {});
    let above = (0..lids).map(|i| (35.0 + 0.1 * i as f32, &black));
    for (i, (y, m)) in veils.iter().enumerate().map(|(i, m)| (5.0 + 4.0 * i as f32, m)).chain(above).enumerate() {
        let mut sheet = shapes::plane(200.0, 200.0);
        sheet.transform(&Xf::translate(v3(0.0, y, 0.0)));
        items.push(Item { off_camera: true, ..item(sheet, m.clone(), 3 + i as u64) });
    }
    let eye = Xf::look_at(v3(0.0, 50.0, 0.0), V3::ZERO, V3::Z);
    let scene = Scene {
        items,
        lights: vec![Light::new(shape, V3::splat(1000.0))],
        camera: Camera { xf: [eye; 2], fstop: 64.0, focus: [50.0; 2], ..Camera::default() },
        haze,
        ..Scene::default()
    };
    let set = Settings { w: 32, h: 32, spp: 256, bounces: 8, exact: true, ..Settings::default() };
    render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.x).sum()
}

#[test]
fn veils_let_their_share_of_light_by() {
    let gauze = material(&[&BLACK[..], &[(Slot::Opacity, 0.6)]].concat(), |_| {});
    let pane = material(&[(Slot::Clear, 1.0), (Slot::Rough, 0.0), (Slot::ColorR, 0.8)], |m| m.thin = true);
    let open = floor(&[], 0, None);
    let share = |veils: &[Arc<Material>]| floor(veils, 0, None) / open;
    let close = |a: f32, b: f32| (a / b - 1.0).abs() < 0.015;
    let (one, two) = (share(&[gauze.clone()]), share(&[gauze.clone(), gauze.clone()]));
    assert!(close(one, 0.4) && close(two, 0.16), "{one} through gauze, {two} through two layers");
    // Four per cent lost at either face, a little more at an angle.
    let one = share(&[pane.clone()]);
    assert!((0.70..0.74).contains(&one), "{one} through a tinted pane");
    let both = share(&[pane, gauze]);
    assert!(close(both, one * 0.4), "{both} through both, {one} through the pane");
}

#[test]
fn haze_dims_lamps() {
    let smoke = Haze { scatter: V3::ZERO, absorb: V3::splat(0.02), g: 0.0, round: 0.0, through: 0.0, base: 0.0, half_height: f32::INFINITY, wisps: 0.0, drift: V3::ZERO };
    let left = floor(&[], 0, Some(smoke)) / floor(&[], 0, None);
    // Fifty centimetres to the eye, and from thirty to the far corner's lamp.
    let (most, least) = ((-0.02f32 * 80.0).exp(), (-0.02f32 * 96.0).exp());
    assert!(left < most && left > least, "{left}, not between {least} and {most}");
}

#[test]
fn the_camera_looks_through_what_is_hidden_however_much_there_is() {
    let same = floor(&[], 60, None) / floor(&[], 0, None);
    assert!((same - 1.0).abs() < 0.015, "{same} of the light behind sixty hidden sheets");
}

/// Thin haze between the lens and a black wall that throws no shadow, under an
/// even sky. Nothing comes from below, where the haze never ends, and a little
/// less than all from close to the horizon.
#[test]
fn haze_glows_under_the_sky_whichever_way_it_passes_light_on() {
    let glow = |g: f32| {
        let mut wall = shapes::plane(400.0, 400.0);
        wall.transform(&Xf::rotate(V3::X, std::f32::consts::FRAC_PI_2));
        wall.transform(&Xf::translate(v3(0.0, 0.0, -200.0)));
        let level = Xf::look_at(V3::ZERO, v3(0.0, 0.0, -1.0), V3::Y);
        let scene = Scene {
            items: vec![Item { no_shadow: true, ..item(wall, material(&BLACK, |_| {}), 1) }],
            env: Env::Uniform(V3::ONE),
            camera: Camera { xf: [level; 2], focal: 500.0, focus: [200.0; 2], ..Camera::default() },
            haze: Some(Haze { scatter: V3::splat(1e-5), absorb: V3::ZERO, g, round: 0.0, through: 0.0, base: 0.0, half_height: 50.0, wisps: 0.0, drift: V3::ZERO }),
            ..Scene::default()
        };
        let set = Settings { w: 32, h: 18, spp: 512, ..Settings::default() };
        let light = render(&scene, &mut ShotCache::default(), &set).beauty();
        light.iter().map(|p| p.x).sum::<f32>() / light.len() as f32
    };
    let all = 0.5 * 200.0 * 1e-5;
    for g in [0.0, 0.5, 0.85] {
        let share = glow(g) / all;
        assert!((share - 1.0).abs() < 0.05, "{share} with {g}");
    }
}

/// A small lamp far out of focus: all its light added up, and how bright its
/// disc is.
fn city_light(pane: Option<Arc<Material>>) -> [f32; 2] {
    let (c, r) = (v3(0.0, 0.0, -900.0), 4.0);
    let mut bulb = shapes::sphere(r, 24);
    bulb.transform(&Xf::translate(c));
    let lamp = Item { light: Some(0), ..item(bulb, Arc::new(Material::default()), 1) };
    let pane = pane.map(|m| {
        let mut sheet = shapes::plane(60.0, 60.0);
        sheet.transform(&(Xf::translate(v3(0.0, 0.0, -50.0)) * Xf::rotate(V3::X, std::f32::consts::FRAC_PI_2)));
        item(sheet, m, 2)
    });
    let scene = Scene {
        items: [lamp].into_iter().chain(pane).collect(),
        lights: vec![Light::new(LightShape::Sphere { c, r }, V3::splat(100.0))],
        camera: Camera { xf: [Xf::ID; 2], focal: 85.0, fstop: 2.8, focus: [50.0; 2], ..Camera::default() },
        ..Scene::default()
    };
    let set = Settings { w: 64, h: 36, spp: 256, ..Settings::default() };
    let mut light: Vec<f32> = render(&scene, &mut ShotCache::default(), &set).beauty().iter().map(|p| p.x).collect();
    light.sort_unstable_by(f32::total_cmp);
    [light.iter().sum(), light[light.len() - 8]]
}

/// A pane that scatters the share `haze` of what passes it.
fn pane_with(haze: f32) -> Arc<Material> {
    material(&[(Slot::Clear, 1.0), (Slot::Rough, 0.0), (Slot::ColorR, 1.0), (Slot::Haze, haze)], |m| m.thin = true)
}

/// Lamps like that are drawn, not found by paths, and once is enough.
#[test]
fn a_blurred_lamp_behind_a_pane_counts_once() {
    let [bare, _] = city_light(None);
    let clear = pane_with(0.0);
    let gauze = material(&[&BLACK[..], &[(Slot::Opacity, 0.5)]].concat(), |_| {});
    let (pane, cloth) = (city_light(Some(clear))[0] / bare, city_light(Some(gauze))[0] / bare);
    assert!((0.89..0.95).contains(&pane), "{pane} through a pane");
    assert!((cloth - 0.5).abs() < 0.03, "{cloth} through cloth with holes");
}

#[test]
fn a_smear_on_the_pane_takes_light_from_the_discs_behind_it() {
    let [clean, smeared] = [0.0, 0.5].map(|haze| city_light(Some(pane_with(haze)))[1]);
    assert!((0.47..0.60).contains(&(smeared / clean)), "{smeared} instead of {clean}");
}
