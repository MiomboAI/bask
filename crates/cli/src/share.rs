//! `em render --on A,B,here`: render one film across several machines over `ssh`.
//!
//! Each machine renders lossless packed frame pieces (`.em8` / `.em16`) without needing `ffmpeg`.
//! Finished pieces stay in `<out>.parts/` so interrupted runs continue where they stopped; once all
//! pieces are done, one local encoder joins them with sound and removes the parts folder.

mod machine;
mod pack;
mod parts;
mod plan;
mod run;
mod signal;

use crate::answer::{Answer, End, Wrong};
use crate::args::Args;
use crate::clock::Clock;
use crate::effort::{self, fewest};
use crate::encode::{Encoder, Format};
use crate::json::{object, rounded};
use crate::memory;
use crate::metering::Metered;
use crate::sound;
use crate::source::Source;
use crate::take::Take;
use em_lang::Cache;
use em_post::{still, to_bytes, to_words};
use em_render::ShotCache;
use em_scene::{Env, Title};
use em_sound::Track;
use machine::{Identity, Machine, PieceJob, ProbeSpec};
use parts::{Note, Parts};
use plan::Piece;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Backdrop effort multiplier matching `take::CARE`.
const CARE: f32 = 8.0;

pub use machine::valid_hosts;

/// Whether an output path names an internal lossless piece file produced by a worker.
pub fn is_part(path: &str) -> bool {
    path.ends_with(".em8") || path.ends_with(".em16")
}

/// Entry point called by `film::render` whenever `--on` is given or a worker writes a `.em8`/`.em16` piece.
pub fn render(args: &Args, answer: &Answer) -> Result<End, Wrong> {
    let out = args.get("o").expect("has a default");
    if !args.on("on") && is_part(out) {
        return render_part(args, answer);
    }
    coordinate(args, answer)
}

/// Worker mode: render one piece of one shot directly into a lossless packed `.em8`/`.em16` file.
fn render_part(args: &Args, answer: &Answer) -> Result<End, Wrong> {
    let source = Source::open(args)?;
    let film = &source.film;
    let (w, h) = args.size((film.w, film.h));
    memory::holds(w, h, memory::FILMED)?;
    if args.on("draft") && args.on("spp") {
        return Err("--draft says itself how many paths of light there are: leave out that or --spp".to_string().into());
    }
    let spp = args.num("spp").or(args.on("draft").then(|| fewest(w, h).min(1.0)));
    let out = args.get("o").expect("has a default");
    let deep = out.ends_with(".em16");
    let shots = source.shots(args)?;
    if shots.len() != 1 {
        return Err("a piece file requires a single --shot".to_string().into());
    }
    let shot = shots[0];
    let (a, b) = args.range("frames").unwrap_or((0, film.frames(shot)));
    let range = a..b.min(film.frames(shot));
    if range.is_empty() {
        return Err("no frames to render".to_string().into());
    }
    let header = pack::Header { w, h, deep, count: range.len() };
    let mut writer = pack::create_file(Path::new(out), header)?;
    let mut take = Take::new(&source, shot, Cache::default(), (w, h), spp)?;
    let clock = Clock::default();
    let mut done = 0usize;
    take.film(range, &clock, answer, |f, px| {
        let raw = if deep { to_words(px) } else { to_bytes(px, f as u32) };
        writer.push(&raw)?;
        done += 1;
        answer.progress(format!("part-frame {done}"));
        Ok(())
    })?;
    writer.finish()?;
    Ok(End::Good)
}

