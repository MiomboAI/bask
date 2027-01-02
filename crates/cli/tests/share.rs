//! No-network end-to-end tests for `em render --on`, using a fake `ssh` script first in `PATH`
//! that runs each remote command with its own folder as `HOME` (and without `ffmpeg`).

#![cfg(unix)]

mod program;

use program::{em, said};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

struct FakeNet {
    root: PathBuf,
    bin: PathBuf,
    remote_path: PathBuf,
    hooks: PathBuf,
}

impl FakeNet {
    fn new(name: &str) -> FakeNet {
        let root = std::env::temp_dir().join(format!("em-share-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let bin = root.join("bin");
        let remote_path = root.join("remote-bin");
        let hooks = root.join("hooks");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&remote_path).unwrap();
        fs::create_dir_all(&hooks).unwrap();
        fs::create_dir_all(root.join("homes")).unwrap();

        // Populate a remote PATH containing standard POSIX tools and explicitly NO `ffmpeg`.
        for tool in ["sh", "uname", "mkdir", "cat", "chmod", "mv", "rm", "kill", "sleep", "printf", "head", "dd", "tr", "sed", "nice"] {
            if let Some(src) = find_on_path(tool) {
                let _ = std::os::unix::fs::symlink(src, remote_path.join(tool));
            }
        }

        let ssh = bin.join("ssh");
        let script = r#"#!/bin/sh
set -eu
while [ $# -gt 0 ]; do
  case "$1" in
    --) shift; break ;;
    -o) shift 2 ;;
    -*) shift ;;
    *) break ;;
  esac
done
host="$1"
shift
root="$FAKE_SSH_ROOT"
home="$root/homes/$host"
mkdir -p "$home"
printf '%s: %s\n' "$host" "$*" >> "$root/log.txt"
if [ -x "$root/hooks/$host" ]; then
  HOME="$home" FAKE_SSH_HOST="$host" FAKE_SSH_ROOT="$root" exec "$root/hooks/$host" "$@"
fi
export HOME="$home"
if [ -n "${FAKE_REMOTE_PATH:-}" ]; then
  export PATH="$FAKE_REMOTE_PATH"
fi
exec sh -c "$*"
"#;
        write_exec(&ssh, script);
        FakeNet { root, bin, remote_path, hooks }
    }

    fn hook(&self, host: &str, body: &str) {
        write_exec(&self.hooks.join(host), body);
    }

    fn path_env(&self) -> String {
        let orig = std::env::var("PATH").unwrap_or_default();
        format!("{}:{orig}", self.bin.display())
    }

    fn cmd(&self) -> Command {
        let mut c = em();
        c.env("PATH", self.path_env())
            .env("FAKE_SSH_ROOT", &self.root)
            .env("FAKE_REMOTE_PATH", &self.remote_path)
            .env("EM_THREADS", "2");
        c
    }

    fn log(&self) -> String {
        fs::read_to_string(self.root.join("log.txt")).unwrap_or_default()
    }
}

