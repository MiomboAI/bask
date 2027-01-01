//! The `look` statement: exposure and film in a photographer's words. Stocks
//! are definitions made of `look` lines, most of them in std/looks.em.

use crate::args::Cursor;
use crate::ast::{Arg, Cmd, Def, Expr, Span, StmtKind, Unit};
use crate::build::Builder;
use crate::error::{err, Result};
use crate::meant::unknown;
use crate::sizes::{self, Measure};
use em_base::{v3, V3};
use em_scene::{Look, Response};

/// Settings with a value: how one is written, and what the name alone stands
/// for. Only an effect can go without a value; then it shows clearly.
const NUMBERS: &[(&str, &str, Option<f32>)] = &[
    ("ev", "-.5", None),
    ("ev100", "12", None),
    ("white", "5600K", None),
    ("warmth", ".3", None),
    ("contrast", "1.2", None),
    ("saturation", ".8", None),
    ("grain", "1", Some(1.0)),
    ("bloom", "1", Some(1.0)),
    ("halation", "1", Some(1.0)),
    ("ghost", "1", Some(1.0)),
    ("vignette", "1", Some(1.0)),
    ("sharpen", "1", Some(1.0)),
];
const COLORS: &[&str] = &["shadows", "lights", "black", "paper"];
/// Words that lean the look one way, by as much as is said behind them.
const LEANINGS: &[&str] = &["warm", "cool", "bright", "dark", "moody", "soft", "punchy", "faded"];
/// Words that are so or not.
const WHOLE: &[&str] = &["mono", "clean", "digital"];
/// No word leans the look further than so many times the usual.
const FURTHEST: f32 = 4.0;
/// Beyond this sharpening draws dark lines around what is bright.
const SHARPENED: Measure = Measure::Within(0.0, 2.0, "0 is none, 1 is as cameras for snapshots do it, and 2 is the most");
/// Looks may be made of looks, so many deep.
const NESTED: u32 = 8;

/// Light that comes back from the blacks of a print that has faded.
const FADED: V3 = v3(0.0035, 0.0032, 0.003);

/// How much stronger than they are cameras make colours.
const VIVID: f32 = 1.15;

/// Ghosts in a lens that is made well, against those of a small camera.
const GOOD_LENS: f32 = 0.1;

/// Response of an ordinary black-and-white film.
const PANCHROMATIC: V3 = v3(0.30, 0.52, 0.18);

/// All that can be said of the look in words, but for those of the library.
pub(crate) fn words() -> impl Iterator<Item = &'static str> {
    [COLORS, LEANINGS, WHOLE].into_iter().flatten().copied().chain(NUMBERS.iter().map(|n| n.0))
}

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
        "ghost" => look.ghost = v,
        "sharpen" => look.sharpen = v,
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

/// Words lean the look one way, so they combine with a stock: `k` times as far
/// as usual, or the other way.
fn lean(look: &mut Look, w: &str, k: f32) {
    match w {
        "warm" => look.warmth += 0.8 * k,
        "cool" => look.warmth -= 0.8 * k,
        "bright" => look.ev += 0.6 * k,
        "dark" | "moody" => {
            look.ev -= 0.7 * k;
            look.contrast *= 1.1f32.powf(k);
        }
        "soft" => {
            look.contrast *= 0.88f32.powf(k);
            look.bloom += 0.4 * k;
        }
        "punchy" => {
            look.contrast *= 1.15f32.powf(k);
            look.saturation *= 1.12f32.powf(k);
        }
        _ => {
            look.contrast *= 0.86f32.powf(k);
            look.saturation *= 0.8f32.powf(k);
            look.black += FADED * k;
        }
    }
}

fn whole(look: &mut Look, w: &str) {
    match w {
        "mono" => look.mono = PANCHROMATIC,
        "digital" => {
            look.response = Response::Sensor;
            (look.black, look.paper) = (V3::ZERO, V3::ONE);
            look.saturation *= VIVID;
            look.halation = 0.0;
            look.ghost = GOOD_LENS;
            look.vignette *= 0.5;
        }
        _ => {
            look.grain = 0.0;
            look.halation = 0.0;
            look.bloom = 0.1;
            look.vignette = 0.0;
        }
    }
}

