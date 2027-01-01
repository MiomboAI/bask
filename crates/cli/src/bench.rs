//! `em bench`: processor time and error against converged references, on
//! scenes that bring their own materials, so work on the library does not
//! move them.
//!
//! Two consecutive frames of every scene are judged, so that flicker is
//! measured as well as error. They are filtered together with the frames
//! around them as in a film, or by themselves (`--alone`), which saves
//! tracing the others.
//!
//! The pictures are small. Blur and detail are as many pixels wide as in a
//! film with `--zoom 5`, which shows the middle of a picture five times as
//! large, or `--zoom 5,-.6,.5`, which shows a place left of it and above.
//! The first two errors are relative, on linear light, before and after the
//! filter. `psnr` compares what is on the screen, `seen` what an eye makes of
//! that and `patch` broad patches of it. `flicker`, `stir` and `sway` are the
//! same three for the changes between the two frames, of 255.
//! `-o DIR` keeps what has been judged, the truth, and four times the
//! difference.

use crate::answer::{Answer, End, Wrong};
use crate::args::Args;
use crate::clock::Clock;
use crate::metering::Metered;
use crate::truth::References;
use crate::window::Window;
use em_base::{img, Xf, V3};
use em_lang::{Cache, Error, Film};
use em_post::{denoise, develop, metric, still, to_bytes, Plate};
use em_render::{render as trace, Settings, ShotCache};
use em_scene::{Camera, Look};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const W: usize = 384;
const H: usize = 216;
/// Exposed light, with mid grey at .18, from which on all is white.
const WHITE: f32 = 8.0;
pub fn bench(args: &Args, answer: &Answer) -> Result<End, Wrong> {
    let dir = PathBuf::from(if args.file().is_empty() { "bench" } else { args.file() });
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join("scenes"))
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|f| f.ok().map(|f| f.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "em"))
        .collect();
    files.sort();
    if let Some(only) = args.get("only") {
        files.retain(|f| only.split(',').any(|o| f.file_stem().is_some_and(|s| s == o)));
    }
    let spp = args.num("spp").expect("has a default");
    let part = args.list("zoom").unwrap_or_default();
    let heads = ["scene", "trace cpu", "post cpu", "raw err", "out err", "psnr", "seen", "patch", "flicker", "stir", "sway"];
    answer.line(format!("{:<8} {}", heads[0], heads[1..].iter().map(|h| format!("{h:>9}")).collect::<Vec<_>>().join(" ")));
    let passes = args.num("passes").expect("has a default") as u32;
    let mut references = References::new(dir.join("refs"), (W, H), passes, args.on("refs"));
    let mut sums = [0.0f32; 10];
    for f in &files {
        let name = f.file_stem().unwrap().to_string_lossy().into_owned();
        let src = std::fs::read_to_string(f).map_err(|e| e.to_string())?;
        let film = Film::compile(&src).map_err(|e| Wrong::film(&name, e))?;
        let mut stage = film.stage(0, Cache::default()).map_err(|e| Wrong::film(&name, e))?;
        let n = film.frames(0);
        // As many paths as a shot of a film has that shows this part so large.
        let times = part.first().map_or(1.0, |t| t * t);
        let paths = (n * W * H) as f32 * times * spp;
        let mut shot_cache = ShotCache::new(Some(still), paths as u64);
        let e = Metered::new(&mut stage, n, W as f32 / H as f32, false, &mut shot_cache).map_err(|e| Wrong::film(&name, e))?.exposure;
        let clock = Clock::default();
        let mut window = if args.on("alone") { Window::alone(n) } else { Window::new(n) };
        let (mut raw, mut scenes, mut judged) = (HashMap::new(), HashMap::new(), vec![]);
        for k in 0..2 {
            let around = window.around(n / 2 + k, |f| {
                // The two frames that are judged have the seeds 1 and 2.
                let seed = ((f + n - n / 2) % n) as u32 + 1;
                let mut scene = stage.scene(f)?;
                go_near(&mut scene.camera, &part);
                let set = Settings { w: W, h: H, seed, ..Settings::default() }.with_paths(spp);
                let frame = clock.time("trace", || trace(&scene, &mut shot_cache, &set));
                raw.insert(f, frame.beauty());
                scenes.insert(f, scene);
                Ok(clock.time("prepare", || Plate::new(&frame)))
            });
            let (plates, mid) = around.map_err(|e: Vec<Error>| Wrong::film(&name, e))?;
            let px = clock.time("denoise", || denoise(plates, mid));
            let scene = &scenes[&(n / 2 + k)];
            let truth = references.of(&format!("{name}{k}"), scene, answer)?;
            let look = Look { grain: 0.0, ..scene.look.clone() };
            let show = |px: &[V3]| {
                let white = WHITE / (e.scale * look.ev.exp2());
                let of = |px: &[V3]| develop(px, W, H, &e, &plates[mid].camera, &look, 0);
                [of(px), of(&metric::blended(px, W, metric::EYE, white)), of(&metric::blended(px, W, metric::PATCH, white))]
            };
            let [s, t] = &truth;
            judged.push(Judged {
                raw: metric::rel_mse(&raw[&(n / 2 + k)], [s, t]),
                out: metric::rel_mse(&px, [s, t]),
                picture: show(&px),
                truth: truth.each_ref().map(|half| show(half)),
            });
        }
        let [a, b] = &judged[..] else { unreachable!() };
        if let Some(dir) = args.get("o") {
            for (j, k) in [(a, ""), (b, "-next")] {
                let path = Path::new(dir).join(format!("{name}{k}.png"));
                keep(j, &path).map_err(|e| format!("{dir}: {e}"))?;
                answer.file(path);
            }
        }
        let off = |k: usize| metric::psnr(&b.picture[k], [&b.truth[0][k], &b.truth[1][k]]);
        let change = |k: usize| metric::flicker([&a.picture[k], &b.picture[k]], [a, b].map(|j| [&j.truth[0][k][..], &j.truth[1][k][..]]));
        let row = [
            clock.cpu("trace") / raw.len() as f32,
            clock.cpu("prepare") / raw.len() as f32 + clock.cpu("denoise") / 2.0,
            (a.raw + b.raw) / 2.0,
            (a.out + b.out) / 2.0,
            off(0),
            off(1),
            off(2),
            change(0),
            change(1),
            change(2),
        ];
        answer.line(line(&name, &row));
        sums.iter_mut().zip(row).for_each(|(s, r)| *s += r / files.len() as f32);
    }
    answer.line(line("mean", &sums));
    Ok(End::Good)
}

