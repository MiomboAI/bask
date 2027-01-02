//! Machine discovery, safe SSH transport, binary/film upload, cross-arch parity check,
//! and piece execution for both `here` and remote hosts.

use super::pack::{self, Header};
use super::plan::Piece;
use em_base::simd::BUILT_FOR;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PROVEN: &str = "x86-64 with AVX2";
const MAX_HOST_LEN: usize = 253;
const INSTALL_LINE: &str = "curl -fsSL https://raw.githubusercontent.com/MiomboAI/bask/main/install.sh | sh";

/// Whether a single host name uses only safe characters and does not start with `-`.
pub fn valid_host(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_HOST_LEN
        && !name.starts_with('-')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'@'))
}

/// Whether a comma-separated `--on` list contains only valid host names.
pub fn valid_hosts(list: &str) -> bool {
    !list.is_empty() && list.split(',').all(valid_host)
}

/// Parse and deduplicate `--on` host names, preserving order.
pub fn parse_hosts(list: &str) -> Result<Vec<String>, String> {
    if !valid_hosts(list) {
        return Err("machine names use letters, digits, '.', '-', '_', '@' and must not start with '-'".into());
    }
    let mut hosts = vec![];
    for h in list.split(',') {
        if !hosts.iter().any(|seen| seen == h) {
            hosts.push(h.to_string());
        }
    }
    Ok(hosts)
}

/// Local version identity for remote caching (`VERSION-COMMIT`) and exact `--version` matching.
#[derive(Clone, Debug)]
pub struct Identity {
    /// Directory tag inside `~/.cache/bask/<tag>/em`.
    pub tag: String,
    /// Prefix before `, built for ` printed by `em --version`.
    pub prefix: String,
    /// Full `em --version` text.
    pub full: String,
    /// Local `BUILT_FOR.0` string.
    pub built_for: String,
    /// Path to our own executable.
    pub exe: PathBuf,
    /// Normalized local `(os, arch)` for deciding if `exe` can be copied directly.
    pub platform: (String, String),
}

impl Identity {
    pub fn current() -> Result<Identity, String> {
        let exe = std::env::current_exe().map_err(|e| format!("cannot find myself: {e}"))?;
        let commit = option_env!("EM_COMMIT").and_then(|c| c.get(..7));
        let prefix = match commit {
            Some(c) => format!("em {} of commit {c}", env!("CARGO_PKG_VERSION")),
            None => format!("em {}", env!("CARGO_PKG_VERSION")),
        };
        let tag = match commit {
            Some(c) if c.bytes().all(|b| b.is_ascii_alphanumeric()) => format!("{}-{c}", env!("CARGO_PKG_VERSION")),
            _ => {
                let hash = hash_file(&exe)?;
                format!("{}-{:08x}", env!("CARGO_PKG_VERSION"), hash & 0xffff_ffff)
            }
        };
        let built_for = BUILT_FOR.0.to_string();
        let full = format!("{prefix}, built for {built_for}");
        let platform = (norm_os(std::env::consts::OS), norm_arch(std::env::consts::ARCH));
        Ok(Identity { tag, prefix, full, built_for, exe, platform })
    }

    pub fn note_version(&self) -> String {
        format!("{} [{}]", self.full, self.tag)
    }
}

fn hash_file(path: &Path) -> Result<u64, String> {
    let mut file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hasher = pack::Hasher::default();
    let mut buf = [0u8; 64 << 10];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finish())
}

fn norm_os(os: &str) -> String {
    match os.to_ascii_lowercase().as_str() {
        "linux" => "linux".into(),
        "macos" | "darwin" => "darwin".into(),
        other => other.into(),
    }
}

fn norm_arch(arch: &str) -> String {
    match arch.to_ascii_lowercase().as_str() {
        "x86_64" | "amd64" => "x86_64".into(),
        "aarch64" | "arm64" => "arm64".into(),
        other => other.into(),
    }
}

