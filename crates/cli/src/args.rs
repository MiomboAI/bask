//! Command line: `em COMMAND FILE --key value`. What is not understood is an
//! error, never passed over.

use em_render::Settings;
use std::collections::HashMap;

#[derive(Debug)]
pub struct Args {
    pub command: String,
    pub file: String,
    opts: HashMap<String, String>,
}

const SWITCHES: &[&str] = &["draft", "raw", "refs", "alone", "apart"];

/// Options with a value, what that looks like, and whether a text does.
const OPTIONS: &[(&str, &str, fn(&str) -> bool)] = &[
    ("o", "a file", |_| true),
    ("only", "names, as mug,honey", |_| true),
    ("shot", "a number", |v| number(v).is_some()),
    ("spp", ".25, .5, .75 or a whole number", |v| number(v).is_some_and(Settings::can_have)),
    ("passes", "a number", |v| number(v).is_some()),
    ("zoom", "how much larger, or that and a place, as 5,-.6,.5", |v| v.split(',').all(|v| number(v).is_some())),
    ("threads", "a number", |v| number(v).is_some()),
    ("at", "seconds, as 1.5,4", |v| v.split(',').all(|v| number(v).is_some())),
    ("frames", "a number, or two as 0..24", |v| range(v).is_some()),
    ("size", "a width, or both as 1280x720", |v| size(v).is_some()),
];

fn number(v: &str) -> Option<f32> {
    v.trim().trim_end_matches('s').parse().ok()
}

fn range(v: &str) -> Option<(usize, usize)> {
    let end = |v: &str, open| if v.is_empty() { Some(open) } else { v.parse().ok() };
    match v.split_once("..") {
        Some((a, b)) => Some((end(a, 0)?, end(b, usize::MAX)?)),
        None => v.parse().ok().map(|a: usize| (a, a + 1)),
    }
}

/// Width, and height if it is given.
fn size(v: &str) -> Option<(usize, Option<usize>)> {
    match v.split_once('x') {
        Some((w, h)) => Some((w.parse().ok()?, Some(h.parse().ok()?))),
        None => Some((v.parse().ok()?, None)),
    }
}

impl Args {
    pub fn parse(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
        let command = it.next().unwrap_or_default();
        let (mut file, mut opts) = (String::new(), HashMap::new());
        while let Some(a) = it.next() {
            let Some(k) = a.strip_prefix("--").or(a.strip_prefix('-')) else {
                if !file.is_empty() {
                    return Err(format!("one file at a time: {file} or {a}"));
                }
                file = a;
                continue;
            };
            if SWITCHES.contains(&k) {
                opts.insert(k.to_string(), String::new());
                continue;
            }
            let (_, what, fits) = OPTIONS.iter().find(|o| o.0 == k).ok_or_else(|| {
                let all: Vec<&str> = OPTIONS.iter().map(|o| o.0).chain(SWITCHES.iter().copied()).collect();
                format!("there is no option {a}, only {}", all.join(" "))
            })?;
            let v = it.next().filter(|v| fits(v)).ok_or_else(|| format!("{a} takes {what}"))?;
            opts.insert(k.to_string(), v);
        }
        Ok(Args { command, file, opts })
    }

    pub fn get(&self, k: &str) -> Option<&str> {
        self.opts.get(k).map(|s| s.as_str())
    }
    pub fn on(&self, k: &str) -> bool {
        self.opts.contains_key(k)
    }
    pub fn num(&self, k: &str) -> Option<f32> {
        self.get(k).and_then(number)
    }
    /// `A..B` or a single value.
    pub fn range(&self, k: &str) -> Option<(usize, usize)> {
        self.get(k).and_then(range)
    }
    pub fn list(&self, k: &str) -> Option<Vec<f32>> {
        Some(self.get(k)?.split(',').filter_map(number).collect())
    }
    /// Picture size: `W` keeps the film's shape, `WxH` sets both.
    pub fn size(&self, film: (usize, usize)) -> (usize, usize) {
        let (w, h) = self.get("size").and_then(size).unwrap_or((film.0, Some(film.1)));
        (w & !1, h.unwrap_or(w * film.1 / film.0) & !1)
    }
    pub fn source(&self) -> Result<String, String> {
        std::fs::read_to_string(&self.file).map_err(|e| format!("{}: {e}", self.file))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Args, String> {
        Args::parse(line.split(' ').map(String::from))
    }

    #[test]
    fn options_are_read() {
        let a = parse("render a.em --size 1280 --frames 4..8 --apart -o a.mp4 --at 1.5s,4").unwrap();
        assert_eq!((a.command.as_str(), a.file.as_str(), a.get("o")), ("render", "a.em", Some("a.mp4")));
        assert_eq!((a.size((1920, 1080)), a.range("frames"), a.on("apart")), ((1280, 720), Some((4, 8)), true));
        assert_eq!((a.list("at"), a.on("raw"), a.num("spp")), (Some(vec![1.5, 4.0]), false, None));
        assert_eq!(parse("render a.em --size 640x640 --frames 7..").unwrap().size((1920, 1080)), (640, 640));
    }

    #[test]
    fn what_is_not_understood_is_an_error() {
        for (line, about) in [
            ("render a.em --samples 4", "no option --samples"),
            ("render a.em --frames 4,8", "0..24"),
            ("render a.em --spp", "--spp takes .25, .5, .75 or a whole number"),
            ("render a.em --spp 1.5", "--spp takes .25, .5, .75 or a whole number"),
            ("render a.em --size big", "1280x720"),
            ("render a.em b.em", "one file"),
        ] {
            let e = parse(line).expect_err(line);
            assert!(e.contains(about), "{line}: {e}");
        }
    }
}
