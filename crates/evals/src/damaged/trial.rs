//! One run of a program that may break, hang or fill the machine.

use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::time::{Duration, Instant};

/// How much a run may take.
#[derive(Copy, Clone, Debug)]
pub struct Limits {
    /// Of a processor.
    pub seconds: usize,
    pub megabytes: usize,
}

/// By the clock a run may take so many times as long: on a busy machine it has
/// to wait for its turn. After that it hangs and does nothing.
const WAITS: usize = 60;

/// How often it is tried if the system ends it, as it does when others have
/// filled the memory of the machine. That says nothing about the film.
const TRIES: usize = 3;

/// How it ended.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum End {
    /// By itself, content or not.
    Content,
    Told,
    /// It took more than it may.
    Endless,
    Full,
    /// By a mistake of its own.
    Broken,
    /// Somebody else ended it, every time.
    Killed,
}

/// Run a program, what it says goes to the file `said`.
pub fn trial(line: &[&str], said: &Path, limits: Limits) -> Result<End, String> {
    let mut ends = (0..TRIES).map(|_| once(line, said, limits));
    ends.find(|e| *e != Ok(End::Killed)).unwrap_or(Ok(End::Killed))
}

fn once(line: &[&str], said: &Path, limits: Limits) -> Result<End, String> {
    let told = |e: std::io::Error| format!("{}: {e}", said.display());
    let out = File::create(said).map_err(told)?;
    // The shell sets the limits and makes way for the program. At a soft limit
    // of time it gets another signal than from those who want its memory.
    let set = "ulimit -c 0; ulimit -v $1; ulimit -S -t $2; shift 2; exec \"$@\"";
    let given = [(limits.megabytes * 1024).to_string(), limits.seconds.to_string()];
    let mut run = Command::new("sh");
    run.args(["-c", set, "sh"]).args(given).args(line).env("EM_THREADS", "1").stdout(out.try_clone().map_err(told)?).stderr(out);
    let (began, mut child) = (Instant::now(), run.spawn().map_err(|e| format!("sh: {e}"))?);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(told)? {
            break status;
        }
        if began.elapsed() > Duration::from_secs((WAITS * limits.seconds) as u64) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(End::Endless);
        }
        std::thread::sleep(Duration::from_millis(3));
    };
    let text = String::from_utf8_lossy(&fs::read(said).map_err(told)?).into_owned();
    Ok(ended(&status, &text))
}

fn ended(status: &ExitStatus, said: &str) -> End {
    // What the system sends to a program that has used up its seconds.
    const XCPU: i32 = 24;
    const KILL: i32 = 9;
    match (status.code(), signal(status)) {
        _ if said.contains("memory allocation of") => End::Full,
        _ if said.contains("panicked at") => End::Broken,
        (Some(0), _) => End::Content,
        (Some(1..=3), _) => End::Told,
        (None, Some(XCPU)) => End::Endless,
        (None, Some(KILL)) => End::Killed,
        _ => End::Broken,
    }
}

#[cfg(unix)]
fn signal(status: &ExitStatus) -> Option<i32> {
    std::os::unix::process::ExitStatusExt::signal(status)
}
#[cfg(not(unix))]
fn signal(_: &ExitStatus) -> Option<i32> {
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn every_end_is_told_from_the_others() {
        let said = std::env::temp_dir().join(format!("trial-{}", std::process::id()));
        for (script, end) in [
            ("exit 0", End::Content),
            ("echo 'film.em:2: no'; exit 1", End::Told),
            ("while :; do :; done", End::Endless),
            ("echo \"thread 'main' panicked at x.rs\" >&2; exit 1", End::Broken),
            ("kill -SEGV $$", End::Broken),
            ("kill -KILL $$", End::Killed),
            ("echo 'memory allocation of 9 bytes failed'; kill -ABRT $$", End::Full),
        ] {
            assert_eq!(trial(&["sh", "-c", script], &said, Limits { seconds: 1, megabytes: 1000 }), Ok(end), "{script}");
        }
        let _ = fs::remove_file(said);
    }
}