/// If `line` is an `em --version` output matching `prefix`, returns its `built_for` description.
pub fn match_version(line: &str, prefix: &str) -> Option<String> {
    let trimmed = line.trim();
    let (head, built) = trimmed.split_once(", built for ")?;
    (head == prefix).then(|| built.trim().to_string())
}

fn needs_probe(local_built: &str, remote_built: &str) -> bool {
    !(local_built == PROVEN && remote_built == PROVEN)
}

#[derive(Clone, Debug)]
pub enum Kind {
    Here { exe: PathBuf, film_file: PathBuf },
    Remote { host: String, em_cmd: String, run_id: String },
}

#[derive(Clone, Debug)]
pub struct Machine {
    pub name: String,
    pub kind: Kind,
}

#[derive(Clone, Debug)]
pub struct PieceJob {
    pub shot: usize,
    pub start: usize,
    pub end: usize,
    pub w: usize,
    pub h: usize,
    pub deep: bool,
    pub spp_arg: Option<String>,
    pub draft: bool,
    pub threads: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct ProbeSpec {
    pub shot: usize,
    pub frame: usize,
    pub deep: bool,
    pub w: usize,
    pub h: usize,
}

/// Builds an `ssh` command wrapping `inner` in a single `sh -c '...'` argument so OpenSSH and
/// any remote login shell (`sh`, `bash`, `zsh`, `fish`, `csh`) pass it verbatim to POSIX `sh`.
fn ssh_command(host: &str, inner: &str) -> Command {
    debug_assert!(!inner.contains('\''), "remote script must never contain single quotes");
    let wrapped = format!("sh -c '{inner}'");
    let mut cmd = Command::new("ssh");
    cmd.args([
        "-T",
        "-o", "BatchMode=yes",
        "-o", "ConnectTimeout=10",
        "-o", "ServerAliveInterval=15",
        "-o", "ServerAliveCountMax=3",
        "--",
        host,
        &wrapped,
    ]);
    cmd
}

/// Prepare one machine (`here` or remote over `ssh`), installing `em` if needed, uploading
/// `film.em` into `~/.cache/bask/work/<run_id>/`, and verifying cross-arch parity when unproven.
#[allow(clippy::too_many_arguments)]
pub fn prepare(
    name: &str,
    id: &Identity,
    run_id: &str,
    film_file: &Path,
    film_text: &str,
    probe: Option<&ProbeSpec>,
    local_probe: &dyn Fn() -> Result<Vec<u8>, String>,
    threads: Option<usize>,
) -> Result<Machine, String> {
    if name == "here" {
        return Ok(Machine {
            name: "here".into(),
            kind: Kind::Here { exe: id.exe.clone(), film_file: film_file.to_path_buf() },
        });
    }
    let tag = &id.tag;
    let probe_script = format!(
        "printf \"\\nU %s %s\\n\" \"$(uname -s)\" \"$(uname -m)\"; \
         c=\"$HOME/.cache/bask/{tag}/em\"; \
         if [ -x \"$c\" ]; then printf \"C \"; \"$c\" --version 2>&1 || true; fi; \
         if command -v em >/dev/null 2>&1; then printf \"P \"; em --version 2>&1 || true; fi; \
         if [ -x \"$HOME/.local/bin/em\" ]; then printf \"L \"; \"$HOME/.local/bin/em\" --version 2>&1 || true; fi; \
         if [ -x \"$HOME/.cargo/bin/em\" ]; then printf \"G \"; \"$HOME/.cargo/bin/em\" --version 2>&1 || true; fi"
    );
    let out = ssh_command(name, &probe_script)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{name}: cannot run ssh ({e})"))?;
    if !out.status.success() {
        let err = first_line(&out.stderr);
        let why = if err.is_empty() { format!("ssh exited with {}", out.status) } else { err };
        return Err(format!("{name}: unreachable ({why}), left out"));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (mut os, mut arch, mut cached_ver) = (String::new(), String::new(), None);
    let mut installed: Vec<(&str, String)> = vec![];
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("U ") {
            let mut it = rest.split_whitespace();
            os = it.next().map(norm_os).unwrap_or_default();
            arch = it.next().map(norm_arch).unwrap_or_default();
        } else if let Some(rest) = line.strip_prefix("C ") {
            cached_ver = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("P ") {
            installed.push(("em", rest.trim().to_string()));
        } else if let Some(rest) = line.strip_prefix("L ") {
            installed.push(("\"$HOME/.local/bin/em\"", rest.trim().to_string()));
        } else if let Some(rest) = line.strip_prefix("G ") {
            installed.push(("\"$HOME/.cargo/bin/em\"", rest.trim().to_string()));
        }
    }
    if os.is_empty() || arch.is_empty() {
        return Err(format!("{name}: could not read system type over ssh, left out"));
    }

    let find_installed = || -> Option<(String, String)> {
        installed.iter().find_map(|(cmd, ver)| match_version(ver, &id.prefix).map(|built| ((*cmd).to_string(), built)))
    };
    let cached_cmd = format!("\"$HOME/.cache/bask/{tag}/em\"");
    let (em_cmd, built_for) = if let Some(built) = cached_ver.as_deref().and_then(|v| match_version(v, &id.prefix)) {
        (cached_cmd, built)
    } else if (os.as_str(), arch.as_str()) == (id.platform.0.as_str(), id.platform.1.as_str()) {
        match copy_em(name, id) {
            Ok(built) => (cached_cmd, built),
            Err(copy_err) => match find_installed() {
                Some(found) => found,
                None => return Err(explain_copy_error(name, &copy_err)),
            },
        }
    } else if let Some(found) = find_installed() {
        found
    } else {
        let found = installed.first().map(|(_, v)| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("none");
        return Err(format!("{name}: left out ({os}/{arch} has {found}, need {}); install it there: {INSTALL_LINE}", id.prefix));
    };

    upload_film(name, run_id, film_text)?;
    let machine = Machine {
        name: name.to_string(),
        kind: Kind::Remote { host: name.to_string(), em_cmd, run_id: run_id.to_string() },
    };

    if let Some(spec) = probe.filter(|_| needs_probe(&id.built_for, &built_for)) {
        let want = local_probe()?;
        let got = run_probe(&machine, spec, threads)?;
        if got != want {
            machine.cleanup();
            return Err(format!("{name}: left out, test frame differs from here ({built_for} vs {})", id.built_for));
        }
    }
    Ok(machine)
}

fn copy_em(host: &str, id: &Identity) -> Result<String, String> {
    let tag = &id.tag;
    let script = format!(
        "d=\"$HOME/.cache/bask/{tag}\"; mkdir -p \"$d\" && t=\"$d/em.tmp.$$\" && cat > \"$t\" && chmod 755 \"$t\" && \
         {{ \"$t\" --version && mv -f \"$t\" \"$d/em\" || {{ rc=$?; rm -f \"$t\"; exit \"$rc\"; }}; }}"
    );
    let mut child = ssh_command(host, &script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start ssh: {e}"))?;
    let mut stdin = child.stdin.take().expect("piped");
    let mut src = File::open(&id.exe).map_err(|e| format!("cannot read local em: {e}"))?;
    let copy_res = std::io::copy(&mut src, &mut stdin);
    drop(stdin);
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err_all = String::from_utf8_lossy(&out.stderr);
        let fallback = copy_res.err().map(|e| e.to_string()).unwrap_or_else(|| format!("exit {}", out.status));
        return Err(if err_all.trim().is_empty() { fallback } else { err_all.into_owned() });
    }
    let ver = String::from_utf8_lossy(&out.stdout);
    ver.lines()
        .find_map(|l| match_version(l, &id.prefix))
        .ok_or_else(|| format!("copied em reported '{}'", first_line(&out.stdout)))
}

fn explain_copy_error(name: &str, err: &str) -> String {
    if is_older_system(err) {
        format!("{name}: its system is older than this program needs; use the published one: {INSTALL_LINE}")
    } else if err.contains("AVX2") {
        format!("{name}: its processor lacks AVX2; build it there with RUSTFLAGS=\"-C target-cpu=native\"")
    } else {
        let one = err.lines().find(|l| !l.trim().is_empty()).unwrap_or(err).trim();
        format!("{name}: left out ({one}); use the published one: {INSTALL_LINE}")
    }
}

fn is_older_system(err: &str) -> bool {
    ["GLIBC_", "GLIBCXX_", "libc.so", "libstdc++", "kernel too old", "ld-linux"]
        .iter()
        .any(|needle| err.contains(needle))
}

fn upload_film(host: &str, run_id: &str, text: &str) -> Result<(), String> {
    let script = format!("d=\"$HOME/.cache/bask/work/{run_id}\"; mkdir -p \"$d\" && cat > \"$d/film.em\"");
    let mut child = ssh_command(host, &script)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{host}: cannot upload film ({e})"))?;
    let mut stdin = child.stdin.take().expect("piped");
    let _ = stdin.write_all(text.as_bytes());
    drop(stdin);
    let out = child.wait_with_output().map_err(|e| format!("{host}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{host}: could not upload film ({}), left out", first_line(&out.stderr)));
    }
    Ok(())
}

pub fn run_probe(machine: &Machine, spec: &ProbeSpec, threads: Option<usize>) -> Result<Vec<u8>, String> {
    let tmp = std::env::temp_dir().join(format!("em-probe-{}-{}.em{}", std::process::id(), machine.name, if spec.deep { 16 } else { 8 }));
    let job = PieceJob {
        shot: spec.shot,
        start: spec.frame,
        end: spec.frame + 1,
        w: spec.w,
        h: spec.h,
        deep: spec.deep,
        spp_arg: Some("1".into()),
        draft: false,
        threads,
    };
    let piece = Piece { index: 999_999, shot: spec.shot, frames: spec.frame..spec.frame + 1 };
    let started = machine.start(&piece, &job, &tmp)?;
    let res = started.wait(|_| ());
    if let Err(fail) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{}: test frame failed ({}), left out", machine.name, fail.reason));
    }
    let hdr = Header { w: spec.w, h: spec.h, deep: spec.deep, count: 1 };
    let mut frame = vec![];
    let read = pack::stream_file(&tmp, hdr, |raw| {
        frame = raw.to_vec();
        Ok(())
    });
    let _ = std::fs::remove_file(&tmp);
    read.map_err(|e| format!("{}: test frame unreadable ({e}), left out", machine.name))?;
    Ok(frame)
}

/// Handle allowing the coordinator to cancel an in-flight local or remote piece cleanly.
#[derive(Clone)]
pub struct Cancel {
    inner: Arc<Mutex<CancelInner>>,
}

struct CancelInner {
    remote_stdin: Option<ChildStdin>,
    child: Option<Arc<Mutex<Child>>>,
    is_remote: bool,
    stopped: bool,
}

impl Cancel {
    /// Stop this piece run: on remote, wake the stdin-EOF watchdog so ONLY that remote `em` PID is
    /// killed; on local, kill the child directly.
    pub fn stop(&self) {
        let (stdin, child, is_remote) = {
            let mut g = self.inner.lock().unwrap();
            if g.stopped {
                return;
            }
            g.stopped = true;
            (g.remote_stdin.take(), g.child.clone(), g.is_remote)
        };
        if is_remote {
            if let Some(mut s) = stdin {
                let _ = s.write_all(b"stop\n");
                let _ = s.flush();
                drop(s);
            }
            // Fallback in case the SSH transport itself is wedged.
            if let Some(c) = child {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(2));
                    let _ = c.lock().unwrap().kill();
                });
            }
        } else if let Some(c) = child {
            let _ = c.lock().unwrap().kill();
        }
    }
}

