//! `em` as a program of its own for one answer. A mistake in it or too little memory ends
//! that answer, and the server goes on.

use super::line::Line;
use crate::json::Json;
use crate::reader::parse;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Nobody waits longer for an answer. A film that is rendered may take its time.
const PATIENCE: Duration = Duration::from_secs(300);
/// Lines of its last words that are kept.
const LAST: usize = 4;

/// Somebody who can be stopped from elsewhere.
#[derive(Clone)]
pub struct Work(Arc<Mutex<Child>>);

impl Work {
    pub fn stop(&self) {
        // If it has ended by itself there is nothing to stop.
        let _ = self.0.lock().unwrap().kill();
    }
}

/// How `em` is started.
pub struct Em {
    pub program: PathBuf,
    /// Where it works, so that files have short names.
    pub folder: PathBuf,
}

pub struct Running {
    pub work: Work,
    pub began: Instant,
    says: Receiver<Vec<u8>>,
    said: Option<Vec<u8>>,
    last: Arc<Mutex<VecDeque<String>>>,
    listens: JoinHandle<()>,
}

impl Em {
    pub fn start(&self, words: &[String]) -> Result<Running, String> {
        let mut command = Command::new(&self.program);
        command.args(words).current_dir(&self.folder).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|e| format!("cannot start em: {e}"))?;
        let (mut out, err) = (child.stdout.take().expect("piped"), child.stderr.take().expect("piped"));
        let (tell, says) = channel();
        std::thread::spawn(move || {
            let mut all = vec![];
            // What came before it broke off is not an answer, and is seen to be none.
            let _ = out.read_to_end(&mut all);
            let _ = tell.send(all);
        });
        let last = Arc::new(Mutex::new(VecDeque::new()));
        let keeps = last.clone();
        let listens = std::thread::spawn(move || {
            // How to find a mistake in `em` is of no use to who reads this.
            let tells = |l: &Vec<u8>| !l.is_empty() && !l.starts_with(b"note: ");
            for line in BufReader::new(err).split(b'\n').map_while(Result::ok).filter(tells) {
                let mut last = keeps.lock().unwrap();
                last.push_back(String::from_utf8_lossy(&line).into_owned());
                if last.len() > LAST {
                    last.pop_front();
                }
            }
        });
        Ok(Running { work: Work(Arc::new(Mutex::new(child))), began: Instant::now(), says, said: None, last, listens })
    }

    /// Its whole answer to a command line.
    pub fn text(&self, words: &[String], line: &Line) -> Result<(i32, String), String> {
        let mut running = self.start(words)?;
        line.works(running.work.clone());
        if !running.ends_within(PATIENCE) {
            running.work.stop();
            return Err(format!("em {} took more than {} s and was stopped", words[0], PATIENCE.as_secs()));
        }
        running.end(&words[0])
    }

    pub fn json(&self, mut words: Vec<String>, line: &Line) -> Result<Json, String> {
        words.push("--json".into());
        let (_, text) = self.text(&words, line)?;
        parse(&text).map_err(|e| format!("em {} gave no answer: {e}", words[0]))
    }
}

impl Running {
    pub fn ends_within(&mut self, time: Duration) -> bool {
        self.said = self.said.take().or_else(|| self.says.recv_timeout(time).ok());
        self.said.is_some()
    }

    /// What it told last of how far it is.
    pub fn progress(&self) -> Option<String> {
        self.last.lock().unwrap().back().cloned()
    }

    /// The number it ended with and its answer, or how it broke off.
    pub fn end(mut self, name: &str) -> Result<(i32, String), String> {
        let said = self.said.take().or_else(|| self.says.recv().ok()).unwrap_or_default();
        let status = self.work.0.lock().unwrap().wait().map_err(|e| e.to_string())?;
        let _ = self.listens.join();
        let text = String::from_utf8_lossy(&said).into_owned();
        // Any other number, and none at all, is not what `em` ends with by itself.
        match status.code() {
            Some(code @ 0..=3) => Ok((code, text)),
            _ => {
                let last: Vec<String> = self.last.lock().unwrap().drain(..).collect();
                Err(format!("em {name} broke off ({status}): {}", last.join(" ")))
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// Another program in its place.
    fn ends(script: &str) -> Result<(i32, String), String> {
        let em = Em { program: "sh".into(), folder: "/".into() };
        em.text(&["-c".into(), script.into()], &Line::default())
    }

    #[test]
    fn what_breaks_off_is_an_error() {
        assert_eq!(ends("echo well; exit 3"), Ok((3, "well\n".into())));
        for (script, says) in [("echo half; echo no memory >&2; kill -9 $$", "no memory"), ("echo half; exit 101", "101")] {
            let e = ends(script).unwrap_err();
            assert!(e.contains(says), "{e}");
        }
    }

    #[test]
    fn what_works_can_be_stopped() {
        let em = Em { program: "sh".into(), folder: "/".into() };
        let mut running = em.start(&["-c".into(), "echo one >&2; exec sleep 60".into()]).unwrap();
        assert!(!running.ends_within(Duration::from_millis(300)));
        assert_eq!(running.progress().as_deref(), Some("one"));
        running.work.stop();
        assert!(running.end("sleep").is_err());
    }
}