/// Is this what a setting is set to, rather than the next word or a lens? Of
/// names, `value` tells which stand for one.
fn sets(e: &Expr, value: impl Fn(&str) -> bool) -> bool {
    match e {
        Expr::Name(n) => value(n),
        Expr::Num(_, unit) => matches!(unit, Unit::None | Unit::Percent | Unit::Kelvin),
        Expr::Color(_) | Expr::Str(_) | Expr::Tuple(_) => false,
        _ => true,
    }
}

/// How many of `args`, from the first on, are one remark about the film: `ev
/// 1`, `moody`, `warm .5`, a stock. Such remarks may stand on a shot, behind
/// `look`, or by themselves; 0 if it is about something else.
pub(crate) fn remark(args: &[Arg], stock: impl Fn(&str) -> bool, value: impl Fn(&str) -> bool) -> usize {
    let Some(Expr::Name(w)) = args.first().map(|a| &a.e) else { return 0 };
    let amount = args.get(1).is_some_and(|a| sets(&a.e, value)) as usize;
    match w.as_str() {
        w if is_number(w) || LEANINGS.contains(&w) => 1 + amount,
        w if WHOLE.contains(&w) || stock(w) => 1,
        _ => 0,
    }
}

/// Is it a setting that is set to a number?
pub(crate) fn is_number(w: &str) -> bool {
    NUMBERS.iter().any(|n| n.0 == w)
}