/// A frame next to both halves of its reference: errors before and after
/// filtering, and all of them developed as they are on screen, to the eye, and
/// by broad patches.
struct Judged {
    raw: f32,
    out: f32,
    picture: [Vec<V3>; 3],
    truth: [[Vec<V3>; 3]; 2],
}

/// Fill the picture with a part of what the camera shows, `[times, x, y]`: how
/// much larger, and how far to the right and above of the middle, in halves of
/// the picture.
pub fn go_near(cam: &mut Camera, part: &[f32]) {
    let &[times, ref at @ ..] = part else { return };
    let at = |k: usize| at.get(k).copied().unwrap_or(0.0) * cam.half_width();
    let (x, y) = (at(0), at(1) * H as f32 / W as f32);
    let longer = (1.0 + x * x + y * y).sqrt();
    for m in &mut cam.xf {
        let back = (m.z - m.x * x - m.y * y).norm();
        let right = m.y.cross(back).norm();
        *m = Xf { x: right, y: back.cross(right), z: back, o: m.o };
    }
    cam.focus = cam.focus.map(|f| f * longer);
    cam.sensor /= times;
}

/// Write a picture, the truth, and how they differ.
fn keep(j: &Judged, path: &Path) -> std::io::Result<()> {
    let picture = &j.picture[0];
    let truth: Vec<V3> = j.truth[0][0].iter().zip(&j.truth[1][0]).map(|(s, t)| (*s + *t) * 0.5).collect();
    let differ: Vec<V3> = picture.iter().zip(&truth).map(|(a, t)| V3::splat(0.5) + (*a - *t) * 4.0).collect();
    std::fs::create_dir_all(path.parent().unwrap())?;
    img::write_png(&mut std::fs::File::create(path)?, W, H * 3, &to_bytes(&[&picture[..], &truth, &differ].concat(), 0))
}

fn line(name: &str, r: &[f32; 10]) -> String {
    let digits = [3, 3, 5, 5, 2, 2, 2, 3, 3, 3];
    format!("{name:<8} {}", r.iter().zip(digits).map(|(v, d)| format!("{v:>9.d$}")).collect::<Vec<_>>().join(" "))
}
