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
//! same three for the changes between the two frames.
//! `-o DIR` keeps what has been judged, the truth, and four times the
//! difference.

use crate::args::Args;
use crate::clock::Clock;
use crate::film::expose;
use crate::source::list;
use crate::window::Window;
use em_base::{hash, img, v3, Xf, V3};
use em_lang::{Cache, Error, Film};
use em_post::{denoise, develop, metric, still, to_bytes, Exposure, Plate};
use em_render::sky::Dome;
use em_render::{render as trace, Settings, ShotCache};
use em_scene::{Camera, Env, Look, Scene, Slot};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const W: usize = 384;
const H: usize = 216;
const PASSES: u32 = 32;
/// Exposed light, with mid grey at .18, from which on all is white.
const WHITE: f32 = 8.0;
/// Raise this when the renderer deliberately makes a different picture of the
/// same scene. References are named after it and after the scene they show,
/// so nothing is ever compared with a reference of something else.
const LOOK: u32 = 4;
/// The same for scenes only that have glass, liquid or metal in them, for those
/// with clouds, and for those in front of scenery.
const BENT_LOOK: u64 = 3;
const CLOUD_LOOK: u64 = 2;
const BACKDROP_LOOK: u64 = 3;

pub fn bench(args: &Args) -> Result<(), String> {
    let dir = PathBuf::from(if args.file.is_empty() { "bench" } else { &args.file });
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join("scenes"))
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|f| f.ok().map(|f| f.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "em"))
        .collect();
    files.sort();
    if let Some(only) = args.get("only") {
        files.retain(|f| only.split(',').any(|o| f.file_stem().is_some_and(|s| s == o)));
    }
    let spp = args.num("spp").unwrap_or(16.0);
    let part = args.list("zoom").unwrap_or_default();
    let heads = ["scene", "trace cpu", "post cpu", "raw err", "out err", "psnr", "seen", "patch", "flicker", "stir", "sway"];
    say!("{:<8} {}", heads[0], heads[1..].iter().map(|h| format!("{h:>9}")).collect::<Vec<_>>().join(" "));
    let mut sums = [0.0f32; 10];
    for f in &files {
        let name = f.file_stem().unwrap().to_string_lossy().into_owned();
        let src = std::fs::read_to_string(f).map_err(|e| e.to_string())?;
        let film = Film::compile(&src).map_err(|e| list(&name, &e))?;
        let mut stage = film.stage(0, Cache::default()).map_err(|e| list(&name, &e))?;
        let n = film.frames(0);
        // As many paths as a shot of a film has that shows this part so large.
        let times = part.first().map_or(1.0, |t| t * t);
        let paths = (n * W * H) as f32 * times * spp;
        let (mut shot_cache, mut exact_cache) = (ShotCache::new(Some(still), paths as u64), ShotCache::exact(Some(still)));
        let (e, _) = expose(&mut stage, n, W as f32 / H as f32, &mut shot_cache).map_err(|e| list(&name, &e))?;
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
            let (plates, mid) = around.map_err(|e: Vec<Error>| list(&name, &e))?;
            let px = clock.time("denoise", || denoise(plates, mid));
            let scene = &scenes[&(n / 2 + k)];
            let path = dir.join("refs").join(format!("{name}{k}-{:08x}.f32", fingerprint(scene) as u32));
            if args.on("refs") || !path.exists() {
                eprintln!("{name}: new picture, rendering its reference (minutes)");
                let passes = args.num("passes").unwrap_or(PASSES as f32) as u32;
                converge(scene, &mut exact_cache, passes, &path).map_err(|e| e.to_string())?;
            }
            let truth = read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let look = Look { grain: 0.0, ..scene.look.clone() };
            let show = |px: &[V3]| {
                let white = WHITE / (e.scale * look.ev.exp2());
                let of = |px: &[V3]| picture(px, &e, &plates[mid].camera, &look);
                [of(px), of(&metric::blended(px, W, metric::EYE, white)), of(&metric::blended(px, W, metric::PATCH, white))]
            };
            judged.push(Judged {
                raw: metric::rel_mse(&raw[&(n / 2 + k)], &truth),
                out: metric::rel_mse(&px, &truth),
                picture: show(&px),
                truth: show(&truth),
            });
        }
        let [a, b] = &judged[..] else { unreachable!() };
        if let Some(dir) = args.get("o") {
            for (j, k) in [(a, ""), (b, "-next")] {
                keep(j, &Path::new(dir).join(format!("{name}{k}.png"))).map_err(|e| format!("{dir}: {e}"))?;
            }
        }
        let off = |k: usize| metric::psnr(&b.picture[k], &b.truth[k]);
        let change = |k: usize| metric::flicker([&a.picture[k], &b.picture[k]], [&a.truth[k], &b.truth[k]]);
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
        line(&name, &row);
        sums.iter_mut().zip(row).for_each(|(s, r)| *s += r / files.len() as f32);
    }
    line("mean", &sums);
    Ok(())
}

