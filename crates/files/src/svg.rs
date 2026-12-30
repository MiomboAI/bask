//! SVG 1.1 [W3C 2011] of a cut: its outlines from above in millimetres, as large
//! as they are. Every part is a group with its name, a round outline is a circle,
//! and round corners are parts of circles.

use crate::cut::{Cut, DIGITS};
use crate::text::{escaped, number, numbers, Words};
use em_body::curve::{Curve, P2};
use std::f64::consts::PI;
use std::io::Write;

/// Millimetres, down the page.
fn on_page([x, y]: P2) -> P2 {
    [10.0 * x, -10.0 * y]
}

pub fn svg(cut: &Cut) -> Vec<u8> {
    let [lo, hi] = cut.bounds();
    let (corner, size) = (on_page([lo[0], hi[1]]), [10.0 * (hi[0] - lo[0]), 10.0 * (hi[1] - lo[1])]);
    let mut out = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"".to_vec();
    number(&mut out, size[0], DIGITS);
    out.extend(b"mm\" height=\"");
    number(&mut out, size[1], DIGITS);
    out.extend(b"mm\" viewBox=\"");
    numbers(&mut out, [corner[0], corner[1], size[0], size[1]], DIGITS);
    // Lines that one sees and that hide nothing, however large the thing is.
    out.extend(b"\" fill=\"none\" stroke=\"#000\" stroke-width=\"");
    number(&mut out, size[0].max(size[1]) / 1000.0, DIGITS);
    let _ = write!(out, "\">\n<title>{}, cut at ", escaped(&cut.name));
    number(&mut out, 10.0 * cut.at, DIGITS);
    out.extend(b" mm</title>");
    let mut words = Words::default();
    for part in &cut.parts {
        let _ = write!(out, "\n<g id=\"{}\"><title>{}</title>", words.word(&part.name), escaped(&part.name));
        part.curves.iter().for_each(|c| curve(&mut out, c));
        out.extend(b"\n</g>");
    }
    out.extend(b"\n</svg>\n");
    out
}

fn curve(out: &mut Vec<u8>, c: &Curve) {
    match c {
        Curve::Circle { middle, radius } => {
            let [x, y] = on_page(*middle);
            for (name, v) in [("\n<circle cx=\"", x), ("\" cy=\"", y), ("\" r=\"", 10.0 * radius)] {
                out.extend(name.bytes());
                number(out, v, DIGITS);
            }
            out.extend(b"\"/>");
        }
        Curve::Path { from, steps, closed } => {
            out.extend(b"\n<path d=\"M");
            numbers(out, on_page(*from), DIGITS);
            let mut at = *from;
            // Whoever closes a line draws the last of its sides.
            let drawn = if *closed && steps.last().is_some_and(|s| s.turn == 0.0) { steps.len() - 1 } else { steps.len() };
            for s in &steps[..drawn] {
                match s.circle(at) {
                    Some((_, radius)) => {
                        out.push(b'A');
                        numbers(out, [10.0 * radius, 10.0 * radius], DIGITS);
                        // The longer way round or the shorter, and with the clock or against it.
                        let _ = write!(out, " 0 {} {} ", (s.turn.abs() > PI) as u8, (s.turn < 0.0) as u8);
                    }
                    None => out.push(b'L'),
                }
                numbers(out, on_page(s.to), DIGITS);
                at = s.to;
            }
            out.extend(if *closed { &b"Z\"/>"[..] } else { b"\"/>" });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cut::{tests::cut_sample, Section};
    use crate::read::xml::Tag;
    use em_body::curve::Step;

    /// The curves of a group, as they were before they were on a page.
    fn curves(group: &Tag) -> Vec<Curve> {
        let back = |[x, y]: P2| [x / 10.0, -y / 10.0];
        let mut out = vec![];
        for t in &group.within {
            match t.name.as_str() {
                "circle" => out.push(Curve::Circle { middle: back([t.number("cx"), t.number("cy")]), radius: t.number::<f64>("r") / 10.0 }),
                "path" => {
                    let (told, closed) = t.get("d").strip_suffix('Z').map_or((t.get("d"), false), |d| (d, true));
                    let mut from = [0.0; 2];
                    let mut steps: Vec<Step> = vec![];
                    for (i, _) in told.match_indices(['M', 'L', 'A']) {
                        let one = &told[i + 1..];
                        let n: Vec<f64> = one[..one.find(['M', 'L', 'A']).unwrap_or(one.len())].split(' ').map(|n| n.parse().unwrap()).collect();
                        let to = back([n[n.len() - 2], n[n.len() - 1]]);
                        let at = steps.last().map_or(from, |s| s.to);
                        match n.len() {
                            2 if i == 0 => from = to,
                            2 => steps.push(Step { to, turn: 0.0 }),
                            _ => {
                                let half = ((at[0] - to[0]).hypot(at[1] - to[1]) / (0.2 * n[0])).min(1.0).asin();
                                let turn = if n[3] == 1.0 { 2.0 * (PI - half) } else { 2.0 * half };
                                steps.push(Step { to, turn: if n[4] == 1.0 { -turn } else { turn } });
                            }
                        }
                    }
                    if closed && steps.last().is_some_and(|s| s.to != from) {
                        steps.push(Step { to: from, turn: 0.0 });
                    }
                    out.push(Curve::Path { from, steps, closed });
                }
                _ => assert_eq!(t.name, "title"),
            }
        }
        out
    }

    #[test]
    fn outlines_come_back_in_millimetres() {
        let cut = cut_sample(80.0);
        let file = Tag::parse(&svg(&cut));
        let parts = file.all("g").map(|g| Section { name: g.one("title").text.clone(), curves: curves(g) }).collect();
        cut.is_like(&parts);
        assert_eq!((file.get("width"), file.get("height")), ("65mm", "65mm"));
        assert_eq!(file.one("title").text, "a_table, cut at 800 mm");
    }

    #[test]
    fn round_corners_keep_their_sides() {
        let steps = |turn: f64| vec![Step { to: [1.0, 0.0], turn: 0.0 }, Step { to: [1.0, 2.0], turn }, Step { to: [0.0, 0.0], turn: 0.0 }];
        for turn in [PI / 2.0, -PI / 2.0, 1.5 * PI, -1.5 * PI] {
            let cut = Cut { name: "it".into(), at: 1.0, parts: vec![Section { name: "ear".into(), curves: vec![Curve::Path { from: [0.0; 2], steps: steps(turn), closed: true }] }] };
            let file = Tag::parse(&svg(&cut));
            cut.is_like(&vec![Section { name: "ear".into(), curves: curves(file.one("g")) }]);
        }
    }
}
