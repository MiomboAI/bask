//! Command line: `em COMMAND FILE --key value`, read by the table in
//! `commands`. What is not understood is an error, never passed over.

use crate::commands::{find, Command};
use crate::example;
use em_base::V3;
use em_paint::Side;
use em_render::Settings;
use std::collections::HashMap;
use std::io::ErrorKind;
use std::ops::RangeInclusive;
use std::path::Path;

#[derive(Debug)]
pub struct Args {
    pub command: &'static Command,
    /// What stands without a dash: a film, or names.
    pub words: Vec<String>,
    opts: HashMap<&'static str, String>,
}

/// What the value of an option looks like.
#[derive(Debug)]
pub struct Form {
    /// Stands for it where the option is explained.
    pub sign: &'static str,
    /// The same in words, for those who wrote something else.
    pub like: &'static str,
    pub fits: fn(&str) -> bool,
}

pub const FILE: Form = Form { sign: "FILE", like: "a file", fits: |_| true };
pub const PICTURE: Form = Form { sign: "FILE", like: "a file that ends in .png", fits: |v| ends(v, "png") };
pub const SOUND: Form = Form { sign: "FILE", like: "a file that ends in .wav", fits: |v| ends(v, "wav") };
pub const NAME: Form = Form { sign: "NAME", like: "a name, as mug", fits: |_| true };
pub const NAMES: Form = Form { sign: "A,B,..", like: "names, as mug,honey", fits: |_| true };
pub const HOSTS: Form = Form { sign: "A,B,..", like: "machine names, as studio,attic,here", fits: crate::share::valid_hosts };
pub const WHOLE: Form = Form { sign: "N", like: "a whole number, 1 or more", fits: |v| v.parse::<u32>().is_ok_and(|n| n > 0) };
pub const PATHS: Form = Form { sign: "N", like: ".25, .5, .75 or a whole number", fits: |v| number(v).is_some_and(Settings::can_have) };
pub const PART: Form = Form { sign: "K[,X,Y]", like: "how much larger, or that and a place, as 5,-.6,.5", fits: |v| list(v).is_some_and(|k| k[0] > 0.0 && k.len() < 4) };
pub const SECOND: Form = Form { sign: "T", like: "seconds, as 1.5", fits: |v| number(v).is_some() };
pub const SECONDS: Form = Form { sign: "T,T,..", like: "seconds, as 1.5,4", fits: |v| list(v).is_some() };
pub const FRAMES: Form = Form { sign: "A..B", like: "a number, or two as 0..24", fits: |v| range(v).is_some() };
pub const HEIGHT: Form = Form { sign: "H", like: "a height, as 3cm or 4.5mm", fits: |v| length(v).is_some() };
pub const SIDE: Form = Form { sign: "SIDE", like: "front, right, back, left, top, bottom or corner", fits: |v| Side::named(v).is_some() };
pub const PLANE: Form = Form { sign: "X[,H]", like: "x, y or z, or that and a place, as y,3cm", fits: |v| plane(v).is_some() };
pub const SIZE: Form = Form { sign: "W[xH]", like: "a width from 16 to 8192, or both sides as 1280x720", fits: |v| size(v).is_some() };

/// Pixels along one side of a picture.
const PIXELS: RangeInclusive<usize> = 16..=8192;

/// Whoever writes another ending expects another kind of file. None at all promises nothing.
fn ends(file: &str, ending: &str) -> bool {
    Path::new(file).extension().is_none_or(|e| e.eq_ignore_ascii_case(ending))
}

fn number(v: &str) -> Option<f32> {
    v.trim().trim_end_matches('s').parse().ok().filter(|v: &f32| v.is_finite())
}

/// Centimetres, as in a film, if no other unit stands behind it.
fn length(v: &str) -> Option<f32> {
    let units = [("mm", 0.1), ("cm", 1.0), ("m", 100.0), ("", 1.0)];
    let (v, unit) = units.iter().find_map(|(u, k)| Some((v.trim().strip_suffix(u)?, k)))?;
    v.parse().ok().map(|v: f32| v * unit).filter(|v| v.is_finite())
}

/// The axis that a plane stands on, and where on it.
fn plane(v: &str) -> Option<(V3, Option<f32>)> {
    let (axis, at) = v.split_once(',').map_or((v, None), |(a, at)| (a, Some(at)));
    let axis = [("x", V3::X), ("y", V3::Y), ("z", V3::Z)].into_iter().find(|a| a.0 == axis)?.1;
    Some((axis, at.map(|at| length(at).ok_or(())).transpose().ok()?))
}

fn list(v: &str) -> Option<Vec<f32>> {
    v.split(',').map(number).collect()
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
    let side = |v: &str| v.parse().ok().filter(|n| PIXELS.contains(n));
    match v.split_once('x') {
        Some((w, h)) => Some((side(w)?, Some(side(h)?))),
        None => Some((side(v)?, None)),
    }
}

