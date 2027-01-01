//! Tokens. Whitespace matters twice: indentation makes blocks, and a space
//! ends an argument, so tokens remember whether one preceded them.

use crate::ast::{Span, Unit};
use crate::error::{err, Result};
use em_base::{color, V3};

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Num(f32, Unit),
    /// `120x80x4`, all in the same unit.
    Dims(Vec<f32>),
    Color(V3),
    Name(String),
    Str(String),
    /// One of `OPS`.
    Op(&'static str),
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
    pub spaced: bool,
}

pub struct Line {
    pub indent: usize,
    pub toks: Vec<Token>,
}

/// Longer ones first.
const OPS: [&str; 24] =
    ["..", "==", "!=", "<=", ">=", "&&", "||", "+", "-", "*", "/", "%", "^", "<", ">", "=", ",", ":", ".", "(", ")", "&", "|", "!"];

/// Scale to base units and the dimension of a suffix.
pub(crate) fn unit(s: &str) -> Option<(f32, Unit)> {
    Some(match s {
        "" => (1.0, Unit::None),
        "mm" => (0.1, Unit::Length),
        "cm" => (1.0, Unit::Length),
        "m" => (100.0, Unit::Length),
        "km" => (1e5, Unit::Length),
        "um" => (1e-4, Unit::Length),
        "inch" | "inches" => (2.54, Unit::Length),
        "foot" | "feet" | "ft" => (30.48, Unit::Length),
        "deg" => (1.0, Unit::Angle),
        "rad" => (180.0 / std::f32::consts::PI, Unit::Angle),
        "s" => (1.0, Unit::Time),
        "ms" => (1e-3, Unit::Time),
        "us" => (1e-6, Unit::Time),
        "ns" => (1e-9, Unit::Time),
        "K" | "k" => (1.0, Unit::Kelvin),
        "%" => (0.01, Unit::Percent),
        "fps" => (1.0, Unit::Rate),
        "g" => (1.0, Unit::Mass),
        "kg" => (1000.0, Unit::Mass),
        "ml" => (1.0, Unit::Volume),
        "l" => (1000.0, Unit::Volume),
        _ => return None,
    })
}

/// What serves here in place of a sign that other languages have.
fn sign(ch: char) -> &'static str {
    match ch {
        '[' | ']' => "; a place or a size needs no brackets: at 1,2,3",
        '{' | '}' => "; what belongs to a line is indented below it",
        ';' => "; the end of the line is enough",
        '\'' | '‘' | '’' | '“' | '”' => "; text stands between two \"",
        _ => "",
    }
}

/// The tokens of a text that begins at line `first` of its file.
pub fn lex(src: &str, file: u16, first: u32) -> Result<Vec<Line>> {
    let mut out = vec![];
    for (line, text) in (first..).zip(src.lines()) {
        let c: Vec<char> = text.chars().collect();
        let mut toks: Vec<Token> = vec![];
        let mut i = 0;
        let mut spaced = true;
        while i < c.len() {
            let ch = c[i];
            let span = Span { file, line, col: i as u32 + 1 };
            if ch.is_whitespace() {
                spaced = true;
                i += 1;
                continue;
            }
            if ch == '/' && c.get(i + 1) == Some(&'/') {
                break;
            }
            let digit = |k: usize| c.get(k).is_some_and(|d| d.is_ascii_digit());
            let tight_name = !spaced && matches!(toks.last(), Some(Token { tok: Tok::Name(_), .. }));
            let tok = if digit(i) || (ch == '.' && digit(i + 1) && !tight_name) {
                number(&c, &mut i, span)?
            } else if ch == 'f' && digit(i + 1) {
                i += 1;
                Tok::Num(digits(&c, &mut i), Unit::FStop)
            } else if ch.is_alphabetic() || ch == '_' {
                let s = i;
                while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                    i += 1;
                }
                Tok::Name(c[s..i].iter().collect())
            } else if ch == '"' {
                let s = i + 1;
                let Some(n) = c[s..].iter().position(|&q| q == '"') else {
                    return err(span, "missing closing quote");
                };
                i = s + n + 1;
                Tok::Str(c[s..s + n].iter().collect())
            } else if ch == '#' {
                let s = i + 1;
                i = s;
                while i < c.len() && c[i].is_ascii_hexdigit() {
                    i += 1;
                }
                let h: String = c[s..i].iter().collect();
                let v = u32::from_str_radix(&h, 16).unwrap_or(0);
                Tok::Color(match h.len() {
                    3 => color::hex((v >> 8 & 15) * 0x11_0000 | (v >> 4 & 15) * 0x1100 | (v & 15) * 0x11),
                    6 => color::hex(v),
                    _ if h.is_empty() => return err(span, "# begins a colour, as #a33; a remark begins with //"),
                    _ => return err(span, "a colour is #rgb or #rrggbb"),
                })
            } else {
                let two: String = c[i..(i + 2).min(c.len())].iter().collect();
                match OPS.iter().find(|o| two.starts_with(**o)) {
                    Some(o) => {
                        i += o.len();
                        Tok::Op(o)
                    }
                    None => return err(span, format!("unexpected character '{ch}'{}", sign(ch))),
                }
            };
            toks.push(Token { tok, span, spaced });
            spaced = false;
        }
        if let Some(first) = toks.first() {
            let indent = c[..first.span.col as usize - 1].iter().map(|c| if *c == '\t' { 2 } else { 1 }).sum();
            out.push(Line { indent, toks });
        }
    }
    Ok(out)
}

