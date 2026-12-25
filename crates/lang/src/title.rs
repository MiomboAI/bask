//! The `title` statement: lettering over the picture, set and timed the way
//! a title designer would unless told otherwise.

use crate::args::Cursor;
use crate::ast::{Cmd, Expr, Span, Unit};
use crate::build::Builder;
use crate::error::{err, nearest, Result};
use em_base::{v3, V3};
use em_scene::Title;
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

/// What an author can say about a title.
struct Wish {
    lines: Vec<String>,
    anchor: [f32; 2],
    /// Height of the capitals in picture heights, if given, and a factor.
    size: Option<f32>,
    scale: f32,
    weight: f32,
    serif: bool,
    track: Option<f32>,
    color: V3,
    from: Option<f32>,
    to: Option<f32>,
    fade: f32,
    black: bool,
}

fn find<T: Copy>(table: &[(&str, T)], w: &str) -> Option<T> {
    table.iter().find(|e| e.0 == w).map(|e| e.1)
}

impl Builder<'_> {
    /// The title as it stands at this moment, for a picture `aspect` times
    /// as wide as high.
    pub(crate) fn title(&mut self, c: &Cmd, at: Span, aspect: f32) -> Result<Title> {
        let wish = self.wish(c, at)?;
        let clock = self.env.clock;
        let rest = (0.12 * clock.dur).min(0.6);
        let (from, to) = (wish.from.unwrap_or(rest), wish.to.unwrap_or(clock.dur - rest));
        let fade = wish.fade.min(0.4 * (to - from)).max(1e-3);
        // Up from `a` on, gone at `b`.
        let shown = |a: f32, b: f32| {
            let u = ((clock.t - a).min(b - clock.t) / fade).clamp(0.0, 1.0);
            u * u * (3.0 - 2.0 * u)
        };
        // Black comes before the letters and leaves after them, and stays
        // where nothing would be seen before or after.
        let first = if from < 2.0 * fade { f32::MIN } else { from - fade };
        let last = if to > clock.dur - 2.0 * fade { f32::MAX } else { to + fade };
        let opacity = shown(from, to);
        Ok(Title {
            outlines: if opacity > 0.0 { wish.typeset(aspect) } else { vec![] },
            anchor: wish.anchor,
            color: wish.color,
            opacity,
            black: if wish.black { shown(first, last) } else { 0.0 },
        })
    }

    fn wish(&mut self, c: &Cmd, at: Span) -> Result<Wish> {
        let mut args = Cursor::new(&c.args);
        let mut w = Wish {
            lines: vec![],
            anchor: [0.0; 2],
            size: None,
            scale: 1.0,
            weight: 1.0,
            serif: false,
            track: None,
            color: PAPER,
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
            if let Some(p) = find(PLACES, word) {
                w.anchor = [w.anchor[0] + p[0], w.anchor[1] + p[1]];
            } else if let Some(s) = find(SIZES, word) {
                w.scale = s;
            } else if let Some(k) = find(WEIGHTS, word) {
                w.weight = k;
            } else if ["serif", "sans"].contains(&word) {
                w.serif = word == "serif";
            } else if ["size", "fade", "track"].contains(&word) {
                let v = args.numbers(self, word, a.span)?[0];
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
                let known = PLACES.iter().map(|p| p.0).chain(SIZES.iter().map(|s| s.0)).chain(WEIGHTS.iter().map(|s| s.0));
                let v = match self.env.value(&a.e, a.span) {
                    Ok(v) => v,
                    Err(e) if word.is_empty() => return Err(e),
                    Err(_) => {
                        return err(a.span, match nearest(word, known.chain(OTHER.iter().copied())) {
                            Some(n) => format!("title does not know '{word}' (did you mean {n}?)"),
                            None => format!("title does not know '{word}'; its text goes in quotes"),
                        })
                    }
                };
                match (v.unit(), v.num(), v.v3()) {
                    (Unit::Time, Some(t), _) => w.from = Some(t),
                    (Unit::Percent, Some(s), _) => w.size = Some(s),
                    (_, None, Some(c)) => w.color = c,
                    _ => return err(a.span, "title takes times (1..3s), a size (8%) and a colour"),
                }
            }
        }
        if w.lines.is_empty() {
            return err(at, "title needs its text in quotes: title \"MORNING\"");
        }
        Ok(w)
    }
}

impl Wish {
    /// Outlines of all lines in picture heights from the anchor. The first
    /// line is the title, the others stand half as high below it.
    fn typeset(&self, aspect: f32) -> Vec<Vec<[f32; 2]>> {
        let face = if self.serif { Face::serif } else { Face::sans };
        let face = face(self.weight as f64);
        let [across, up] = self.anchor.map(|v| v.clamp(-1.0, 1.0));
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
    use em_scene::Title;

    fn titles(src: &str, frame: usize) -> Vec<Title> {
        let film = Film::compile(src).unwrap_or_else(|e| panic!("{src}: {e:?}"));
        film.stage(0, Cache::default()).unwrap().scene(frame).unwrap_or_else(|e| panic!("{src}: {e:?}")).titles
    }
    /// Left, bottom, right and top of the letters from their anchor.
    fn bounds(t: &Title) -> [f32; 4] {
        t.outlines.iter().flatten().fold([9.0, 9.0, -9.0, -9.0], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
    }

    #[test]
    fn titles_come_and_go() {
        let at = |f: usize| titles("ball 3\nshot 4s\n  title \"DAWN\" 1..3s", f)[0].opacity;
        assert_eq!([at(0), at(24), at(48), at(72), at(95)], [0.0, 0.0, 1.0, 0.0, 0.0]);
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
    fn outside_a_shot_it_opens_the_film() {
        let film = Film::compile("title \"ONE\" on black\nball 3\nshot 2s\nshot 2s").unwrap();
        let count = |s: usize| film.stage(s, Cache::default()).unwrap().scene(24).unwrap().titles.len();
        assert_eq!((count(0), count(1)), (1, 0));
        assert_eq!(titles("title \"ONE\" on black\nball 3\nshot 2s", 0)[0].black, 1.0);
    }
}
