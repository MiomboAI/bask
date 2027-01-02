//! Dynamic piece scheduler: one piece at a time per machine, live progress, fault isolation,
//! end-game hedging from the machine that will finish last, and clean Ctrl-C shutdown.

use super::machine::{Cancel, Machine, PieceFail, PieceJob};
use super::parts::Parts;
use super::plan::{MachineStat, Piece, Progress};
use super::signal;
use crate::answer::Answer;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const MAX_FAILURES: usize = 2;

struct WorkerState {
    machine: Machine,
    alive: bool,
    busy: Option<usize>, // active run_id
    failures: usize,
    frames_done: usize,
    seconds: f32,
}

impl WorkerState {
    fn spf(&self) -> Option<f32> {
        (self.frames_done > 0 && self.seconds > 0.0).then(|| self.seconds / self.frames_done as f32)
    }
}

struct ActiveRun {
    worker: usize,
    piece: usize,
    frames_done: usize,
    started: Instant,
    tmp: PathBuf,
    cancel: Cancel,
    cancelled: bool,
}

enum Event {
    Frame { run_id: usize, count: usize },
    Done { run_id: usize, res: Result<f32, PieceFail> },
}

pub struct ScheduleResult {
    pub stats: Vec<MachineStat>,
}

/// Render all unfinished `pieces` across `machines`, writing each atomically into `parts`.
#[allow(clippy::too_many_arguments)]
pub fn schedule(
    machines: Vec<Machine>,
    pieces: &[Piece],
    jobs: &[PieceJob],
    already_done: &[bool],
    parts: &Parts,
    all_frames: usize,
    start: Instant,
    answer: &Answer,
) -> Result<ScheduleResult, String> {
    let resumed_frames: usize = pieces.iter().zip(already_done).filter(|(_, d)| **d).map(|(p, _)| p.len()).sum();
    let mut done_pieces = already_done.to_vec();
    let mut pending: VecDeque<usize> = (0..pieces.len()).filter(|&i| !done_pieces[i]).collect();
    let mut remaining = pending.len();
    let mut workers: Vec<WorkerState> = machines
        .into_iter()
        .map(|machine| WorkerState { machine, alive: true, busy: None, failures: 0, frames_done: 0, seconds: 0.0 })
        .collect();

    if remaining == 0 {
        return Ok(ScheduleResult { stats: stats_of(&workers) });
    }
    if workers.is_empty() {
        return Err(format!("no machines available; finished pieces kept in {}", parts.dir.display()));
    }

    let mut progress = Progress::new(resumed_frames, all_frames);
    let mut active: HashMap<usize, ActiveRun> = HashMap::new();
    let mut next_run_id = 0usize;
    let mut last_failed_by: HashMap<usize, usize> = HashMap::new();
    let (tx, rx) = mpsc::channel::<Event>();

    std::thread::scope(|scope| {
        let stop_all = |active: &mut HashMap<usize, ActiveRun>| {
            for run in active.values_mut() {
                run.cancelled = true;
                run.cancel.stop();
            }
        };

        while remaining > 0 {
            if signal::stopped() {
                stop_all(&mut active);
                return Err(format!("interrupted; finished pieces kept in {}", parts.dir.display()));
            }

            // Launch pieces on any idle, alive machine.
            for w_idx in 0..workers.len() {
                if !workers[w_idx].alive || workers[w_idx].busy.is_some() {
                    continue;
                }
                let piece_idx = if !pending.is_empty() {
                    pick_pending(&mut pending, w_idx, &last_failed_by)
                } else {
                    pick_hedge(w_idx, pieces, &done_pieces, &active, &workers)
                };
                let Some(piece_idx) = piece_idx else { continue };

                let run_id = next_run_id;
                next_run_id += 1;
                let tmp = parts.temp_path(run_id, &pieces[piece_idx]);
                match workers[w_idx].machine.start(&pieces[piece_idx], &jobs[piece_idx], &tmp) {
                    Ok(running) => {
                        let cancel = running.cancel.clone();
                        workers[w_idx].busy = Some(run_id);
                        active.insert(
                            run_id,
                            ActiveRun { worker: w_idx, piece: piece_idx, frames_done: 0, started: Instant::now(), tmp, cancel, cancelled: false },
                        );
                        let tx_run = tx.clone();
                        scope.spawn(move || {
                            let res = running.wait(|count| {
                                let _ = tx_run.send(Event::Frame { run_id, count });
                            });
                            let _ = tx_run.send(Event::Done { run_id, res });
                        });
                    }
                    Err(e) => {
                        workers[w_idx].alive = false;
                        answer.remark(format!("{}: left out ({e})", workers[w_idx].machine.name));
                        if !done_pieces[piece_idx] && !is_in_flight(piece_idx, &active) {
                            pending.push_front(piece_idx);
                        }
                    }
                }
            }

            if active.is_empty() {
                if remaining == 0 {
                    break;
                }
                if workers.iter().all(|w| !w.alive) {
                    return Err(format!("no machines left; finished pieces kept in {}", parts.dir.display()));
                }
            }

            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(Event::Frame { run_id, count }) => {
                    if let Some(run) = active.get_mut(&run_id) {
                        run.frames_done = run.frames_done.max(count.min(pieces[run.piece].len()));
                    }
                    maybe_tell(&mut progress, pieces, &done_pieces, &active, &workers, start, answer);
                }
                Ok(Event::Done { run_id, res }) => {
                    let Some(run) = active.remove(&run_id) else { continue };
                    workers[run.worker].busy = None;
                    if run.cancelled || signal::stopped() {
                        let _ = std::fs::remove_file(&run.tmp);
                        if signal::stopped() {
                            stop_all(&mut active);
                            return Err(format!("interrupted; finished pieces kept in {}", parts.dir.display()));
                        }
                        continue;
                    }
                    match res {
                        Ok(elapsed) => {
                            if done_pieces[run.piece] {
                                let _ = std::fs::remove_file(&run.tmp);
                                continue;
                            }
                            if let Err(e) = parts.commit(&run.tmp, &pieces[run.piece]) {
                                let _ = std::fs::remove_file(&run.tmp);
                                stop_all(&mut active);
                                return Err(e);
                            }
                            done_pieces[run.piece] = true;
                            remaining -= 1;
                            workers[run.worker].frames_done += pieces[run.piece].len();
                            workers[run.worker].seconds += elapsed;
                            // Cancel any speculative duplicate copies of this piece.
                            for other in active.values_mut() {
                                if other.piece == run.piece && !other.cancelled {
                                    other.cancelled = true;
                                    other.cancel.stop();
                                }
                            }
                            maybe_tell(&mut progress, pieces, &done_pieces, &active, &workers, start, answer);
                        }
                        Err(fail) => {
                            let _ = std::fs::remove_file(&run.tmp);
                            if done_pieces[run.piece] {
                                continue;
                            }
                            // A foreground Ctrl-C can kill ssh (exit 255) moments before our signal arrives.
                            if fail.dead {
                                std::thread::sleep(Duration::from_millis(20));
                                if signal::stopped() {
                                    stop_all(&mut active);
                                    return Err(format!("interrupted; finished pieces kept in {}", parts.dir.display()));
                                }
                            }
                            workers[run.worker].failures += 1;
                            last_failed_by.insert(run.piece, run.worker);
                            if fail.dead || workers[run.worker].failures >= MAX_FAILURES {
                                workers[run.worker].alive = false;
                                answer.remark(format!("{}: left out ({})", workers[run.worker].machine.name, fail.reason));
                            } else {
                                answer.remark(format!("{}: piece {} failed ({}), retrying", workers[run.worker].machine.name, run.piece + 1, fail.reason));
                            }
                            if !is_in_flight(run.piece, &active) && !pending.contains(&run.piece) {
                                pending.push_front(run.piece);
                            }
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    maybe_tell(&mut progress, pieces, &done_pieces, &active, &workers, start, answer);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }

        stop_all(&mut active);
        Ok(ScheduleResult { stats: stats_of(&workers) })
    })
}

fn pick_pending(pending: &mut VecDeque<usize>, worker: usize, last_failed_by: &HashMap<usize, usize>) -> Option<usize> {
    if let Some(pos) = pending.iter().position(|p| last_failed_by.get(p) != Some(&worker)) {
        pending.remove(pos)
    } else {
        pending.pop_front()
    }
}

fn is_in_flight(piece: usize, active: &HashMap<usize, ActiveRun>) -> bool {
    active.values().any(|r| r.piece == piece && !r.cancelled)
}

/// Choose the unfinished in-flight piece expected to finish last so an idle machine can take it over.
fn pick_hedge(
    idle_worker: usize,
    pieces: &[Piece],
    done: &[bool],
    active: &HashMap<usize, ActiveRun>,
    workers: &[WorkerState],
) -> Option<usize> {
    let global_spf = global_spf(workers);
    // Group active non-cancelled runs by piece; a piece's expected finish time is the min across its runs.
    let mut best_rem: HashMap<usize, f32> = HashMap::new();
    for run in active.values().filter(|r| !r.cancelled && !done[r.piece]) {
        let total = pieces[run.piece].len();
        let elapsed = run.started.elapsed().as_secs_f32();
        let rem = if run.frames_done > 0 && run.frames_done < total {
            (elapsed / run.frames_done as f32) * (total - run.frames_done) as f32
        } else if let Some(spf) = workers[run.worker].spf().or(global_spf) {
            (spf * total as f32 - elapsed).max(0.1)
        } else {
            total as f32 * 10.0 - elapsed.min(total as f32 * 5.0)
        };
        best_rem.entry(run.piece).and_modify(|e| *e = e.min(rem)).or_insert(rem);
    }
    best_rem
        .into_iter()
        .filter(|(p, _)| !active.values().any(|r| r.piece == *p && r.worker == idle_worker && !r.cancelled))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(p, _)| p)
}

fn global_spf(workers: &[WorkerState]) -> Option<f32> {
    let mut rates: Vec<f32> = workers.iter().filter_map(WorkerState::spf).collect();
    if rates.is_empty() {
        return None;
    }
    rates.sort_by(f32::total_cmp);
    Some(rates[rates.len() / 2])
}

fn maybe_tell(
    progress: &mut Progress,
    pieces: &[Piece],
    done_pieces: &[bool],
    active: &HashMap<usize, ActiveRun>,
    workers: &[WorkerState],
    start: Instant,
    answer: &Answer,
) {
    let mut done_frames: usize = pieces.iter().zip(done_pieces).filter(|(_, d)| **d).map(|(p, _)| p.len()).sum();
    let mut inflight: HashMap<usize, usize> = HashMap::new();
    for run in active.values().filter(|r| !r.cancelled && !done_pieces[r.piece]) {
        inflight.entry(run.piece).and_modify(|n| *n = (*n).max(run.frames_done)).or_insert(run.frames_done);
    }
    done_frames += inflight.values().sum::<usize>();
    let hosts: Vec<&str> = workers.iter().filter(|w| w.alive).map(|w| w.machine.name.as_str()).collect();
    if let Some(line) = progress.after(done_frames, start.elapsed().as_secs_f32(), &hosts) {
        answer.progress(line);
    }
}

fn stats_of(workers: &[WorkerState]) -> Vec<MachineStat> {
    workers
        .iter()
        .map(|w| MachineStat { name: w.machine.name.clone(), frames: w.frames_done, seconds: w.seconds, alive: w.alive })
        .collect()
}