pub struct PieceFail {
    pub reason: String,
    /// True when the machine/transport itself died (e.g. SSH exit 255).
    pub dead: bool,
}

pub struct RunningPiece {
    pub cancel: Cancel,
    child: Arc<Mutex<Child>>,
    stdout: Option<std::process::ChildStdout>,
    stderr: std::process::ChildStderr,
    tmp_path: PathBuf,
    header: Header,
    is_remote: bool,
    started: Instant,
}

impl Machine {
    pub fn start(&self, piece: &Piece, job: &PieceJob, tmp_path: &Path) -> Result<RunningPiece, String> {
        let header = Header { w: job.w, h: job.h, deep: job.deep, count: piece.len() };
        match &self.kind {
            Kind::Here { exe, film_file } => {
                let mut cmd = Command::new(exe);
                cmd.args(["render"])
                    .arg(film_file)
                    .args(["--shot", &(job.shot + 1).to_string()])
                    .args(["--frames", &format!("{}..{}", job.start, job.end)])
                    .args(["--size", &format!("{}x{}", job.w, job.h)])
                    .arg("-o")
                    .arg(tmp_path);
                if job.draft {
                    cmd.arg("--draft");
                } else if let Some(spp) = &job.spp_arg {
                    cmd.args(["--spp", spp]);
                }
                if let Some(t) = job.threads {
                    cmd.args(["--threads", &t.to_string()]);
                }
                cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
                let mut child = cmd.spawn().map_err(|e| format!("cannot start local em: {e}"))?;
                let stderr = child.stderr.take().expect("piped");
                let child = Arc::new(Mutex::new(child));
                let cancel = Cancel {
                    inner: Arc::new(Mutex::new(CancelInner { remote_stdin: None, child: Some(child.clone()), is_remote: false, stopped: false })),
                };
                Ok(RunningPiece { cancel, child, stdout: None, stderr, tmp_path: tmp_path.to_path_buf(), header, is_remote: false, started: Instant::now() })
            }
            Kind::Remote { host, em_cmd, run_id } => {
                let ext = if job.deep { "em16" } else { "em8" };
                let mut extra = String::new();
                if job.draft {
                    extra.push_str(" --draft");
                } else if let Some(spp) = &job.spp_arg {
                    extra.push_str(&format!(" --spp {spp}"));
                }
                if let Some(t) = job.threads {
                    extra.push_str(&format!(" --threads {t}"));
                }
                let idx = piece.index;
                let script = format!(
                    "exec 3<&0; d=\"$HOME/.cache/bask/work/{run_id}\"; out=\"$d/p{idx}.$$.{ext}\"; \
                     trap \"rm -f \\\"$out\\\"\" EXIT; \
                     nice -n 10 {em_cmd} render \"$d/film.em\" --shot {} --frames {}..{} --size {}x{}{extra} -o \"$out\" </dev/null 3<&- & \
                     pid=$!; \
                     (IFS= read -r _ <&3 || true; kill -TERM \"$pid\" 2>/dev/null || true; sleep 1; kill -KILL \"$pid\" 2>/dev/null || true) >/dev/null 2>&1 & \
                     w=$!; wait \"$pid\"; rc=$?; kill \"$w\" 2>/dev/null || true; exec 3<&-; \
                     [ \"$rc\" -eq 0 ] && cat \"$out\"; exit \"$rc\"",
                    job.shot + 1, job.start, job.end, job.w, job.h
                );
                let mut child = ssh_command(host, &script)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .map_err(|e| format!("{host}: cannot start ssh: {e}"))?;
                let stdin = child.stdin.take();
                let stdout = child.stdout.take();
                let stderr = child.stderr.take().expect("piped");
                let child = Arc::new(Mutex::new(child));
                let cancel = Cancel {
                    inner: Arc::new(Mutex::new(CancelInner { remote_stdin: stdin, child: Some(child.clone()), is_remote: true, stopped: false })),
                };
                Ok(RunningPiece { cancel, child, stdout, stderr, tmp_path: tmp_path.to_path_buf(), header, is_remote: true, started: Instant::now() })
            }
        }
    }