/// Coordinator mode: plan pieces, prepare machines, schedule dynamically, encode once locally.
fn coordinate(args: &Args, answer: &Answer) -> Result<End, Wrong> {
    let hosts = machine::parse_hosts(args.get("on").expect("called with --on"))?;
    let source = Source::open(args)?;
    let film = &source.film;
    let ((w, h), fps) = (args.size((film.w, film.h)), film.fps);
    memory::holds(w, h, memory::FILMED)?;
    if args.on("draft") && args.on("spp") {
        return Err("--draft says itself how many paths of light there are: leave out that or --spp".to_string().into());
    }
    let explicit_spp = args.num("spp");
    let draft = args.on("draft");
    let out = args.get("o").expect("has a default");
    let format = Format::of(out)?;
    format.ready()?;

    let shots = source.shots(args)?;
    let frames_opt = args.get("frames").unwrap_or("").to_string();
    let wanted = |s: usize| {
        let (a, b) = args.range("frames").unwrap_or((0, film.frames(s)));
        a..b.min(film.frames(s))
    };
    let all: usize = shots.iter().map(|s| wanted(*s).len()).sum();
    if all == 0 {
        return Err("no frames to render".to_string().into());
    }
    let threads = args.on("threads").then(|| args.num("threads").unwrap_or(0.0) as usize).filter(|&t| t > 0);
    let id = Identity::current()?;
    let start = Instant::now();

    let paths_key = if draft {
        "draft".to_string()
    } else if let Some(n) = explicit_spp {
        format_spp(n)
    } else {
        "auto".to_string()
    };
    let text_hash = Note::hash_text(&source.text);
    let prev_spp = peek_shot_spp(out, &text_hash, w, h, format.deep, &paths_key, &id.note_version(), &shots, &frames_opt);

    // Stage each shot once: validate the film, gather sound cues, detect flight/backdrop shots,
    // pick a visible frame for any cross-arch probe, and decide spp once when safe and worthwhile.
    let mut cache = Cache::default();
    let mut track = Track { fade: film.fades(), ..Track::default() };
    let mut shot_specs: Vec<(usize, std::ops::Range<usize>, bool)> = Vec::with_capacity(shots.len());
    let mut shot_spp: HashMap<usize, String> = HashMap::new();
    let mut probe_spec: Option<ProbeSpec> = None;

    for &s in &shots {
        let range = wanted(s);
        let frames = film.frames(s);
        let mut stage = film.stage(s, std::mem::take(&mut cache)).map_err(|e| source.report(e))?;
        let is_flight = stage.flight().map_err(|e| source.report(e))?.is_some();
        track.shot(frames as f32 / fps, stage.sounds());
        shot_specs.push((s, range.clone(), is_flight));

        if !range.is_empty() {
            let mut first_shown = None;
            for f in range.clone() {
                let titles = stage.titles(f).map_err(|e| source.report(e))?;
                if !titles.iter().any(Title::covers) {
                    first_shown = Some(f);
                    break;
                }
            }
            if probe_spec.is_none() {
                if let Some(f) = first_shown {
                    let pw = 64usize;
                    let ph = ((pw * h / w) & !1).max(2);
                    probe_spec = Some(ProbeSpec { shot: s, frame: f, deep: format.deep, w: pw, h: ph });
                }
            }
            // If spp is automatic and this shot splits into multiple pieces, compute spp once here
            // whenever passing `--spp` produces the exact same picture (i.e. no baked backdrop,
            // whose panorama effort depends on `spp.unwrap_or(CARE * fewest)`).
            let shot_pieces = plan::split_one(s, range.clone(), is_flight, all);
            if explicit_spp.is_none() && !draft && !is_flight && shot_pieces.len() > 1 && first_shown.is_some() {
                if let Some(saved) = prev_spp.get(&s) {
                    shot_spp.insert(s, saved.clone());
                } else {
                    let mid_scene = stage.scene(frames / 2).map_err(|e| source.report(e))?;
                    if !matches!(mid_scene.env, Env::Backdrop(_)) {
                        let expected = CARE * fewest(w, h);
                        let mut sc = ShotCache::new(Some(still), ((w * h * frames) as f32 * expected) as u64);
                        let metered = Metered::new(&mut stage, frames, w as f32 / h as f32, false, &mut sc).map_err(|e| source.report(e))?;
                        let (chosen, _) = effort::needed(&mut stage, frames, (w, h), &metered.exposure, &mut sc).map_err(|e| source.report(e))?;
                        answer.progress(format!("shot {}: {chosen} paths per pixel", s + 1));
                        shot_spp.insert(s, format_spp(chosen));
                    }
                }
            }
        }
        cache = std::mem::take(&mut stage.cache);
    }

    let pieces = plan::split(&shot_specs);
    let mut shot_spp_list: Vec<(usize, String)> = shot_spp.iter().map(|(&s, v)| (s, v.clone())).collect();
    shot_spp_list.sort_by_key(|(s, _)| *s);
    let note = Note {
        text_hash,
        w,
        h,
        deep: format.deep,
        paths: paths_key,
        version: id.note_version(),
        shots: shots.clone(),
        frames: frames_opt,
        pieces: pieces.iter().map(|p| (p.shot, p.frames.start, p.frames.end)).collect(),
        shot_spp: shot_spp_list,
    };
    let (parts, done) = Parts::open(out, note, &pieces, &source.text)?;
    parts.save_note()?;

    let resumed: usize = pieces.iter().zip(&done).filter(|(_, d)| **d).map(|(p, _)| p.len()).sum();
    if resumed > 0 && resumed < all {
        answer.progress(format!("continuing: {resumed} of {all} frames already in {}", parts.dir.display()));
    }

    let jobs: Vec<PieceJob> = pieces
        .iter()
        .map(|p| PieceJob {
            shot: p.shot,
            start: p.frames.start,
            end: p.frames.end,
            w,
            h,
            deep: format.deep,
            spp_arg: explicit_spp.map(format_spp).or_else(|| shot_spp.get(&p.shot).cloned()),
            draft,
            threads,
        })
        .collect();

    let mut stats = vec![];
    if done.iter().any(|d| !*d) {
        let _sig = signal::Guard::install();
        let run_id = make_run_id();
        let film_file = parts.film_path();
        let local_probe_cache: OnceLock<Result<Vec<u8>, String>> = OnceLock::new();
        let here = Machine {
            name: "here".into(),
            kind: machine::Kind::Here { exe: id.exe.clone(), film_file: film_file.clone() },
        };
        let local_probe = || -> Result<Vec<u8>, String> {
            local_probe_cache
                .get_or_init(|| match &probe_spec {
                    Some(spec) => machine::run_probe(&here, spec, threads),
                    None => Ok(vec![]),
                })
                .clone()
        };

        let mut ready: Vec<Machine> = vec![];
        let results: Vec<Result<Machine, String>> = std::thread::scope(|scope| {
            let handles: Vec<_> = hosts
                .iter()
                .map(|host| {
                    let id = &id;
                    let run_id = &run_id;
                    let film_text = source.text.as_str();
                    let probe = probe_spec.as_ref();
                    let local_probe = &local_probe;
                    let film_file = film_file.as_path();
                    scope.spawn(move || machine::prepare(host, id, run_id, film_file, film_text, probe, local_probe, threads))
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("machine setup panicked".into()))).collect()
        });
        if signal::stopped() {
            let ready: Vec<Machine> = results.into_iter().flatten().collect();
            cleanup_remotes(&ready);
            return Err(format!("interrupted; finished pieces kept in {}", parts.dir.display()).into());
        }
        for res in results {
            match res {
                Ok(m) => ready.push(m),
                Err(msg) => answer.remark(msg),
            }
        }
        if ready.is_empty() {
            return Err(format!("no machines available; finished pieces kept in {}", parts.dir.display()).into());
        }
        let remotes_for_cleanup = ready.clone();
        let sched = run::schedule(ready, &pieces, &jobs, &done, &parts, all, start, answer);
        cleanup_remotes(&remotes_for_cleanup);
        stats = sched?.stats;
    }

    encode_all(out, format, (w, h), fps, &pieces, &parts, answer)?;
    if args.get("frames").is_none() {
        sound::join(out, format, track.finish(), answer)?;
    }
    parts.remove();

    let wall = start.elapsed().as_secs_f32();
    let quicker = plan::estimated_quicker(&stats, wall);
    answer.file(out);
    for (name, n) in [("width", w), ("height", h), ("frames", all)] {
        answer.fact(name, n);
    }
    answer.fact("fps", rounded(fps));
    answer.fact("took", rounded(wall));
    for m in &stats {
        answer.item("machines", object([("name", m.name.as_str().into()), ("frames", m.frames.into()), ("seconds", rounded(m.seconds))]));
    }
    if let Some(q) = quicker {
        answer.fact("quicker", rounded(q));
    }
    if !stats.is_empty() {
        let per = stats
            .iter()
            .map(|m| {
                if m.frames > 0 {
                    format!("{} {:.1} s", m.name, m.seconds)
                } else if m.alive {
                    format!("{} 0 frames, too slow", m.name)
                } else {
                    format!("{} 0 frames, left out", m.name)
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        let gain = quicker.map_or(String::new(), |q| format!("; about {q:.1}x as quick as the quickest alone, estimated"));
        answer.remark(format!("{out}: {all} frames in {wall:.1} s ({per}{gain})"));
    } else {
        answer.remark(format!("{out}: {all} frames in {wall:.1} s (all from parts)"));
    }
    Ok(End::Good)
}

fn encode_all(out: &str, format: &Format, (w, h): (usize, usize), fps: f32, pieces: &[Piece], parts: &Parts, answer: &Answer) -> Result<(), String> {
    let mut enc = Encoder::new(out, format, w, h, fps)?;
    for p in pieces {
        let hdr = pack::Header { w, h, deep: format.deep, count: p.len() };
        pack::stream_file(&parts.piece_path(p), hdr, |raw| enc.raw(raw, answer))?;
    }
    enc.finish(answer)
}

fn cleanup_remotes(machines: &[Machine]) {
    std::thread::scope(|s| {
        for m in machines {
            s.spawn(|| m.cleanup());
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn peek_shot_spp(
    out: &str,
    text_hash: &str,
    w: usize,
    h: usize,
    deep: bool,
    paths: &str,
    version: &str,
    shots: &[usize],
    frames: &str,
) -> HashMap<usize, String> {
    let Some(old) = parts::peek_note(out) else { return HashMap::new() };
    if old.text_hash == text_hash
        && old.w == w
        && old.h == h
        && old.deep == deep
        && old.paths == paths
        && old.version == version
        && old.shots == shots
        && old.frames == frames
    {
        old.shot_spp.into_iter().collect()
    } else {
        HashMap::new()
    }
}

fn format_spp(n: f32) -> String {
    if n.fract() == 0.0 { format!("{}", n as u32) } else { format!("{n}") }
}

fn make_run_id() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{:x}-{:x}", std::process::id(), nanos & 0xffff_ffff_ffff)
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::V3;

    /// `Metered`, `Moments` and `effort::needed` see the whole shot even when only `--frames A..B`
    /// is filmed, so every piece finds the same exposure, same spp and identical pixels; and
    /// passing that spp explicitly on a non-backdrop shot gives the exact same picture.
    #[test]
    fn piece_finds_same_exposure_spp_and_pixels_as_whole_shot() {
        let source = Source::of("sky clear\nbox 60 1 60 at 0,-1,0\nball 5 red\nshot 1s orbit 25\n");
        let size = (64, 36);
        let frames = source.film.frames(0);
        assert_eq!(frames, 24);

        // Two independent stages find the exact same Exposure and spp for the whole shot.
        let decide = || {
            let mut stage = source.film.stage(0, Cache::default()).unwrap();
            let mut sc = ShotCache::new(Some(still), ((size.0 * size.1 * frames) as f32 * CARE * fewest(size.0, size.1)) as u64);
            let metered = Metered::new(&mut stage, frames, size.0 as f32 / size.1 as f32, false, &mut sc).unwrap();
            let (spp, _) = effort::needed(&mut stage, frames, size, &metered.exposure, &mut sc).unwrap();
            (metered.exposure, spp)
        };
        let (exp_a, spp_a) = decide();
        let (exp_b, spp_b) = decide();
        assert_eq!(exp_a, exp_b);
        assert_eq!(spp_a, spp_b);

        // Render whole shot with auto spp, middle piece with auto spp, and middle piece with explicit spp.
        let render = |range: std::ops::Range<usize>, spp: Option<f32>| -> Vec<Vec<V3>> {
            let mut take = Take::new(&source, 0, Cache::default(), size, spp).unwrap();
            let mut out = vec![];
            take.film(range, &Clock::default(), &Answer::to(&|_| ()), |_, px| {
                out.push(px.to_vec());
                Ok(())
            })
            .unwrap();
            out
        };
        let whole = render(0..frames, None);
        let piece_auto = render(8..16, None);
        let piece_spp = render(8..16, Some(spp_a));
        assert_eq!(piece_auto, whole[8..16], "auto piece differs from whole shot");
        assert_eq!(piece_spp, whole[8..16], "explicit --spp piece differs from whole shot");
    }
}
