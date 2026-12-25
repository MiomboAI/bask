//! The `look` statement: exposure and film in a photographer's words. Stocks
//! are definitions made of `look` lines, most of them in std/looks.em.

use crate::args::Cursor;
use crate::ast::{Cmd, Def, Expr, Span, StmtKind};
use crate::build::Builder;
use crate::error::{err, nearest, Result};
use em_base::{v3, V3};
use em_scene::Look;

pub(crate) const NUMBERS: &[&str] = &["ev", "ev100", "white", "warmth", "contrast", "saturation", "grain", "bloom", "halation", "vignette"];
const COLORS: &[&str] = &["shadows", "lights", "black", "paper"];
pub(crate) const WORDS: &[&str] = &["warm", "cool", "bright", "dark", "moody", "soft", "punchy", "faded", "mono", "clean"];

/// Response of an ordinary black-and-white film.
const PANCHROMATIC: V3 = v3(0.30, 0.52, 0.18);

/// Is this definition a look rather than an object?
pub(crate) fn is_look(d: &Def) -> bool {
    !d.body.is_empty() && d.body.iter().all(|s| matches!(&s.kind, StmtKind::Cmd(c) if c.head == "look"))
}

fn number(look: &mut Look, name: &str, v: f32) {
    match name {
        "ev" => look.ev = v,
        "ev100" => look.ev100 = Some(v),
        "white" => look.white = v,
        "warmth" => look.warmth = v,
        "contrast" => look.contrast = v,
        "saturation" => look.saturation = v,
        "grain" => look.grain = v,
        "bloom" => look.bloom = v,
        "halation" => look.halation = v,
        _ => look.vignette = v,
    }
}

fn color(look: &mut Look, name: &str, c: V3) {
    match name {
        "shadows" => look.shadows = c,
        "lights" => look.lights = c,
        "black" => look.black = c,
        _ => look.paper = c,
    }
}

/// Words lean the look one way, so they combine with a stock.
fn word(look: &mut Look, w: &str) {
    match w {
        "warm" => look.warmth += 0.8,
        "cool" => look.warmth -= 0.8,
        "bright" => look.ev += 0.6,
        "dark" | "moody" => {
            look.ev -= 0.7;
            look.contrast *= 1.1;
        }
        "soft" => {
            look.contrast *= 0.88;
            look.bloom += 0.4;
        }
        "punchy" => {
            look.contrast *= 1.15;
            look.saturation *= 1.12;
        }
        "faded" => {
            look.contrast *= 0.86;
            look.saturation *= 0.8;
            look.black = look.black * 2.2;
        }
        "mono" => look.mono = PANCHROMATIC,
        _ => {
            look.grain = 0.0;
            look.halation = 0.0;
            look.bloom = 0.1;
            look.vignette = 0.0;
        }
    }
}

impl Builder<'_> {
    pub(crate) fn look(&mut self, c: &Cmd, look: &mut Look) -> Result<()> {
        let mut args = Cursor::new(&c.args);
        while let Some(a) = args.next() {
            let Expr::Name(w) = &a.e else {
                return err(a.span, "look takes words, or a setting and its value");
            };
            let w = w.as_str();
            if NUMBERS.contains(&w) {
                number(look, w, args.numbers(self, w, a.span)?[0]);
            } else if COLORS.contains(&w) {
                color(look, w, self.triple(&mut args, w, a.span)?);
            } else if w == "mono" && matches!(args.peek(), Some(Expr::Tuple(_))) {
                look.mono = self.triple(&mut args, w, a.span)?;
            } else if WORDS.contains(&w) {
                word(look, w);
            } else if let Some(d) = self.lib.looks.get(w) {
                for s in &d.body {
                    if let StmtKind::Cmd(c) = &s.kind {
                        self.look(c, look)?;
                    }
                }
            } else {
                let all = [NUMBERS, COLORS, WORDS].concat();
                return err(a.span, match nearest(w, all.into_iter().chain(self.lib.looks.keys().map(|s| s.as_str()))) {
                    Some(n) => format!("look does not know '{w}' (did you mean {n}?)"),
                    None => format!("look does not know '{w}'"),
                });
            }
        }
        Ok(())
    }

    fn triple(&mut self, args: &mut Cursor, what: &str, at: Span) -> Result<V3> {
        let Some(a) = args.next() else { return err(at, format!("{what} needs a colour")) };
        self.env.value(&a.e, a.span)?.v3().map_or(err(a.span, format!("{what} takes a colour or r,g,b")), Ok)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_scene::Look;

    /// The look one second into a film.
    fn developed(src: &str) -> Look {
        let film = Film::compile(src).unwrap();
        film.stage(0, Cache::default()).and_then(|mut s| s.scene(24)).unwrap_or_else(|e| panic!("{src}: {e:?}")).look
    }

    fn look(words: &str) -> Look {
        developed(&format!("look {words}\nball 1\nvoid"))
    }

    #[test]
    fn stocks_differ_and_words_lean_on_them() {
        let stocks = ["kodak", "fuji", "cinestill", "noir", "vintage", "documentary"].map(look);
        for (i, a) in stocks.iter().enumerate() {
            assert!(*a != Look::default() && stocks[i + 1..].iter().all(|b| a != b));
        }
        let (plain, soft) = (look("vintage"), look("vintage soft"));
        assert!(soft.contrast < plain.contrast && soft.paper == plain.paper);
        assert_eq!(look("vintage contrast 1.2").contrast, 1.2);
    }

    #[test]
    fn exposure_can_change_in_a_shot() {
        assert!((look("ev key(.5,0,1.5,-4)").ev + 2.0).abs() < 1e-4);
    }

    #[test]
    fn films_define_their_own_stock() {
        let l = developed("def dream\n  look kodak soft\n  look ev .3\nlook dream\nball 1");
        assert!(l.ev == 0.3 && l.warmth > 0.0 && l.contrast < 0.9);
        assert!(Film::compile("look kodk\nball 1").unwrap().stage(0, Cache::default()).is_err());
    }
}