impl Drop for FakeNet {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn write_exec(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn find_on_path(tool: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(tool)).find(|p| p.is_file())
}

fn video_stream(mp4: &Path) -> Vec<u8> {
    let out = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-i"])
        .arg(mp4)
        .args(["-map", "0:v", "-c:v", "copy", "-f", "rawvideo", "-"])
        .output()
        .expect("ffmpeg extracts video stream");
    assert!(out.status.success(), "ffmpeg failed: {}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

fn has_audio_stream(video: &Path) -> bool {
    let out = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-i"])
        .arg(video)
        .args(["-map", "0:a", "-f", "null", "-"])
        .output()
        .expect("ffmpeg checks audio");
    out.status.success()
}

fn assert_ok(out: &Output, label: &str) {
    assert!(
        out.status.success(),
        "{label} failed ({:?})\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn unsafe_host_names_are_refused() {
    let net = FakeNet::new("unsafe");
    let film = net.root.join("a.em");
    fs::write(&film, "ball 5 red\nlight left\nvoid\nshot 1s\n").unwrap();
    for bad in ["-oProxyCommand=x", "here,-oProxyCommand=x", "alpha;id", "alpha$(id)", "alpha/beta", ""] {
        let out = net
            .cmd()
            .args(["render"])
            .arg(&film)
            .args(["--on", bad, "--size", "48", "--spp", ".25", "-o"])
            .arg(net.root.join("out.mp4"))
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "bad host '{bad}' should exit 2: {:?}", out.status);
    }
    assert!(net.log().is_empty(), "ssh must never be invoked for invalid hosts: {}", net.log());
}

#[test]
fn two_machines_match_single_run_byte_for_byte_and_report_json() {
    let net = FakeNet::new("two");
    let film = net.root.join("secret_movie_title.em");
    fs::write(&film, "sky clear\nbox 60 1 60 at 0,-1,0\nball 5 red\nshot 2s orbit 25\n").unwrap();
    let single = net.root.join("single.mp4");
    let joined = net.root.join("joined.mp4");

    let one = em()
        .env("EM_THREADS", "2")
        .args(["render"])
        .arg(&film)
        .args(["--size", "48", "--spp", ".25", "-o"])
        .arg(&single)
        .output()
        .unwrap();
    assert_ok(&one, "single render");

    let multi = net
        .cmd()
        .args(["render"])
        .arg(&film)
        .args(["--on", "alpha,beta", "--size", "48", "--spp", ".25", "--json", "-o"])
        .arg(&joined)
        .output()
        .unwrap();
    assert_ok(&multi, "multi render");

    let json = String::from_utf8(multi.stdout).unwrap();
    assert!(json.starts_with(r#"{"end":"good""#) && json.lines().count() == 1, "{json}");
    assert!(json.contains(r#""machines":["#) && json.contains(r#""quicker":"#), "{json}");

    // Every JSON key in the output is documented in `em help json`.
    let (ok_help, help_json) = said(&["help", "json"]);
    assert!(ok_help);
    let explained: Vec<&str> = help_json.split(|c: char| !c.is_alphabetic()).collect();
    let names = json.split("\":").filter_map(|b| b.rsplit('"').next()).filter(|n| n.chars().all(|c| c.is_ascii_lowercase()));
    let missing: Vec<&str> = names.filter(|n| !explained.contains(n)).collect();
    assert!(missing.is_empty(), "undocumented json keys {missing:?} in {json}");

    // Joined picture stream is byte-for-byte identical to the single-machine render.
    assert_eq!(video_stream(&joined), video_stream(&single), "video streams differ");
    assert_eq!(fs::read(&joined).unwrap(), fs::read(&single).unwrap(), "mp4 files differ");
    assert!(!net.root.join("joined.mp4.parts").exists(), "parts folder must be removed when whole");

    // Film name and text never appear in any ssh command line; only `film.em` inside `~/.cache/bask/`.
    let log = net.log();
    assert!(!log.contains("secret_movie_title"), "film filename leaked into ssh command: {log}");
    assert!(!log.contains("orbit 25"), "film text leaked into ssh command: {log}");
    assert!(log.contains("film.em"), "expected film.em in remote commands: {log}");
    assert!(log.contains("nice -n 10 "), "expected remote render under nice -n 10: {log}");
    assert!(net.root.join("homes/alpha/.cache/bask").exists());
    assert!(net.root.join("homes/beta/.cache/bask").exists());
}

#[test]
fn dead_machine_mid_piece_and_mismatched_version_and_arm_mismatch() {
    let net = FakeNet::new("faults");
    let film = net.root.join("film.em");
    fs::write(&film, "sky clear\nbox 60 1 60 at 0,-1,0\nball 5 red\nshot 2s orbit 20\n").unwrap();

    // `flaky` connects and installs fine, then dies mid-piece with SSH exit 255.
    net.hook(
        "flaky",
        r#"#!/bin/sh
case "$*" in
  *" render "*)
    sleep 0.1
    echo "connection lost" >&2
    exit 255
    ;;
esac
export PATH="$FAKE_REMOTE_PATH"
exec sh -c "$*"
"#,
    );

    // `oldbox` is another OS/arch with an older `em` version.
    net.hook(
        "oldbox",
        r#"#!/bin/sh
printf 'U Darwin arm64\nP em 0.2.0 of commit 0000000, built for arm64\n'
"#,
    );

    // `badarm` is arm64 with matching version, but returns a corrupted/different frame on the probe.
    let real_em = env!("CARGO_BIN_EXE_em");
    let badarm_bin = net.root.join("badarm-bin");
    fs::create_dir_all(&badarm_bin).unwrap();
    write_exec(
        &badarm_bin.join("em"),
        &format!(
            r#"#!/bin/sh
if [ "${{1:-}}" = "--version" ]; then
  "{real_em}" --version | sed 's/, built for .*/, built for arm64/'
  exit 0
fi
# Render a different film for the test frame so pixels differ from local.
f="$HOME/other.em"
printf 'ball 5 blue\nlight right\nvoid\nshot 2s\n' > "$f"
shift; shift
exec "{real_em}" render "$f" "$@"
"#
        ),
    );
    net.hook(
        "badarm",
        &format!(
            r#"#!/bin/sh
case "$*" in
  *"uname -s"*)
    printf 'U Linux aarch64\nP '
    "{}/em" --version
    exit 0
    ;;
esac
export PATH="{}:$FAKE_REMOTE_PATH"
exec sh -c "$*"
"#,
            badarm_bin.display(),
            badarm_bin.display()
        ),
    );

    let out_file = net.root.join("faults.mp4");
    let res = net
        .cmd()
        .args(["render"])
        .arg(&film)
        .args(["--on", "good,flaky,oldbox,badarm", "--size", "48", "--spp", ".25", "-o"])
        .arg(&out_file)
        .output()
        .unwrap();
    assert_ok(&res, "render with faulty machines");
    let err = String::from_utf8_lossy(&res.stderr);
    assert!(err.contains("oldbox: left out"), "expected oldbox left out: {err}");
    assert!(err.contains("badarm: left out, test frame differs"), "expected badarm probe rejection: {err}");
    assert!(err.contains("flaky: left out"), "expected flaky left out: {err}");
    assert!(out_file.exists() && !net.root.join("faults.mp4.parts").exists());

    // If all machines are gone, fail and keep `.parts/`.
    let all_dead = net.root.join("dead.mp4");
    let fail = net
        .cmd()
        .args(["render"])
        .arg(&film)
        .args(["--on", "flaky,oldbox", "--size", "48", "--spp", ".25", "-o"])
        .arg(&all_dead)
        .output()
        .unwrap();
    assert!(!fail.status.success(), "must fail when all machines are gone");
    assert!(net.root.join("dead.mp4.parts").exists(), "parts folder must stay when all machines fail");
}

#[test]
fn interrupt_stops_only_remote_em_and_second_run_continues_from_parts() {
    let net = FakeNet::new("resume");
    let film = net.root.join("film.em");
    fs::write(&film, "sky clear\nbox 60 1 60 at 0,-1,0\nball 5 red\nshot 2s orbit 25\n").unwrap();
    let out_file = net.root.join("resumed.mp4");
    let parts_dir = net.root.join("resumed.mp4.parts");

    // Start an unrelated process to verify Ctrl-C never touches anything else on the host.
    let mut bystander = Command::new("sleep").arg("900").spawn().unwrap();

    // `slow` sleeps on the second piece (24..48) so we can interrupt cleanly after piece 0 finishes.
    let marker = net.root.join("piece1_started");
    net.hook(
        "slow",
        &format!(
            r#"#!/bin/sh
export PATH="$FAKE_REMOTE_PATH"
case "$*" in
  *"--frames 24..48"*)
    printf 'started\n' > "{}"
    ;;
esac
exec sh -c "$*"
"#,
            marker.display()
        ),
    );

    // Run on `slow` alone so piece 0 finishes into `.parts/`, then piece 1 starts, then send SIGINT.
    // To make piece 1 reliably in progress when we signal, use a moderate size for piece 1 wait.
    let mut child = net
        .cmd()
        .args(["render"])
        .arg(&film)
        .args(["--on", "slow", "--size", "160", "--spp", "1", "-o"])
        .arg(&out_file)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let piece0 = parts_dir.join("s001_000000_000024.em8");
    let deadline = Instant::now() + Duration::from_secs(300);
    while (!piece0.exists() || !marker.exists()) && Instant::now() < deadline {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(piece0.exists(), "piece 0 should have finished before interrupt");
    assert!(marker.exists(), "piece 1 should have started before interrupt");

    // Send SIGINT to `em` (simulating Ctrl-C).
    let status = Command::new("kill").args(["-INT", &child.id().to_string()]).status().unwrap();
    assert!(status.success());
    let interrupted = child.wait_with_output().unwrap();
    assert!(!interrupted.status.success(), "interrupted render must exit non-zero");
    let int_err = String::from_utf8_lossy(&interrupted.stderr);
    assert!(int_err.contains("interrupted"), "expected interrupted message: {int_err}");
    assert!(!int_err.contains("left out"), "signal stop must not report machine left out: {int_err}");

    // Bystander must still be alive; no remote `em` child for this test dir remains alive; `.parts/` intact.
    assert!(bystander.try_wait().unwrap().is_none(), "bystander process must not be killed");
    let _ = bystander.kill();
    let _ = bystander.wait();
    // Give the remote watcher a brief moment to reap `$pid` if it hadn't already.
    std::thread::sleep(Duration::from_millis(150));
    let slow_home = net.root.join("homes/slow/.cache/bask/work");
    let leftover_em = fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| fs::read(e.path().join("cmdline")).ok())
        .any(|cmd| String::from_utf8_lossy(&cmd).contains(&slow_home.to_string_lossy().to_string()));
    assert!(!leftover_em, "remote em process must be stopped on SIGINT");
    assert!(piece0.exists(), "piece 0 must survive interruption");
    assert!(!out_file.exists(), "output video must not be half-written");

    // Clear ssh log, remove slow hook, and re-run the exact same command -> continues from piece 0!
    let _ = fs::remove_file(net.root.join("log.txt"));
    let _ = fs::remove_file(net.hooks.join("slow"));
    let cont = net
        .cmd()
        .args(["render"])
        .arg(&film)
        .args(["--on", "slow", "--size", "160", "--spp", "1", "-o"])
        .arg(&out_file)
        .output()
        .unwrap();
    assert_ok(&cont, "continued render");
    let err = String::from_utf8_lossy(&cont.stderr);
    assert!(err.contains("continuing: 24 of 48 frames"), "expected resume message: {err}");
    let log2 = net.log();
    assert!(!log2.contains("--frames 0..24"), "piece 0 must not be re-rendered on resume: {log2}");
    assert!(log2.contains("--frames 24..48"), "piece 1 must be rendered on resume: {log2}");
    assert!(!parts_dir.exists(), "parts folder removed once whole");

    // Also test `--on here` alone restarting anew when our note is stale (and keeping any stranger's file).
    let here_out = net.root.join("here.mp4");
    let here_parts = net.root.join("here.mp4.parts");
    fs::create_dir_all(&here_parts).unwrap();
    fs::write(
        here_parts.join("note.json"),
        r#"{"text":"stale","width":48,"height":26,"depth":8,"paths":"0.25","version":"em 0.2.0","shots":[0],"frames":"","pieces":[[0,0,24]],"shot_spp":[]}"#,
    )
    .unwrap();
    fs::write(here_parts.join("s001_000000_000024.em8"), b"old piece").unwrap();
    let here_run = em()
        .env("EM_THREADS", "2")
        .args(["render"])
        .arg(&film)
        .args(["--on", "here", "--size", "48", "--spp", ".25", "-o"])
        .arg(&here_out)
        .output()
        .unwrap();
    assert_ok(&here_run, "--on here after stale parts");
    assert!(here_out.exists() && !here_parts.exists());
}

#[test]
fn never_deletes_stranger_files_in_parts_folder() {
    let net = FakeNet::new("stranger");
    let film = net.root.join("film.em");
    fs::write(&film, "ball 5 red\nlight left\nvoid\nshot .5s\n").unwrap();

    // Case 1: folder without our note.json containing a stranger's file -> refused, untouched.
    let foreign_out = net.root.join("foreign.mp4");
    let foreign_parts = net.root.join("foreign.mp4.parts");
    fs::create_dir_all(&foreign_parts).unwrap();
    let foreign_file = foreign_parts.join("important.txt");
    fs::write(&foreign_file, "do not touch").unwrap();
    let fail = em()
        .env("EM_THREADS", "2")
        .args(["render"])
        .arg(&film)
        .args(["--on", "here", "--size", "32", "--spp", ".25", "-o"])
        .arg(&foreign_out)
        .output()
        .unwrap();
    assert_eq!(fail.status.code(), Some(2), "foreign parts folder must fail with exit 2: {:?}", fail.status);
    let err = String::from_utf8_lossy(&fail.stderr);
    assert!(err.contains("is not from em; move it away or give another -o"), "{err}");
    assert_eq!(fs::read_to_string(&foreign_file).unwrap(), "do not touch");

    // Case 2: folder with our note.json AND a stranger's file -> only our files removed, stranger stays.
    let mixed_out = net.root.join("mixed.mp4");
    let mixed_parts = net.root.join("mixed.mp4.parts");
    fs::create_dir_all(&mixed_parts).unwrap();
    fs::write(
        mixed_parts.join("note.json"),
        r#"{"text":"old","width":32,"height":18,"depth":8,"paths":"0.25","version":"em 0.2.0","shots":[0],"frames":"","pieces":[[0,0,12]],"shot_spp":[]}"#,
    )
    .unwrap();
    fs::write(mixed_parts.join("s001_000000_000012.em8"), b"old piece").unwrap();
    let keep = mixed_parts.join("stranger.txt");
    fs::write(&keep, "keep me").unwrap();
    let ok = em()
        .env("EM_THREADS", "2")
        .args(["render"])
        .arg(&film)
        .args(["--on", "here", "--size", "32", "--spp", ".25", "-o"])
        .arg(&mixed_out)
        .output()
        .unwrap();
    assert_ok(&ok, "render with stranger file inside our parts folder");
    assert!(mixed_out.exists());
    assert_eq!(fs::read_to_string(&keep).unwrap(), "keep me", "stranger file must survive");
    assert!(!mixed_parts.join("note.json").exists(), "our note must be removed");
    assert!(!mixed_parts.join("film.em").exists(), "our film snapshot must be removed");
    assert!(!mixed_parts.join("s001_000000_000012.em8").exists(), "our piece must be removed");
}

#[test]
fn two_shots_with_sound_and_16bit_mov_match_single_run() {
    let net = FakeNet::new("sound");
    let film = net.root.join("two_shots.em");
    fs::write(
        &film,
        "sky clear\nsound rain\nbox 60 1 60 at 0,-1,0\nball 5 red\nshot 1.5s orbit 20\nshot 1.5s push 10%\n",
    )
    .unwrap();
    let single = net.root.join("single.mp4");
    let joined = net.root.join("joined.mp4");

    let r1 = em()
        .env("EM_THREADS", "2")
        .args(["render"])
        .arg(&film)
        .args(["--size", "48", "--spp", ".25", "-o"])
        .arg(&single)
        .output()
        .unwrap();
    assert_ok(&r1, "single two-shot render");

    let r2 = net
        .cmd()
        .args(["render"])
        .arg(&film)
        .args(["--on", "alpha,beta", "--size", "48", "--spp", ".25", "-o"])
        .arg(&joined)
        .output()
        .unwrap();
    assert_ok(&r2, "multi two-shot render");

    assert_eq!(video_stream(&joined), video_stream(&single), "two-shot video streams differ");
    assert!(has_audio_stream(&single) && has_audio_stream(&joined), "sound must be joined");

    // 16-bit `.mov` (prores_ks + pcm_s24le) works without ffmpeg on remote machines.
    let mov = net.root.join("master.mov");
    let r3 = net
        .cmd()
        .args(["render"])
        .arg(&film)
        .args(["--on", "alpha,beta", "--shot", "1", "--frames", "0..8", "--size", "48", "--spp", ".25", "-o"])
        .arg(&mov)
        .output()
        .unwrap();
    assert_ok(&r3, "16-bit mov render");
    assert!(mov.exists() && !net.root.join("master.mov.parts").exists());
}

#[test]
fn idle_machine_takes_over_piece_from_slowest_at_end() {
    let net = FakeNet::new("hedge");
    let film = net.root.join("film.em");
    fs::write(&film, "sky clear\nbox 60 1 60 at 0,-1,0\nball 5 red\nshot 2s orbit 20\n").unwrap();

    // `tortoise` stalls for a quarter of an hour on any render piece; `hare` finishes its own piece and takes over tortoise's.
    net.hook(
        "tortoise",
        r#"#!/bin/sh
export PATH="$FAKE_REMOTE_PATH"
case "$*" in
  *" render "*)
    exec 3<&0
    sleep 900 </dev/null 3<&- &
    pid=$!
    (IFS= read -r _ <&3 || true; kill -TERM "$pid" 2>/dev/null || true) >/dev/null 2>&1 &
    w=$!
    wait "$pid"
    rc=$?
    kill "$w" 2>/dev/null || true
    exit "$rc"
    ;;
esac
exec sh -c "$*"
"#,
    );

    let out_file = net.root.join("hedged.mp4");
    let t0 = Instant::now();
    let res = net
        .cmd()
        .args(["render"])
        .arg(&film)
        .args(["--on", "hare,tortoise", "--size", "48", "--spp", ".25", "-o"])
        .arg(&out_file)
        .output()
        .unwrap();
    assert_ok(&res, "hedged render");
    assert!(t0.elapsed() < Duration::from_secs(450), "hare should have taken over tortoise's stalled piece, took {:?}", t0.elapsed());
    assert!(out_file.exists() && !net.root.join("hedged.mp4.parts").exists());
    // Both pieces should have been logged on `hare`, and tortoise should have been cancelled without failing.
    let log = net.log();
    assert!(log.contains("hare:") && log.contains("--frames 0..24") && log.contains("--frames 24..48"), "{log}");
    let err = String::from_utf8_lossy(&res.stderr);
    assert!(!err.contains("tortoise: left out"), "cancelled hedge must not count as failure: {err}");
    assert!(err.contains("tortoise 0 frames, too slow"), "summary must name hedged-out slow machine: {err}");
}

#[test]
fn editing_film_mid_render_keeps_the_original() {
    let net = FakeNet::new("editmid");
    let film = net.root.join("film.em");
    let orig = "sky clear\nbox 60 1 60 at 0,-1,0\nball 5 red\nshot 2s orbit 25\n";
    let changed = "void\nlight right\nbox 12 12 12 blue\nshot 2s still\n";
    fs::write(&film, orig).unwrap();

    let baseline = net.root.join("orig.mp4");
    let r0 = em()
        .env("EM_THREADS", "2")
        .args(["render"])
        .arg(&film)
        .args(["--size", "128", "--spp", "1", "-o"])
        .arg(&baseline)
        .output()
        .unwrap();
    assert_ok(&r0, "baseline render");

    let out = net.root.join("here.mp4");
    let piece0 = net.root.join("here.mp4.parts/s001_000000_000024.em8");
    let mut child = em()
        .env("EM_THREADS", "2")
        .args(["render"])
        .arg(&film)
        .args(["--on", "here", "--size", "128", "--spp", "1", "-o"])
        .arg(&out)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(300);
    while !piece0.exists() && Instant::now() < deadline {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(piece0.exists(), "piece 0 should have completed before overwriting film.em");
    // Overwrite film.em while piece 1 is rendering on `here`.
    fs::write(&film, changed).unwrap();

    let res = child.wait_with_output().unwrap();
    assert_ok(&res, "--on here after mid-render edit");
    assert_eq!(video_stream(&out), video_stream(&baseline), "mid-render edit leaked into piece 1");
}

#[test]
fn login_greeting_on_stdout_is_skipped_and_old_glibc_gives_install_hint() {
    let net = FakeNet::new("greet");
    let film = net.root.join("film.em");
    fs::write(&film, "sky clear\nbox 60 1 60 at 0,-1,0\nball 5 red\nshot 2s orbit 20\n").unwrap();

    let single = net.root.join("single.mp4");
    assert_ok(
        &em().env("EM_THREADS", "2").args(["render"]).arg(&film).args(["--size", "48", "--spp", ".25", "-o"]).arg(&single).output().unwrap(),
        "single",
    );

    // `chatty` prints a multi-line greeting on stdout for every ssh command.
    net.hook(
        "chatty",
        r#"#!/bin/sh
printf 'Welcome to chatty!\nLast login: Fri Jan 2 06:00:00 2027\n'
export PATH="$FAKE_REMOTE_PATH"
exec sh -c "$*"
"#,
    );

    // `oldlinux` matches OS/arch, receives the binary, then fails `--version` with an older GLIBC error.
    net.hook(
        "oldlinux",
        r#"#!/bin/sh
export PATH="$FAKE_REMOTE_PATH"
case "$*" in
  *"em.tmp."*)
    cat > /dev/null
    echo "/opt/bask/em: /lib/x86_64-linux-gnu/libc.so.6: version 'GLIBC_2.41' not found (required by em)" >&2
    exit 1
    ;;
esac
exec sh -c "$*"
"#,
    );

    let out = net.root.join("greeted.mp4");
    let res = net
        .cmd()
        .args(["render"])
        .arg(&film)
        .args(["--on", "chatty,oldlinux", "--size", "48", "--spp", ".25", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert_ok(&res, "render on chatty + oldlinux");
    let err = String::from_utf8_lossy(&res.stderr);
    assert!(
        err.contains("oldlinux: its system is older than this program needs; use the published one: curl -fsSL https://raw.githubusercontent.com/MiomboAI/bask/main/install.sh | sh"),
        "expected helpful older-system message: {err}"
    );
    assert!(!err.contains("chatty: piece"), "chatty should succeed without retrying: {err}");
    assert_eq!(video_stream(&out), video_stream(&single), "greeted render differs from single");
}