impl Args {
    /// Read a command line. Asked for help anywhere on it, that is what is
    /// given, about the command it names.
    pub fn parse(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
        let asks = |a: &str| ["--help", "-help", "-h", "-?"].contains(&a);
        let help = |about: Option<&str>| Ok(Args { command: find("help")?, words: about.map(String::from).into_iter().collect(), opts: HashMap::new() });
        let command = match it.next() {
            Some(c) if !asks(&c) => find(&c)?,
            _ => return help(None),
        };
        let mut args = Args { command, words: vec![], opts: HashMap::new() };
        while let Some(a) = it.next() {
            if asks(&a) {
                return help(Some(command.name));
            }
            let Some(k) = a.strip_prefix("--").or(a.strip_prefix('-')) else {
                args.words.push(a);
                continue;
            };
            let (k, given) = k.split_once('=').map_or((k, None), |(k, v)| (k, Some(v.to_string())));
            let option = command.option(k).ok_or_else(|| command.lacks(k))?;
            let v = match (&option.value, given) {
                (None, None) => String::new(),
                (None, Some(_)) => return Err(format!("{} takes no value", option.flag())),
                (Some(form), given) => given.or_else(|| it.next()).filter(|v| (form.fits)(v)).ok_or_else(|| format!("{} takes {}", option.flag(), form.like))?,
            };
            if args.opts.insert(option.name, v).is_some() {
                return Err(format!("{} is given twice", option.flag()));
            }
        }
        command.takes(&args.words)?;
        Ok(args)
    }

    /// The film or the name a command is about, empty if it may do without.
    pub fn file(&self) -> &str {
        self.words.first().map_or("", |w| w)
    }
    /// What an option is set to, or what holds if it is not given.
    pub fn get(&self, k: &str) -> Option<&str> {
        self.opts.get(k).map(|s| s.as_str()).or_else(|| self.command.option(k)?.default)
    }
    pub fn on(&self, k: &str) -> bool {
        self.opts.contains_key(k)
    }
    pub fn num(&self, k: &str) -> Option<f32> {
        self.get(k).and_then(number)
    }
    /// A length in centimetres.
    pub fn length(&self, k: &str) -> Option<f32> {
        self.get(k).and_then(length)
    }
    /// An axis, and a place on it in centimetres if one is given.
    pub fn plane(&self, k: &str) -> Option<(V3, Option<f32>)> {
        self.get(k).and_then(plane)
    }
    /// `A..B` or a single value.
    pub fn range(&self, k: &str) -> Option<(usize, usize)> {
        self.get(k).and_then(range)
    }
    pub fn list(&self, k: &str) -> Option<Vec<f32>> {
        self.get(k).and_then(list)
    }
    /// Picture size: `W` keeps the film's shape, `WxH` sets both.
    pub fn size(&self, film: (usize, usize)) -> (usize, usize) {
        let (w, h) = self.get("size").and_then(size).unwrap_or((film.0, Some(film.1)));
        // A strip is never thinner than video can be.
        (w & !1, (h.unwrap_or(w * film.1 / film.0) & !1).max(2))
    }
    pub fn source(&self) -> Result<String, String> {
        let bytes = std::fs::read(self.file()).map_err(|e| {
            let hint = if e.kind() == ErrorKind::NotFound { example::hint(self.file()) } else { String::new() };
            format!("{}: {e}{hint}", self.file())
        })?;
        text(&bytes).ok_or_else(|| format!("{}: this is not text", self.file()))
    }
}

