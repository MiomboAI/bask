//! What a size can be. A film that asks for one that nothing has is told so
//! where it stands. A thing of the library that comes to such a size on its
//! way gives way instead: a cup of any size is a cup.

use crate::args::Got;
use crate::ast::{Expr, Param, Span, Unit};
use crate::build::Builder;
use crate::error::{err, Result};
use crate::eval::Voice;
use crate::prims::D;
use crate::value::{Val, S};

/// The largest there can be, cm: 100 km. Farther out a number is too coarse to
/// tell where a surface is.
pub(crate) const MOST: f32 = 1e7;
/// The smallest, cm: less than light can show.
const LEAST: f32 = 1e-5;
/// What sums leave behind where nothing should be left.
const DUST: f32 = 1e-3;

/// What a number measures, as far as that says how small it can be, and how large.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) enum Measure {
    /// A length is more than nothing, but for the moment that something takes
    /// to begin to grow.
    Length,
    /// There is at least one of what is counted, but for the same moment.
    Count,
    /// There may be none of it: a rounding, a hole.
    Share,
    /// A place on either side of the middle.
    Place,
    /// From the first to the second, and what such a number means.
    Within(f32, f32, &'static str),
    /// A temperature, a turn: anything.
    Free,
}

/// Parameters that the library calls by these names measure a thing or count
/// its parts.
const LENGTHS: &[&str] = &["r", "radius", "h", "height", "w", "width", "d", "depth", "l", "length", "long", "wide", "s", "size", "cell"];
const COUNTS: &[&str] = &["n", "count", "rows", "cols", "teeth"];

impl Measure {
    /// Some of all there is.
    pub const PART: Measure = Measure::Within(0.0, 1.0, "it goes from 0 to 1, or to 100%");
    /// Light: how often it is doubled, or halved.
    pub const STOPS: Measure = Measure::Within(-20.0, 20.0, "it is in stops, 1 is twice as bright and 20 are the most");
    pub const LOUDNESS: Measure = Measure::Within(-60.0, 60.0, "it is in decibels, 6 is twice as loud and 60 are the most");

    /// What a number of a built-in shape or lamp is.
    pub fn built_in(name: &str, d: D) -> Measure {
        match d {
            D::Req if COUNTS.contains(&name) => Measure::Count,
            D::Req | D::Size(_) => Measure::Length,
            D::Much(usual) if usual > 0.0 && LENGTHS.contains(&name) => Measure::Length,
            D::Much(_) => Measure::Share,
            _ => Measure::Free,
        }
    }

    /// The same for a parameter of the library, by its name and its default:
    /// what is more than nothing by itself has no opposite.
    pub fn of(p: &Param) -> Measure {
        match p.name.as_str() {
            n if LENGTHS.contains(&n) => Measure::Length,
            n if COUNTS.contains(&n) => Measure::Count,
            _ if p.default.as_ref().is_some_and(|e| e.span().is_some_and(|(least, _)| least > 0.0)) => Measure::Share,
            _ => Measure::Free,
        }
    }

    /// What is wrong with such a number. One that is `timed` is another one a
    /// moment later.
    pub fn refuses(self, v: f32, timed: bool) -> Option<&'static str> {
        let less = |least: f32| v < -DUST || !timed && v < least;
        let none = less(f32::MIN_POSITIVE);
        match self {
            Measure::Free => None,
            Measure::Place => (v.abs() > MOST).then_some("nothing can be farther away than 100 km"),
            // What moves out of it stays at the end.
            Measure::Within(least, most, means) => (!timed && !(least - DUST..=most + DUST).contains(&v)).then_some(means),
            Measure::Length if v > MOST => Some("nothing can be larger than 100 km"),
            _ if v > MOST => Some("that is more than there can be"),
            Measure::Length if none => Some("a length is more than 0"),
            Measure::Length if v < LEAST && !timed => Some("nothing can be smaller than 0.0001 mm"),
            // They are rounded.
            Measure::Count if less(0.5) => Some("it has to be 1 or more"),
            Measure::Share if v < -DUST => Some("it cannot be less than 0"),
            _ => None,
        }
    }
}

impl Builder<'_> {
    /// Are these lines of the author's, who is told what cannot be?
    pub(crate) fn is_authors(&self) -> bool {
        self.env.voice != Voice::Library
    }
}

impl Got {
    /// Refuse what `name` cannot be. `usual` is what it is when nobody says
    /// anything.
    pub(crate) fn check(&self, name: &str, m: Measure, usual: Option<String>) -> Result<()> {
        let given = self.vals.get(name);
        match (given.and_then(|v| v.nums()), self.origins.get(name)) {
            (Some(v), Some(o)) => {
                let unit = given.map_or(Unit::None, Val::unit);
                if !o.timed && matches!(m, Measure::Length | Measure::Place) && !unit.is_long() {
                    return err(o.at, format!("{name} is a length, not {}", Expr::Num(v[0], unit)));
                }
                check(name, &v, m, usual, o.at, o.timed)
            }
            _ => Ok(()),
        }
    }
}

/// The same for numbers that stand at `at`.
pub(crate) fn check(name: &str, v: &[f32], m: Measure, usual: Option<String>, at: Span, timed: bool) -> Result<()> {
    match v.iter().find_map(|v| Some((v, m.refuses(*v, timed)?))) {
        Some((v, why)) => err(at, format!("{name} is {}: {why}{}", told(*v), usual.map_or(String::new(), |u| format!("; {u} is usual")))),
        None => Ok(()),
    }
}

/// What a formula over points comes to at one of them, as something can be
/// built with it: where it comes to no number, as 1/p.x does in the middle, it
/// counts as nothing.
pub(crate) fn counted(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.clamp(-MOST, MOST) }
}

/// A size as something is built with it: what is less than nothing is nothing.
pub(crate) fn no_less(v: &Val) -> Val {
    let least = |s: &S| s.known().map_or(*s, |v| S::K(v.max(0.0)));
    match v {
        Val::Num(s, unit) => Val::Num(least(s), *unit),
        Val::Vec(all) => Val::Vec(all.iter().map(least).collect()),
        v => v.clone(),
    }
}

/// A number as one would write it down, with the three digits that count.
pub fn told(v: f32) -> String {
    let size = v.abs();
    if size > 0.0 && !(1e-4..1e9).contains(&size) {
        // The way there and back takes the zeros off its end.
        return format!("{v:.2e}").parse().map_or(String::new(), |v: f32| format!("{v:e}"));
    }
    let places = 10u64.pow((2 - size.max(1e-4).log10().floor() as i32).max(0) as u32) as f64;
    format!("{}", (v as f64 * places).round() / places)
}

#[cfg(test)]
mod tests {
    use super::told;

    #[test]
    fn numbers_are_told_with_the_digits_that_count() {
        let written = [-8.0, 0.0, 0.1, 0.0345, 1.2346, 12.346, 1234.6, 2e7, 1e12, 1.0995e12, 1e-12, -1.2346e-12].map(told);
        assert_eq!(written, ["-8", "0", "0.1", "0.0345", "1.23", "12.3", "1235", "20000000", "1e12", "1.1e12", "1e-12", "-1.23e-12"]);
    }
}