/// A frame next to its reference: errors before and after filtering, and
/// both as they look on screen, to the eye, and by broad patches.
struct Judged {
    raw: f32,
    out: f32,
    picture: [Vec<u8>; 3],
    truth: [Vec<u8>; 3],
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
    let differ: Vec<u8> = j.picture[0].iter().zip(&j.truth[0]).map(|(a, b)| (128 + (*a as i32 - *b as i32) * 4).clamp(0, 255) as u8).collect();
    let page: Vec<u8> = [&j.picture[0], &j.truth[0], &differ].into_iter().flatten().copied().collect();
    std::fs::create_dir_all(path.parent().unwrap())?;
    img::write_png(&mut std::fs::File::create(path)?, W, H * 3, &page)
}

/// Render a reference to a file. A pass that is `SPARK` times as bright
/// somewhere as the others are on average has met with an accident there. It
/// might as well have happened to the pixels around, so its light is spread
/// over them.
fn converge(scene: &Scene, cache: &mut ShotCache, passes: u32, path: &Path) -> std::io::Result<()> {
    const SPARK: f32 = 8.0;
    let (mut sum, mut most) = (vec![V3::ZERO; W * H], vec![V3::ZERO; W * H]);
    for p in 0..passes {
        let set = Settings { w: W, h: H, spp: 32, seed: 1000 + p, exact: true, ..Settings::default() };
        for ((s, m), b) in sum.iter_mut().zip(&mut most).zip(trace(scene, cache, &set).beauty()) {
            *s += b;
            *m = if b.luma() > m.luma() { b } else { *m };
        }
    }
    let (mut truth, mut sparks) = (vec![V3::ZERO; W * H], vec![V3::ZERO; W * H]);
    for (i, (s, m)) in sum.iter().zip(&most).enumerate() {
        let (all, others) = (*s / passes as f32, (*s - *m) / (passes.max(2) - 1) as f32);
        truth[i] = if passes > 4 && m.luma() > others.luma() * SPARK { others } else { all };
        sparks[i] = all - truth[i];
    }
    let around = metric::blended(&sparks, W, metric::PATCH, f32::MAX);
    std::fs::create_dir_all(path.parent().unwrap())?;
    let bytes: Vec<u8> = truth.iter().zip(&around).flat_map(|(t, s)| (*t + *s).to_array()).flat_map(f32::to_le_bytes).collect();
    std::fs::write(path, bytes)
}

fn read(path: &Path) -> std::io::Result<Vec<V3>> {
    let v: Vec<f32> = std::fs::read(path)?.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    Ok(v.chunks_exact(3).map(|c| V3::new(c[0], c[1], c[2])).collect())
}

/// Hash of everything that decides what the picture shows.
fn fingerprint(s: &Scene) -> u64 {
    let print = |v: &dyn std::fmt::Debug| hash::bytes64(format!("{v:?}").as_bytes());
    let mut h = print(&(LOOK, &s.lights, &s.env, &s.haze, &s.volumes, &s.camera, s.time));
    if s.items.iter().any(|i| i.materials.iter().any(|m| m.drives(Slot::Clear) || m.drives(Slot::Metal))) {
        h = hash::combine64(h, BENT_LOOK);
    }
    if !s.volumes.is_empty() {
        h = hash::combine64(h, CLOUD_LOOK);
    }
    if let Env::Backdrop(_) = &s.env {
        h = hash::combine64(h, BACKDROP_LOOK);
    }
    if let Env::Sky(sky) = &s.env {
        // The painter of the sky can change while the settings stay the same.
        let dome = Dome::new(sky);
        for k in 0..48 {
            let (up, around) = ((k as f32 + 0.5) / 48.0, k as f32 * 2.4);
            let out = (1.0 - up * up).sqrt();
            h = hash::combine64(h, print(&dome.radiance(v3(out * around.cos(), up, out * around.sin()), 0.01, sky.drift)));
        }
    }
    for i in &s.items {
        h = hash::combine64(h, print(&(&i.xf, &i.materials, i.id, i.no_shadow, i.off_camera)));
        let mesh = &i.shape.mesh;
        for v in mesh.p.iter().chain(&mesh.n) {
            h = v.to_array().iter().fold(h, |h, x| (h ^ x.to_bits() as u64).wrapping_mul(0x0000_0100_0000_01b3));
        }
    }
    h
}

fn picture(px: &[V3], e: &Exposure, cam: &Camera, look: &Look) -> Vec<u8> {
    to_bytes(&develop(px, W, H, e, cam, look, 0), 0)
}

fn line(name: &str, r: &[f32; 10]) {
    let digits = [3, 3, 5, 5, 2, 2, 2, 3, 3, 3];
    say!("{name:<8} {}", r.iter().zip(digits).map(|(v, d)| format!("{v:>9.d$}")).collect::<Vec<_>>().join(" "));
}
