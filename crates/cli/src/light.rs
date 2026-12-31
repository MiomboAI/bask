//! `em light`: what falls on a small thing in the middle of a place, by side
//! and colour, and the view all around it. The tool for building sets.

use crate::answer::{Answer, End};
use crate::args::Args;
use crate::phrase::short;
use crate::source::list;
use em_base::{color, img, v3, Xf, V3};
use em_lang::{Cache, Film, Kind, Sight};
use em_post::expose::Paper;
use em_post::{develop, last, still, to_bytes, Exposure};
use em_render::env::{texel_angle, texel_dir};
use em_render::{render as trace, Settings, ShotCache};
use em_scene::{Camera, Look};
use std::f32::consts::{PI, TAU};

const W: usize = 768;
const H: usize = W / 2;
/// Where the light is taken: a hand's breadth above the table.
const SPOT: V3 = v3(0.0, 8.0, 0.0);

/// The film of that name, or else one that shows the place of that name.
fn text(args: &Args) -> Result<String, String> {
    let place = args.file();
    args.source().or_else(|e| {
        let library = Film::compile("").map_err(|e| list("std", &e))?;
        // Something may be said about it: `bar lux 40`.
        let meant = library.explain(place.split(' ').next().unwrap_or_default());
        if meant.iter().all(|e| e.kind != Kind::Place) {
            return Err(format!("{e}; there is no place of that name either, em words lists them"));
        }
        // A crumb to look at brings the camera indoors, where no wall is taken
        // out of its way.
        Ok(format!("{place}\nball .3 at 0,0"))
    })
}

pub fn light(args: &Args, answer: &Answer) -> Result<End, String> {
    let fail = |e: Vec<em_lang::Error>| list(args.file(), &e);
    let film = Film::compile(&text(args)?).map_err(fail)?;
    let mut stage = film.stage(0, Cache::default()).map_err(fail)?;
    let spot = clear(&stage.survey().map_err(fail)?.sights);
    let mut scene = stage.scene(0).map_err(fail)?;
    let camera = Camera { xf: [Xf::translate(spot); 2], panorama: true, flaws: 0.0, ..Camera::default() };
    scene.camera = camera.clone();
    let spp = args.num("spp").expect("has a default");
    let set = Settings { w: W, h: H, spp: spp as u32, exact: true, ..Settings::default() };
    let px = last(trace(&scene, &mut ShotCache::new(Some(still), 0), &set));

    let on = |n: V3| {
        let part = |i: usize| px[i] * (texel_dir(i % W, i / W, W, H).dot(n).max(0.0) * texel_angle(i / W, W, H));
        (0..W * H).map(part).fold(V3::ZERO, |a, b| a + b)
    };
    let sides = [("left", -V3::X), ("right", V3::X), ("front", V3::Z), ("back", -V3::Z), ("top", V3::Y)];
    let told: Vec<String> = sides.map(|(name, n)| (name, on(n))).map(|(n, e)| format!("{n} {}", tell(e))).into();
    // Only somewhere else is worth a word.
    let place = if spot == SPOT { String::new() } else { format!(" {} cm up", short(spot.y)) };
    answer.line(format!("lux on a side{place}: {}", told.join(", ")));
    // Around the front of an upright cylinder, as the eye judges a cup.
    let around = (-6..=6).map(|i| (i as f32 / 24.0 * TAU).sin_cos()).map(|(s, c)| (s, c, on(v3(s, 0.0, c)).luma()));
    let around: Vec<_> = around.collect();
    let key = around.iter().max_by(|a, b| a.2.total_cmp(&b.2)).unwrap();
    let dim = around.iter().map(|a| a.2).fold(f32::INFINITY, f32::min);
    answer.line(format!("key from {:.0} degrees (0 front, 90 right), shadows {:.1} stops below", key.0.atan2(key.1) * 180.0 / PI, (key.2 / dim).log2()));

    if let Some(out) = args.get("o") {
        // A white card facing the key a little below paper white.
        let e = Exposure { scale: 0.7 * PI / key.2.max(1e-6), balance: V3::ONE, paper: Paper::default() };
        let rgb = to_bytes(&develop(&px, W, H, &e, &camera, &Look::default(), 0), 0);
        let mut file = std::fs::File::create(out).map_err(|e| format!("{out}: {e}"))?;
        img::write_png(&mut file, W, H, &rgb).map_err(|e| format!("{out}: {e}"))?;
        answer.file(out);
    }
    Ok(End::Good)
}

/// The spot, or as far above whatever of the film stands there.
fn clear(things: &[Sight]) -> V3 {
    let over = |s: &&Sight| {
        let (lo, hi) = (s.at - s.size * 0.5, s.at + s.size * 0.5);
        lo.x < SPOT.x && SPOT.x < hi.x && lo.z < SPOT.z && SPOT.z < hi.z && lo.y < SPOT.y
    };
    let top = things.iter().filter(over).map(|s| s.at.y + s.size.y * 0.5).fold(0.0, f32::max);
    v3(SPOT.x, SPOT.y + top, SPOT.z)
}

/// Lux and the nearest colour temperature.
fn tell(e: V3) -> String {
    let ratio = |k: f32| {
        let b = color::blackbody(k);
        (b.x / b.z.max(1e-6) - e.x / e.z.max(1e-6)).abs()
    };
    let k = (20..200).map(|k| k as f32 * 100.0).min_by(|a, b| ratio(*a).total_cmp(&ratio(*b))).unwrap();
    format!("{:.0} ({k:.0} K)", e.luma())
}