/// What a file says. PowerShell puts a mark before a text, and writes two bytes
/// for a letter when it is told no better.
fn text(bytes: &[u8]) -> Option<String> {
    let wide = |letter: fn([u8; 2]) -> u16| String::from_utf16(&bytes[2..].chunks_exact(2).map(|b| letter([b[0], b[1]])).collect::<Vec<_>>()).ok();
    match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8(rest.into()).ok(),
        _ => String::from_utf8(bytes.into()).ok(),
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
        let a = parse("render a.em --size 1280 --frames 4..8 --apart -o a.mp4").unwrap();
        assert_eq!((a.command.name, a.file(), a.get("o")), ("render", "a.em", Some("a.mp4")));
        assert_eq!((a.size((1920, 1080)), a.range("frames"), a.on("apart")), ((1280, 720), Some((4, 8)), true));
        assert_eq!((a.on("draft"), a.num("spp")), (false, None));
        assert_eq!(parse("render a.em --size=640x640 --frames 7..").unwrap().size((1920, 1080)), (640, 640));
        assert_eq!(parse("look a.em --size 33").unwrap().size((4000, 100)), (32, 2));
        assert_eq!(parse("look --at 1.5s,4 a.em").unwrap().list("at"), Some(vec![1.5, 4.0]));
        assert_eq!(parse("words mug glazed").unwrap().words, ["mug", "glazed"]);
        assert_eq!(["3cm", "30mm", ".03m", "3", "-1cm"].map(|h| parse(&format!("save a.em a.svg --cut {h}")).unwrap().length("cut")), [3.0, 3.0, 3.0, 3.0, -1.0].map(Some));
        for (cut, at) in [("y", None), ("y,3cm", Some(3.0)), ("y,30mm", Some(3.0)), ("y,-.03m", Some(-3.0)), ("y,3", Some(3.0))] {
            assert_eq!(parse(&format!("look a.em --cut {cut}")).unwrap().plane("cut"), Some((V3::Y, at)), "{cut}");
        }
    }

    #[test]
    fn without_an_option_its_default_holds() {
        let a = parse("look a.em").unwrap();
        assert_eq!((a.num("spp"), a.get("o"), a.get("size"), a.on("spp")), (Some(24.0), Some("look.png"), None, false));
        assert_eq!(parse("look a.em --spp 2 -o b.png").unwrap().num("spp"), Some(2.0));
    }

    /// A picture is always a PNG and a sound a WAV: under another name nobody could open them.
    #[test]
    fn a_file_is_what_its_name_says() {
        for line in ["look a.em -o b.jpg", "light study -o b.exr", "hear a.em -o b.mp3"] {
            assert!(parse(line).unwrap_err().contains("that ends in ."), "{line}");
        }
        for line in ["look a.em -o b.PNG", "look a.em -o ../b", "hear a.em -o b.wav"] {
            assert!(parse(line).is_ok(), "{line}");
        }
    }

    #[test]
    fn a_film_may_be_written_on_any_system() {
        let film = "// Käse\r\nmug\r\n";
        let marked = [&[0xef, 0xbb, 0xbf], film.as_bytes()].concat();
        let wide = |mark: [u8; 2], letter: fn(u16) -> [u8; 2]| mark.into_iter().chain(film.encode_utf16().flat_map(letter)).collect::<Vec<u8>>();
        for bytes in [film.into(), marked, wide([0xff, 0xfe], u16::to_le_bytes), wide([0xfe, 0xff], u16::to_be_bytes)] {
            assert_eq!(text(&bytes).as_deref(), Some(film));
        }
        assert_eq!(text(&[0x89, 0x50, 0x4e, 0x47]), None);
        // Lines may end as they do on Windows.
        let film = |end: &str| em_lang::Film::compile(&["table oak", "  mug with coffee 85%", "shot 2s on mug close"].join(end)).unwrap();
        assert_eq!((film("\r\n").shots.len(), film("\r\n").frames(0)), (film("\n").shots.len(), film("\n").frames(0)));
    }

    #[test]
    fn help_is_given_wherever_it_is_asked_for() {
        for (line, about) in [("--help", ""), ("-h", ""), ("help", ""), ("look --help", "look"), ("look a.em --raw -h", "look"), ("help look", "look")] {
            let a = parse(line).unwrap();
            assert_eq!((a.command.name, a.file()), ("help", about), "{line}");
        }
        assert_eq!(Args::parse(std::iter::empty()).unwrap().command.name, "help");
    }

    #[test]
    fn what_is_not_understood_is_an_error() {
        for (line, about) in [
            ("render a.em --samples 4", "em render does not know --samples, only"),
            // An option of another command would be without effect.
            ("look a.em --draft", "em look does not know --draft, only --at"),
            ("card --size 640", "em card has no options"),
            ("render a.em --frames 4,8", "0..24"),
            ("render a.em --spp", "--spp takes .25, .5, .75 or a whole number"),
            ("render a.em --spp 1.5", "--spp takes .25, .5, .75 or a whole number"),
            ("render a.em --size big", "1280x720"),
            ("save a.em a.svg --cut deep", "--cut takes a height, as 3cm or 4.5mm"),
            ("render a.em --size 0", "from 16 to 8192"),
            ("look a.em --size 640x99999", "from 16 to 8192"),
            ("look a.em --zoom 0", "--zoom takes how much larger"),
            ("look a.em --at 1,,2", "--at takes seconds"),
            ("look a.em --at nan", "--at takes seconds"),
            ("look a.em --cut 3cm", "--cut takes x, y or z, or that and a place, as y,3cm"),
            ("look a.em --from behind", "--from takes front, right, back, left, top, bottom or corner"),
            ("look a.em --raw --spp 4 --raw", "--raw is given twice"),
            ("render a.em --draft=1", "--draft takes no value"),
            ("render a.em --shot 1.5", "--shot takes a whole number"),
            ("render a.em b.em", "one FILE: a.em or b.em"),
            ("render", "em render needs a FILE, as in: em render "),
            ("save a.em", "em save needs a FILE and an OUT, as in: em save "),
            ("save a.em b.glb --at 1,2", "--at takes seconds, as 1.5"),
            ("lok a.em", "no command 'lok' (did you mean look?)"),
            ("a.em", "em help lists"),
        ] {
            let e = parse(line).expect_err(line);
            assert!(e.contains(about), "{line}: {e}");
        }
    }
}
