//! The `title` statement: lettering over the picture, set and timed the way
//! a title designer would unless told otherwise.

use crate::args::Cursor;
use crate::ast::{Arg, Cmd, Expr, Span, Unit};
use crate::build::Builder;
use crate::error::{err, Result};
use crate::sizes::{self, Measure};
use crate::letters;
use crate::meant::unknown;
use em_base::{v3, V3};
use em_scene::{Free, Title};
use em_type::{Face, CAPS};

/// White of a lamp-lit page rather than of the bare screen.
const PAPER: V3 = v3(0.90, 0.87, 0.82);
/// Distance from the edges, in picture heights, and the most a line may take
/// of the picture's width.
const MARGIN: f32 = 0.115;
const WIDEST: f32 = 0.84;

pub(crate) const PLACES: &[(&str, [f32; 2])] = &[
    ("center", [0.0, 0.0]),
    ("centre", [0.0, 0.0]),
    ("left", [-1.0, 0.0]),
    ("right", [1.0, 0.0]),
    ("top", [0.0, 1.0]),
    ("high", [0.0, 1.0]),
    ("bottom", [0.0, -1.0]),
    ("low", [0.0, -1.0]),
];
const SIZES: &[(&str, f32)] = &[("small", 0.6), ("large", 1.7), ("big", 1.7), ("huge", 3.0)];
const WEIGHTS: &[(&str, f32)] = &[("light", 0.68), ("bold", 1.6)];
const OTHER: &[&str] = &["serif", "sans", "size", "fade", "track", "on"];

/// All that can be said of a title in words.
pub(crate) fn words() -> impl Iterator<Item = &'static str> {
    PLACES.iter().map(|p| p.0).chain([SIZES, WEIGHTS].into_iter().flatten().map(|s| s.0)).chain(OTHER.iter().copied())
}

/// What an author can say about a title.
struct Wish {
    lines: Vec<String>,
    /// Where it was put, if it was.
    anchor: Option<[f32; 2]>,
    /// Height of the capitals in picture heights, if given, and a factor.
    size: Option<f32>,
    scale: f32,
    weight: f32,
    serif: bool,
    track: Option<f32>,
    color: Option<V3>,
    from: Option<f32>,
    to: Option<f32>,
    fade: f32,
    black: bool,
}

/// Its lines after one another.
pub(crate) fn says(c: &Cmd) -> String {
    let lines = c.args.iter().filter_map(|a| match &a.e {
        Expr::Str(s) => Some(s.as_str()),
        _ => None,
    });
    lines.collect::<Vec<_>>().join(" ")
}

fn find<T: Copy>(table: &[(&str, T)], w: &str) -> Option<T> {
    table.iter().find(|e| e.0 == w).map(|e| e.1)
}

/// Words that take the value after them.
const TAKES: &[&str] = &["size", "fade", "track"];

/// A title on black that belongs to no shot is one of its own, a card: how
/// long it stands, and the statement without that time. Unless told
/// otherwise it stands long enough to be read twice.
pub(crate) fn card(c: &Cmd) -> Option<(f32, Cmd)> {
    let is = |a: &Arg, w: &str| matches!(&a.e, Expr::Name(n) if n == w);
    if !c.args.windows(2).any(|w| is(&w[0], "on") && is(&w[1], "black")) {
        return None;
    }
    let (mut args, mut dur, mut words) = (vec![], None, 0);
    let mut rest = c.args.iter();
    while let Some(a) = rest.next() {
        match &a.e {
            Expr::Num(v, Unit::Time) => {
                dur = Some(*v);
                continue;
            }
            Expr::Range(from, to) => {
                if let (Expr::Num(from, _), Expr::Num(to, _)) = (&**from, &**to) {
                    dur = Some(to - from);
                    continue;
                }
            }
            Expr::Str(s) => words += s.split_whitespace().count(),
            _ => {}
        }
        args.push(a.clone());
        if TAKES.iter().any(|w| is(a, w)) {
            args.extend(rest.next().cloned());
        }
    }
    let read = (1.8 + 0.35 * words as f32).clamp(2.5, 7.0);
    Some((dur.unwrap_or(read), Cmd { args, ..c.clone() }))
}

