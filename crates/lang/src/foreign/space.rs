//! Which way is up for others, and where a body of theirs is. Here the second of three numbers says
//! how high, and a body is where it stands. Elsewhere the height may come last, and a body be where
//! its middle is or one of its corners. What is as high as its own middle stands on the ground, and
//! that tells which was meant. Where nothing does, all that it may be comes out.

use super::settings::POSITION;
use super::Line;
use crate::ast::Expr;
use crate::pieces::{line, pieces, Piece};

/// The bodies that are centred elsewhere. Whatever is made of several parts has its foot at the
/// bottom there as well.
const BODIES: &[&str] = &["ball", "box", "cyl"];
/// A body that goes by one of these here may have its height last.
const CUBES: &[&str] = &["cube", "cuboid"];

/// The lines that `way` may be by the words of somebody who said it like in another language.
pub(super) fn space(said: &[Piece], way: Line) -> Vec<Line> {
    let way = joined(pieces(&line(&way)).0);
    let one_of = |p: Option<&Piece>, all: &[&str]| p.is_some_and(|p| all.iter().any(|w| p.is(w)));
    let says = |all: &[&str]| said.iter().any(|p| one_of(Some(p), all));
    let body = one_of(way.first(), BODIES);
    let moved = one_of(said.first(), POSITION);
    let ours = says(&["at", "from"]) && (!body || one_of(said.first(), BODIES));
    let size = Some(1).filter(|k| says(CUBES) && !says(&["height", "h", "tall"]) && is_triple(&way, *k));
    let place = way.iter().position(|p| p.is("at") || p.is("from")).map(|k| k + 1).filter(|k| !ours && is_triple(&way, *k));
    let Some(other) = height_last(&way, size, place) else { return vec![way] };
    let Some(k) = place else { return both(way, other) };
    let [y, z] = [k + 2, k + 4].map(|k| way[k].number().map_or(0.0, |n| n.0));
    // Nobody puts something under the ground.
    let ways = if z < 0.0 && size.is_none() { vec![way.clone()] } else { both(way.clone(), other) };
    if way[k - 1].is("from") {
        // A camera is above the ground, whichever number says so.
        return if y < 0.0 { ways } else { vec![way] };
    }
    if !body {
        return if y == 0.0 && !moved { vec![way] } else { ways };
    }
    if moved && !way[0].is("ball") && !says(&["center", "centre"]) {
        // Where a body is moved to like this, its foot may be there or its corner.
        let corner = way[0].is("box").then(|| cornered(&ways[ways.len() - 1], k)).flatten();
        return ways.into_iter().chain(corner).collect();
    }
    let Some(feet) = ways.iter().map(|w| foot(w, k)).collect::<Option<Vec<_>>>() else { return vec![] };
    let level: Vec<Line> = feet.iter().filter(|f| f.1).flat_map(|f| f.0.clone()).collect();
    if level.is_empty() { feet.into_iter().flat_map(|f| f.0).collect() } else { level }
}

fn both(way: Line, other: Line) -> Vec<Line> {
    if line(&way) == line(&other) { vec![way] } else { vec![way, other] }
}

/// `at 1 2 3` as `at 1,2,3`.
fn joined(mut way: Line) -> Line {
    let bare = |p: Option<&Piece>| p.is_some_and(|p| p.number().is_some());
    let place = way.iter().position(|p| p.is("at") || p.is("from")).filter(|k| (1..4).all(|i| bare(way.get(k + i))) && !bare(way.get(k + 4)));
    for k in place.into_iter().flat_map(|k| [k + 3, k + 2]) {
        way[k].spaced = false;
        way.insert(k, Piece { text: ",".into(), spaced: false });
    }
    way
}

/// Are there three numbers from `k` on, with commas between them?
fn is_triple(way: &[Piece], k: usize) -> bool {
    let number = |k: usize| way.get(k).is_some_and(|p| p.number().is_some());
    let comma = |k: usize| way.get(k).is_some_and(|p| p.is(","));
    number(k) && comma(k + 1) && number(k + 2) && comma(k + 3) && number(k + 4) && !comma(k + 5)
}

/// The line of somebody for whom the last number says how high, and the second how far away.
fn height_last(way: &Line, size: Option<usize>, place: Option<usize>) -> Option<Line> {
    let mut other = way.clone();
    for k in [size, place].into_iter().flatten() {
        let away = &way[k + 2];
        other[k + 2].text = way[k + 4].text.clone();
        let back = place == Some(k) && away.number()?.0 != 0.0;
        other[k + 4].text = if back { away.times(-1.0)?.text } else { away.text.clone() };
    }
    (size.is_some() || place.is_some()).then_some(other)
}

/// The line `way` with the foot of the body at `k` where its middle was, and whether that is on the
/// ground. If it is not, the place may have been that of its foot after all. Nothing if the line
/// does not say how high the body is.
fn foot(way: &Line, k: usize) -> Option<(Vec<Line>, bool)> {
    let high = way[k + 2].number()?;
    if high.0 == 0.0 {
        return Some((vec![way.clone()], false));
    }
    let half = middle(way)?.number().filter(|h| h.1 == high.1)?;
    let low = high.0 - half.0;
    let level = low.abs() < 1e-3 * half.0;
    let mut other = way.clone();
    if level {
        other.drain(k + 1..k + 3);
    } else {
        other[k + 2].text = Expr::Num(low, high.1).to_string();
    }
    Some((if level { vec![other] } else { vec![way.clone(), other] }, level))
}

/// How high the middle of a body is above its foot, if its line says so.
fn middle(way: &[Piece]) -> Option<Piece> {
    let behind = |names: &[&str]| way.iter().position(|p| names.iter().any(|n| p.is(n))).and_then(|k| way.get(k + 1));
    let bare = sizes(way);
    if let Some(tall) = behind(&["tall"]) {
        return tall.times(0.5);
    }
    match way[0].text.as_str() {
        "ball" => behind(&["r", "radius"]).or(bare.first().copied()).cloned(),
        "cyl" => behind(&["h", "height"]).or(bare.get(1).copied())?.times(0.5),
        _ => behind(&["size"]).or(bare.get(1).copied()).or(bare.first().copied())?.times(0.5),
    }
}

/// The numbers with which a line begins.
fn sizes(way: &[Piece]) -> Vec<&Piece> {
    way[1..].iter().take_while(|p| p.number().is_some() || p.is(",")).filter(|p| !p.is(",")).collect()
}

/// The box `way`, whose height was said last, if the place at `k` was that of its corner: the one to
/// the left and nearest to who sees it.
fn cornered(way: &Line, k: usize) -> Option<Line> {
    let all = sizes(way);
    let [wide, deep] = [all.first()?, all.get(2).or(all.first())?].map(|p| p.number());
    let moved = |p: &Piece, by: f32| p.number().map(|(v, unit)| Expr::Num(v + by, unit).to_string());
    let mut other = way.clone();
    other[k].text = moved(&way[k], wide?.0 * 0.5)?;
    other[k + 4].text = moved(&way[k + 4], deep?.0 * -0.5)?;
    Some(other)
}