    pub fn cleanup(&self) {
        if let Kind::Remote { host, run_id, .. } = &self.kind {
            let script = format!("rm -rf \"$HOME/.cache/bask/work/{run_id}\"");
            let wrapped = format!("sh -c '{script}'");
            let _ = Command::new("ssh")
                .args(["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=2", "--", host, &wrapped])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

impl RunningPiece {
    /// Stream stdout (for remote) into `tmp_path`, read stderr progress live, and verify the piece.
    pub fn wait(mut self, mut on_frame: impl FnMut(usize) + Send) -> Result<f32, PieceFail> {
        let stderr = self.stderr;
        let last_err = Arc::new(Mutex::new(Vec::<String>::new()));
        let keep_err = last_err.clone();
        let err_thread = std::thread::scope(|s| {
            let reader = s.spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if let Some(n) = line.strip_prefix("part-frame ").and_then(|v| v.trim().parse::<usize>().ok()) {
                        on_frame(n);
                    } else if !line.trim().is_empty() {
                        let mut g = keep_err.lock().unwrap();
                        g.push(line);
                        if g.len() > 4 {
                            g.remove(0);
                        }
                    }
                }
            });
            let stream_err = if let Some(mut stdout) = self.stdout.take() {
                match File::create(&self.tmp_path) {
                    Ok(f) => {
                        let mut out = BufWriter::new(f);
                        pack::copy_from_magic(&mut stdout, &mut out).err()
                    }
                    Err(e) => Some(e.to_string()),
                }
            } else {
                None
            };
            let _ = reader.join();
            stream_err
        });
        // Close remote stdin so ssh exits cleanly if it hasn't already.
        {
            let mut g = self.cancel.inner.lock().unwrap();
            g.remote_stdin.take();
        }
        let status = loop {
            match self.child.lock().unwrap().try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(e) => return Err(PieceFail { reason: e.to_string(), dead: self.is_remote }),
            }
        };
        let elapsed = self.started.elapsed().as_secs_f32();
        if !status.success() {
            let code = status.code();
            let dead = self.is_remote && code == Some(255);
            let msg = last_err.lock().unwrap().join("; ");
            let reason = if !msg.is_empty() { msg } else if let Some(c) = code { format!("exit {c}") } else { format!("{status}") };
            return Err(PieceFail { reason, dead });
        }
        if let Some(e) = err_thread {
            return Err(PieceFail { reason: e, dead: false });
        }
        pack::verify_file(&self.tmp_path, self.header).map_err(|reason| PieceFail { reason, dead: false })?;
        Ok(elapsed)
    }
}