impl Builder<'_> {
    /// All titles of a shot, `t` seconds into it.
    pub(crate) fn titles(&mut self, all: &[(Cmd, Span)], t: f32, aspect: f32) -> Vec<Title> {
        let mut titles = vec![];
        for (c, at) in all {
            match self.title(c, *at, t, aspect) {
                Ok(t) => titles.push(t),
                Err(e) => self.errors.push(e),
            }
        }
        titles
    }

    /// One title at that moment, for a picture `aspect` times as wide as high.
    fn title(&mut self, c: &Cmd, at: Span, t: f32, aspect: f32) -> Result<Title> {
        let wish = self.wish(c, at)?;
        let dur = self.env.clock.dur;
        let rest = (0.12 * dur).min(0.6);
        let (from, to) = (wish.from.unwrap_or(rest), wish.to.unwrap_or(dur - rest));
        let fade = wish.fade.min(0.4 * (to - from)).max(1e-3);
        // Up from `a` on, gone at `b`.
        let shown = |a: f32, b: f32| {
            let u = ((t - a).min(b - t) / fade).clamp(0.0, 1.0);
            u * u * (3.0 - 2.0 * u)
        };
        // Black comes before the letters and lifts after them if they were
        // given a time that leaves some of the picture.
        let first = wish.from.map(|t| t - fade).filter(|t| *t > 0.0).unwrap_or(f32::MIN);
        let last = wish.to.map(|t| t + fade).filter(|t| *t < dur).unwrap_or(f32::MAX);
        let opacity = shown(from, to);
        Ok(Title {
            outlines: if opacity > 0.0 { wish.typeset(aspect) } else { vec![] },
            anchor: wish.anchor.unwrap_or_default(),
            color: wish.color.unwrap_or(PAPER),
            opacity,
            black: if wish.black { shown(first, last) } else { 0.0 },
            free: Free { place: wish.anchor.is_none() && !wish.black, tone: wish.color.is_none() && !wish.black },
        })
    }

    fn wish(&mut self, c: &Cmd, at: Span) -> Result<Wish> {
        let mut args = Cursor::new(&c.args);
        let mut w = Wish {
            lines: vec![],
            anchor: None,
            size: None,
            scale: 1.0,
            weight: 1.0,
            serif: false,
            track: None,
            color: None,
            from: None,
            to: None,
            fade: 0.7,
            black: false,
        };
        while let Some(a) = args.next() {
            let word = match &a.e {
                Expr::Str(s) => {
                    w.lines.push(s.clone());
                    continue;
                }
                Expr::Range(x, y) => {
                    w.from = self.env.value(x, a.span)?.num();
                    w.to = self.env.value(y, a.span)?.num();
                    continue;
                }
                Expr::Name(n) => n.as_str(),
                _ => "",
            };
            if word == "color" {
                // What follows says so by itself.
                continue;
            }
            if let Some(p) = find(PLACES, word) {
                let [x, y] = w.anchor.unwrap_or_default();
                w.anchor = Some([x + p[0], y + p[1]]);
            } else if let Some(s) = find(SIZES, word) {
                w.scale = s;
            } else if let Some(k) = find(WEIGHTS, word) {
                w.weight = k;
            } else if ["serif", "sans"].contains(&word) {
                w.serif = word == "serif";
            } else if TAKES.contains(&word) {
                let v = args.numbers(self, word, a.span)?[0];
                let measure = if word == "track" { Measure::Free } else { Measure::Share };
                sizes::check(word, &[v], measure, None, a.span, false)?;
                match word {
                    "size" => w.size = Some(v),
                    "fade" => w.fade = v,
                    _ => w.track = Some(v),
                }
            } else if word == "on" {
                match args.next().map(|a| &a.e) {
                    Some(Expr::Name(n)) if n == "black" => w.black = true,
                    _ => return err(a.span, "a title lies over the picture, or: on black"),
                }
            } else {
                // A colour, a time or a size without its name.
                let v = match self.env.value(&a.e, a.span) {
                    Ok(v) => v,
                    Err(e) if word.is_empty() => return Err(e),
                    Err(_) => {
                        return err(a.span, unknown("title", word, words().chain(["\"text\""]), std::iter::empty()))
                    }
                };
                match (v.unit(), v.num(), v.v3()) {
                    (Unit::Time, Some(t), _) => w.from = Some(t),
                    (Unit::Percent, Some(s), _) => {
                        sizes::check("size", &[s], Measure::Share, None, a.span, false)?;
                        w.size = Some(s);
                    }
                    (_, None, Some(c)) => w.color = Some(c),
                    _ => return err(a.span, "title takes times (1..3s), a size (8%) and a colour"),
                }
            }
        }
        if w.lines.is_empty() {
            return err(at, "title needs its text in quotes: title \"MORNING\"");
        }
        match letters::check(&says(c), &w.face()) {
            Ok(()) => Ok(w),
            Err(msg) => err(at, msg),
        }
    }
}