fn digits(c: &[char], i: &mut usize) -> f32 {
    let s = *i;
    let mut dot = false;
    while *i < c.len() {
        let point = c[*i] == '.' && !dot && c.get(*i + 1).is_some_and(|d| d.is_ascii_digit());
        if !(c[*i].is_ascii_digit() || point) {
            break;
        }
        dot |= point;
        *i += 1;
    }
    // `1.5e9`
    let sign = matches!(c.get(*i + 1), Some('+' | '-')) as usize;
    if matches!(c.get(*i), Some('e' | 'E')) && c.get(*i + 1 + sign).is_some_and(|d| d.is_ascii_digit()) {
        *i += 1 + sign;
        while c.get(*i).is_some_and(|d| d.is_ascii_digit()) {
            *i += 1;
        }
    }
    c[s..*i].iter().collect::<String>().parse().unwrap_or(0.0)
}

fn number(c: &[char], i: &mut usize, span: Span) -> Result<Tok> {
    let s = *i;
    let v = digits(c, i);
    let is_digit = |k: usize| c.get(k).is_some_and(|d| d.is_ascii_digit());
    if c.get(*i) == Some(&':') && is_digit(*i + 1) {
        *i += 1;
        let minutes = digits(c, i);
        if v > 24.0 || minutes >= 60.0 {
            return err(span, format!("{} is no time of day", c[s..*i].iter().collect::<String>()));
        }
        return Ok(Tok::Num(v + minutes / 60.0, Unit::Clock));
    }
    // `.009..021` lacks a point: it would go up to 21.
    if c[s] == '0' && is_digit(s + 1) {
        let said: String = c[s..*i].iter().collect();
        return err(span, format!("{said} begins with 0: .{said} or {}? A range between fractions has three points: .1...2", said.trim_start_matches('0')));
    }
    let mut dims = vec![v];
    while c.get(*i) == Some(&'x') && (is_digit(*i + 1) || (c.get(*i + 1) == Some(&'.') && is_digit(*i + 2))) {
        *i += 1;
        dims.push(digits(c, i));
    }
    let s = *i;
    while *i < c.len() && (c[*i].is_alphabetic() || c[*i] == '%') {
        *i += 1;
        if c[s] == '%' {
            break;
        }
    }
    let suffix: String = c[s..*i].iter().collect();
    let Some((k, u)) = unit(&suffix) else {
        return err(span, format!("unknown unit '{suffix}' (mm cm m km inch foot deg s K % g kg ml l)"));
    };
    if dims.len() > 1 {
        dims.iter_mut().for_each(|d| *d *= k);
        return Ok(Tok::Dims(dims));
    }
    Ok(Tok::Num(v * k, u))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(s: &str) -> Vec<Tok> {
        lex(s, 0, 1).unwrap().remove(0).toks.into_iter().map(|t| t.tok).collect()
    }

    #[test]
    fn numbers_units_and_dims() {
        assert_eq!(toks("85mm f2.8 4s"), [Tok::Num(8.5, Unit::Length), Tok::Num(2.8, Unit::FStop), Tok::Num(4.0, Unit::Time)]);
        assert_eq!(toks("4x6m"), [Tok::Dims(vec![400.0, 600.0])]);
        assert_eq!(toks("17:30"), [Tok::Num(17.5, Unit::Clock)]);
        assert_eq!(toks("1..2.5"), [Tok::Num(1.0, Unit::None), Tok::Op(".."), Tok::Num(2.5, Unit::None)]);
        assert_eq!(toks("p.x*.5")[3..], [Tok::Op("*"), Tok::Num(0.5, Unit::None)]);
        assert_eq!(toks("50% // note"), [Tok::Num(0.5, Unit::Percent)]);
        assert_eq!(toks("0.5 0 10 07:30"), [Tok::Num(0.5, Unit::None), Tok::Num(0.0, Unit::None), Tok::Num(10.0, Unit::None), Tok::Num(7.5, Unit::Clock)]);
        assert_eq!(toks("1.5e3 2e-1s"), [Tok::Num(1500.0, Unit::None), Tok::Num(0.2, Unit::Time)]);
        assert_eq!(toks("10inch 6foot 6ft 2x4inches"), [Tok::Num(25.4, Unit::Length), Tok::Num(182.88, Unit::Length), Tok::Num(182.88, Unit::Length), Tok::Dims(vec![5.08, 10.16])]);
        assert_eq!(toks("250g 1.5kg 300ml 0.5l"), [Tok::Num(250.0, Unit::Mass), Tok::Num(1500.0, Unit::Mass), Tok::Num(300.0, Unit::Volume), Tok::Num(500.0, Unit::Volume)]);
        // The other short name is a word: soup in a bowl.
        assert!(lex("ball 2in", 0, 0).is_err_and(|e| e.msg.contains("(mm cm m km inch foot ")));
    }

    /// A point that has been forgotten makes a number a thousand times larger:
    /// what begins with 0 is asked about.
    #[test]
    fn a_forgotten_point_is_asked_about() {
        assert_eq!(toks(".009...021"), [Tok::Num(0.009, Unit::None), Tok::Op(".."), Tok::Num(0.021, Unit::None)]);
        let e = lex("ball .009..021", 0, 1).err().expect("no such number");
        assert!(e.msg.contains(".021 or 21?") && e.span.col == 12, "{e:?}");
    }
}