fn first_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_validation_blocks_options_and_shell_metacharacters() {
        for ok in ["here", "studio", "attic.local", "user@192.0.2.5", "a_b-1.2", "studio,attic,here"] {
            assert!(valid_hosts(ok), "should accept {ok}");
        }
        for bad in [
            "",
            "-oProxyCommand=x",
            "here,-oProxyCommand=x",
            "studio,,attic",
            "studio;id",
            "studio$(id)",
            "studio attic",
            "studio/foo",
            "studio'x",
        ] {
            assert!(!valid_hosts(bad), "should reject {bad}");
        }
        assert_eq!(parse_hosts("studio,here,studio").unwrap(), ["studio", "here"]);
    }

    #[test]
    fn version_matching_and_probe_policy() {
        assert_eq!(match_version("em 0.3.1 of commit 1234567, built for arm64\n", "em 0.3.1 of commit 1234567"), Some("arm64".into()));
        assert_eq!(match_version("em 0.3.0 of commit 1234567, built for x86-64 with AVX2", "em 0.3.1 of commit 1234567"), None);
        assert!(!needs_probe("x86-64 with AVX2", "x86-64 with AVX2"));
        assert!(needs_probe("x86-64 with AVX2", "arm64"));
        assert!(needs_probe("x86-64 with AVX2", "x86-64 without AVX2"));
    }

    #[test]
    fn older_glibc_copy_error_suggests_published_install() {
        let msg = explain_copy_error("attic", "/opt/bask/em: /lib/x86_64-linux-gnu/libc.so.6: version `GLIBC_2.41' not found\n");
        assert!(msg.starts_with("attic: its system is older than this program needs; use the published one: curl -fsSL "), "{msg}");
        assert!(msg.ends_with("install.sh | sh") && !msg.contains('\n'), "{msg}");
    }
}
