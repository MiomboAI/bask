//! What the client sends. It is read while an answer is being worked out, so that this can
//! be called off, and so that the end of the input is the end of everything.

use super::child::Work;
use crate::json::Json;
use crate::reader::parse;
use std::collections::VecDeque;
use std::io::{BufRead, Read};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// Bytes of one message, far more than any film has.
const LONGEST: u64 = 4_000_000;
/// What has been asked for before the end may take so long.
const GRACE: Duration = Duration::from_secs(1);

/// A message, or why it is none.
pub type Message = Result<Json, String>;

#[derive(Default)]
pub struct Line {
    state: Mutex<State>,
    news: Condvar,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Message>,
    closed: bool,
    /// What is being answered: who asked, what works on it, and whether anybody still wants it.
    now: Json,
    work: Option<Work>,
    off: bool,
}

impl State {
    fn stop(&mut self) {
        self.off = true;
        if let Some(work) = &self.work {
            work.stop();
        }
    }
}

impl Line {
    /// Take in all there is, to the end.
    pub fn read(&self, mut from: impl BufRead) {
        while let Some(message) = message(&mut from) {
            let mut state = self.state.lock().unwrap();
            match &message {
                Ok(m) if m.get("method").and_then(Json::text) == Some("notifications/cancelled") => {
                    let Some(id) = m.get("params").and_then(|p| p.get("requestId")) else { continue };
                    state.waiting.retain(|w| !w.as_ref().is_ok_and(|w| w.get("id") == Some(id)));
                    if state.now == *id {
                        state.stop();
                    }
                }
                _ => state.waiting.push_back(message),
            }
            self.news.notify_all();
        }
        let mut state = self.state.lock().unwrap();
        state.closed = true;
        self.news.notify_all();
        let busy = |s: &mut State| s.now != Json::Null || !s.waiting.is_empty();
        let (mut state, _) = self.news.wait_timeout_while(state, GRACE, busy).unwrap();
        state.waiting.clear();
        state.stop();
    }

    /// The next message, once there is one. None at the end.
    pub fn next(&self) -> Option<Message> {
        let mut state = self.state.lock().unwrap();
        (state.now, state.work, state.off) = (Json::Null, None, false);
        self.news.notify_all();
        let mut state = self.news.wait_while(state, |s| s.waiting.is_empty() && !s.closed).unwrap();
        let message = state.waiting.pop_front()?;
        state.now = message.as_ref().ok().and_then(|m| m.get("id")).cloned().unwrap_or(Json::Null);
        Some(message)
    }

    /// Whether what is being answered has not been called off.
    pub fn wanted(&self) -> bool {
        !self.state.lock().unwrap().off
    }

    /// This is at work on the answer.
    pub fn works(&self, work: Work) {
        let mut state = self.state.lock().unwrap();
        state.work = Some(work);
        if state.off {
            state.stop();
        }
    }
}

/// The next line that is not empty.
fn message(from: &mut impl BufRead) -> Option<Message> {
    loop {
        let mut bytes = vec![];
        if from.take(LONGEST).read_until(b'\n', &mut bytes).ok()? == 0 {
            return None;
        }
        if bytes.len() as u64 == LONGEST && !bytes.ends_with(b"\n") {
            from.skip_until(b'\n').ok()?;
            return Some(Err(format!("longer than {LONGEST} bytes")));
        }
        match std::str::from_utf8(&bytes) {
            Ok(text) if text.trim().is_empty() => {}
            Ok(text) => return Some(parse(text)),
            Err(_) => return Some(Err("no UTF-8".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_called_off_is_not_answered() {
        let line = Line::default();
        let sent = "{\"id\":1}\n\nbad\n{\"id\":\"2\"}\n{\"method\":\"notifications/cancelled\",\"params\":{\"requestId\":\"2\"}}\n{\"method\":\"notifications/cancelled\"}\n{\"id\":3}";
        std::thread::scope(|s| {
            s.spawn(|| line.read(sent.as_bytes()));
            let got: Vec<Option<Json>> = std::iter::from_fn(|| {
                std::thread::sleep(Duration::from_millis(50));
                line.next()
            })
            .map(|m| m.ok()?.get("id").cloned())
            .collect();
            assert_eq!(got, [Some(1.into()), None, Some(3.into())]);
        });
    }

    #[test]
    fn a_long_line_is_passed_over() {
        let sent = format!("{}\n1\n", "x".repeat(LONGEST as usize + 5));
        let mut from = sent.as_bytes();
        assert!(message(&mut from).unwrap().unwrap_err().contains("longer"));
        assert_eq!(message(&mut from), Some(Ok(Json::Number(1.0))));
        assert_eq!(message(&mut from), None);
        assert_eq!(message(&mut &b"\xff\n"[..]), Some(Err("no UTF-8".into())));
    }
}