impl Wish {
    fn face(&self) -> Face {
        if self.serif { Face::serif(self.weight as f64) } else { Face::sans(self.weight as f64) }
    }

    /// Outlines of all lines in picture heights from the anchor. The first
    /// line is the title, the others stand half as high below it.
    fn typeset(&self, aspect: f32) -> Vec<Vec<[f32; 2]>> {
        let face = self.face();
        let [across, up] = self.anchor.unwrap_or_default().map(|v| v.clamp(-1.0, 1.0));
        let main = self.size.unwrap_or(if (across, up) == (0.0, 0.0) { 0.062 } else { 0.04 }) * self.scale;
        // Capitals by themselves want air, all the more the smaller they are.
        let set = |(i, line): (usize, &String)| {
            let caps = !line.chars().any(char::is_lowercase);
            let track = self.track.unwrap_or(match (caps, i) {
                (true, 0) => 0.10,
                (true, _) => 0.15,
                (false, _) => 0.0,
            });
            (em_type::set(line, &face, track as f64 * CAPS), if i == 0 { main } else { 0.5 * main })
        };
        let lines: Vec<_> = self.lines.iter().enumerate().map(set).collect();
        let widest = lines.iter().map(|(l, cap)| l.width as f32 * cap / CAPS as f32).fold(0.0, f32::max);
        let fit = (WIDEST * aspect / widest.max(1e-6)).min(1.0);
        // Baselines downwards from the top of the first line's capitals.
        let mut y = 0.0;
        let mut bases = vec![];
        for (i, (_, cap)) in lines.iter().enumerate() {
            y += cap * fit + if i > 0 { 0.62 * lines[i - 1].1 * fit } else { 0.0 };
            bases.push(y);
        }
        let top = match up {
            u if u > 0.0 => -MARGIN,
            u if u < 0.0 => MARGIN + y,
            // The optical middle lies a little above the measured one.
            _ => 0.5 * y + 0.012,
        };
        let mut out = vec![];
        for ((line, cap), base) in lines.iter().zip(&bases) {
            let k = cap * fit / CAPS as f32;
            let left = -across * MARGIN - (across + 1.0) * 0.5 * line.width as f32 * k;
            out.extend(line.glyphs.iter().flatten().map(|l| l.iter().map(|p| [left + p.0 as f32 * k, top - base + p.1 as f32 * k]).collect()));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_base::v3;
    use em_scene::Title;

    fn titles(src: &str, frame: usize) -> Vec<Title> {
        let film = Film::compile(src).unwrap_or_else(|e| panic!("{src}: {e:?}"));
        film.stage(0, Cache::default()).unwrap().titles(frame).unwrap_or_else(|e| panic!("{src}: {e:?}"))
    }
    /// Left, bottom, right and top of the letters from their anchor.
    fn bounds(t: &Title) -> [f32; 4] {
        t.outlines.iter().flatten().fold([9.0, 9.0, -9.0, -9.0], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
    }

    #[test]
    fn titles_come_and_go() {
        let at = |f: usize| titles("ball 3\nshot 4s\n  title \"DAWN\" 1..3s", f)[0].opacity;
        assert_eq!([at(0), at(24), at(48), at(72), at(95)], [0.0, 0.0, 1.0, 0.0, 0.0]);
        let red = &titles("ball 3\nshot 2s\n  title \"DAWN\" colour #ff0000", 24)[0];
        assert!((red.color - v3(1.0, 0.0, 0.0)).len() < 1e-3);
        assert!(at(30) > 0.1 && at(30) < 0.9);
    }

    #[test]
    fn places_keep_clear_of_the_edges() {
        let b = bounds(&titles("ball 3\nshot 2s\n  title \"Ann Bell\" \"glass blower\" low left", 24)[0]);
        assert!((b[0] - super::MARGIN).abs() < 1e-3 && b[1] > 0.09, "{b:?}");
        let b = bounds(&titles("ball 3\nshot 2s\n  title \"MORNING\"", 24)[0]);
        assert!((b[0] + b[2]).abs() < 1e-3 && (b[1] + b[3]).abs() < 0.05, "{b:?}");
        // Too long for the picture: made to fit.
        let b = bounds(&titles("ball 3\nshot 2s\n  title \"A VERY LONG TITLE FOR SO SMALL A FILM\" huge", 24)[0]);
        assert!((b[2] - b[0] - super::WIDEST * 16.0 / 9.0).abs() < 1e-3, "{b:?}");
    }

    #[test]
    fn times_count_from_the_start_of_the_shot() {
        assert_eq!(titles("ball 3\nshot 4s from 10s\n  title \"DAWN\" 1..3s", 48)[0].opacity, 1.0);
    }

    #[test]
    fn black_gives_the_picture_back() {
        let at = |times: &str, f: usize| titles(&format!("ball 3\nshot 4s\n  title \"DAWN\" on black {times}"), f)[0].black;
        // Up to its end there is only lettering, then the picture.
        assert_eq!([at("0..2s", 0), at("0..2s", 46), at("0..2s", 72)], [1.0, 1.0, 0.0]);
        assert_eq!([at("2..4s", 0), at("2..4s", 48), at("2..4s", 95)], [0.0, 1.0, 1.0]);
        assert_eq!([at("", 0), at("fade .1s", 48), at("fade .1s", 95)], [1.0; 3]);
    }

    #[test]
    fn on_black_outside_a_shot_it_is_a_card() {
        let film = |src: &str| Film::compile(src).unwrap();
        let shots = |f: &Film| f.shots.iter().map(|s| (s.card, s.dur)).collect::<Vec<_>>();
        let f = film("fade in 1s\ntitle \"ONE\" on black fade .3s\nsound rain\nsound bell 1s\nball 3\nshot 2s\nshot 3s\ntitle \"END\" on black 4s");
        assert_eq!(shots(&f), [(true, 2.5), (false, 2.0), (false, 3.0), (true, 4.0)]);
        assert_eq!([0, 1, 2].map(|s| f.shots[s].fade[0]), [1.0, 1.0, 0.0]);
        // Nothing of the scene shows, and only what lasts is heard.
        let mut card = f.stage(0, Cache::default()).unwrap();
        assert!((0..60).all(|k| card.titles(k).unwrap()[0].covers()));
        assert_eq!((card.sounds().len(), f.stage(1, Cache::default()).unwrap().sounds().len()), (1, 2));
        // Over the picture it belongs to the shot that follows.
        let f = film("ball 3\nshot 2s\ntitle \"TWO\"\nshot 3s");
        assert_eq!(shots(&f), [(false, 2.0), (false, 3.0)]);
        assert_eq!([0, 1].map(|s| f.stage(s, Cache::default()).unwrap().titles(36).unwrap().len()), [0, 1]);
        assert_eq!(shots(&film("title \"ALONE\" on black 0..3s")), [(true, 3.0)]);
        assert_eq!(shots(&film("title \"ONE\" on black\nball 3")), [(true, 2.5), (false, 4.0)]);
    }
}