impl Builder<'_> {
    pub(crate) fn look(&mut self, c: &Cmd, look: &mut Look) -> Result<()> {
        let mut args = Cursor::new(&c.args);
        while let Some(a) = args.next() {
            let Expr::Name(w) = &a.e else {
                return err(a.span, "look takes words, or a setting and its value: look moody ev -.5");
            };
            let w = w.as_str();
            let given = args.peek().is_some_and(|e| sets(e, |n| self.env.get(n).is_some()));
            if let Some((_, example, alone)) = NUMBERS.iter().find(|n| n.0 == w) {
                let v = if given { args.value(self, w, a.span)?.num() } else { *alone };
                let Some(v) = v else { return err(a.span, format!("{w} needs a number: {w} {example}")) };
                let measure = match w {
                    "ev" | "ev100" => Measure::STOPS,
                    "warmth" => Measure::Free,
                    "sharpen" => SHARPENED,
                    _ => Measure::Share,
                };
                sizes::check(w, &[v], measure, Some(example.to_string()), a.span, false)?;
                number(look, w, v);
            } else if LEANINGS.contains(&w) {
                let k = if given { args.value(self, w, a.span)?.num() } else { Some(1.0) };
                let Some(k) = k.filter(|k| k.abs() <= FURTHEST) else {
                    return err(a.span, format!("{w} takes how much of it, 1 being as usual: {w} .5"));
                };
                lean(look, w, k);
            } else if COLORS.contains(&w) {
                color(look, w, self.triple(&mut args, w, a.span)?);
            } else if w == "mono" && matches!(args.peek(), Some(Expr::Tuple(_))) {
                look.mono = self.triple(&mut args, w, a.span)?;
            } else if WHOLE.contains(&w) {
                whole(look, w);
            } else if let Some(d) = self.lib.looks.get(w) {
                if self.depth > NESTED {
                    return err(a.span, format!("the look {w} is made of itself"));
                }
                self.depth += 1;
                let made = d.body.iter().try_for_each(|s| if let StmtKind::Cmd(c) = &s.kind { self.look(c, look) } else { Ok(()) });
                self.depth -= 1;
                made?;
            } else {
                return err(a.span, unknown("look", w, self.lib.looks.keys(), words()));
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
    use em_base::V3;
    use em_scene::{Look, Response};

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

    /// A sensor has no layers of dye that glow red round a lamp, and makes black
    /// and white of its own accord. Words lean on it as they do on film.
    #[test]
    fn a_camera_without_film_is_a_look_too() {
        let (film, sensor) = (Look::default(), look("digital"));
        assert!(film.response == Response::Film && sensor.response == Response::Sensor);
        assert!(sensor.halation == 0.0 && sensor.black == V3::ZERO && sensor.saturation > film.saturation, "{sensor:?}\n{film:?}");
        assert_eq!(look("digital grain .3").grain, 0.3);
        // Cinema cameras do not sharpen, so it has to be asked for.
        assert_eq!([film.sharpen, sensor.sharpen, look("digital sharpen .4").sharpen, look("digital sharpen").sharpen], [0.0, 0.0, 0.4, 1.0]);
        let film = Film::compile("look digital sharpen 3\nball 1\nvoid").unwrap();
        let refused = film.stage(0, Cache::default()).err().expect("3 is more than there can be");
        assert!(format!("{refused:?}").contains("2 is the most"), "{refused:?}");
        assert!(look("digital soft").contrast < sensor.contrast);
    }

    /// The look of a film about a ball, with a line at its top, one in the
    /// block of its shot, and words on that shot.
    fn told([top, block, shot]: [&str; 3]) -> Look {
        developed(&format!("{top}\nball 1\nvoid\nshot 2s {shot}\n  {block}\n"))
    }

    #[test]
    fn what_is_said_about_the_film_needs_no_verb() {
        let lines = [
            "ev 1", "ev +1", "ev -.5", "ev100 12", "white 5000K", "moody", "warm .5", "warm +1 ev 1", "cool", "kodak", "noir ev .3 grain .2",
            "grain", "halation", "bloom", "bloom .5 soft", "contrast 1.2", "mono", "clean", "black and white", "bw", "exposure 1", "golden",
        ];
        for words in lines {
            let asked = look(words);
            for (k, place) in [[words, "", ""], ["", words, ""], ["", "", words]].into_iter().enumerate() {
                assert_eq!(told(place), asked, "{words}, place {k}");
            }
            assert_ne!(asked, Look::default(), "{words}");
        }
        // Said in several places, all of it counts.
        assert_eq!(told(["moody", "ev 1", "warm"]), look("moody ev 1 warm"));
        assert_eq!(told(["ev = 1", "", ""]), look("ev 1"));
        assert_eq!(told(["def dream\n  moody\n  ev .3\ndream", "", ""]), look("moody ev .3"));
        assert_eq!(told(["ev 1\nw = 2\nball w", "", "ev 0"]), look("ev 0"));
    }

    #[test]
    fn a_name_of_the_authors_own_is_no_remark() {
        // A value that somebody asks for, a thing, and a shape.
        for top in ["ev = 1\nball ev", "def moody\n  ball 1\nmoody", "bloom 8 4 width 2", "warm = ball 1\nbox 1 left warm"] {
            assert_eq!(told([top, "", ""]), told([""; 3]), "{top}");
        }
    }

    #[test]
    fn a_leaning_goes_as_far_as_is_said() {
        let warmth = |words: &str| look(words).warmth;
        assert!((warmth("warm 2") - 2.0 * warmth("warm")).abs() < 1e-5 && warmth("warm .5") > 0.0);
        assert_eq!((look("moody 1"), look("moody 0"), warmth("warm -1")), (look("moody"), told([""; 3]), warmth("cool")));
        assert!(look("faded 2").contrast < look("faded").contrast);
        for (words, answer) in [
            ("warm 9", "warm .5"),
            ("ev", "ev -.5"),
            ("contrast", "contrast 1.2"),
            ("moody 3cm", "look takes words"),
            ("kodk", "kodak"),
            ("3", "look moody ev -.5"),
        ] {
            let e = Film::compile(&format!("ball 1\nlook {words}")).unwrap().stage(0, Cache::default()).map(|_| ()).expect_err(words);
            assert!(e[0].span.line == 2 && e[0].msg.contains(answer), "{words}: {e:?}");
        }
        let around = Film::compile("def a\n  look b\ndef b\n  look a\nlook a\nball 1").unwrap();
        assert!(around.stage(0, Cache::default()).is_err());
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
