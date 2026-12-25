//! Command line: `em COMMAND FILE --key value`.

use std::collections::HashMap;

pub struct Args {
    pub command: String,
    pub file: String,
    opts: HashMap<String, String>,
}

const SWITCHES: &[&str] = &["draft", "raw", "refs", "alone"];

impl Args {
    pub fn parse(mut it: impl Iterator<Item = String>) -> Args {
        let command = it.next().unwrap_or_default();
        let (mut file, mut opts) = (String::new(), HashMap::new());
        while let Some(a) = it.next() {
            match a.strip_prefix("--").or(a.strip_prefix('-')) {
                Some(k) if SWITCHES.contains(&k) => {
                    opts.insert(k.to_string(), "1".into());
                }
                Some(k) => {
                    opts.insert(k.to_string(), it.next().unwrap_or_default());
                }
                None => file = a,
            }
        }
        Args { command, file, opts }
    }
    pub fn get(&self, k: &str) -> Option<&str> {
        self.opts.get(k).map(|s| s.as_str())
    }
    pub fn on(&self, k: &str) -> bool {
        self.opts.contains_key(k)
    }
    pub fn num(&self, k: &str) -> Option<f32> {
        self.get(k).and_then(|v| v.trim_end_matches('s').parse().ok())
    }
    /// `A..B` or a single value.
    pub fn range(&self, k: &str) -> Option<(usize, usize)> {
        let v = self.get(k)?;
        match v.split_once("..") {
            Some((a, b)) => Some((a.parse().unwrap_or(0), b.parse().unwrap_or(usize::MAX))),
            None => v.parse().ok().map(|a: usize| (a, a + 1)),
        }
    }
    pub fn list(&self, k: &str) -> Option<Vec<f32>> {
        Some(self.get(k)?.split(',').filter_map(|v| v.trim().parse().ok()).collect())
    }
    /// Picture size: `W` keeps the film's shape, `WxH` sets both.
    pub fn size(&self, film: (usize, usize)) -> (usize, usize) {
        match self.get("size").and_then(|s| s.split_once('x').or(Some((s, "")))) {
            Some((w, h)) => {
                let w: usize = w.parse().unwrap_or(film.0);
                let h = h.parse().unwrap_or(w * film.1 / film.0);
                (w & !1, h & !1)
            }
            None => film,
        }
    }
    pub fn source(&self) -> Result<String, String> {
        std::fs::read_to_string(&self.file).map_err(|e| format!("{}: {e}", self.file))
    }
}
