//! PDF 1.6 [ISO 32000-1] of a cut: its outlines from above on a page of their true
//! size, to print and to lay things on. Every part is a layer with its name.

use crate::cut::{drawn, Cut, DIGITS};
use crate::text::{number, numbers};
use em_body::curve::{Curve, P2};
use std::f64::consts::{PI, TAU};
use std::io::Write;

/// Pages are measured in points: so many are a millimetre.
const POINTS: f64 = 72.0 / 25.4;
/// So wide is what is left free around the outlines, mm: no printer reaches the
/// edge of its paper.
const FREE: f64 = 10.0;
/// So many points is a page long at most. One for larger things has larger points.
const LONGEST: f64 = 14_400.0;
/// There are no arcs, only curves of the third degree. One that goes so far round
/// leaves its circle by less than a millionth of the radius.
const ROUND: f64 = PI / 6.0;

/// What a file is made of: things with numbers, from 1 on.
#[derive(Default)]
struct Things {
    out: Vec<u8>,
    /// Where each of them begins.
    begin: Vec<usize>,
}

impl Things {
    fn thing(&mut self, told: &[u8]) {
        self.begin.push(self.out.len());
        let _ = write!(self.out, "{} 0 obj\n", self.begin.len());
        self.out.extend(told);
        self.out.extend(b"\nendobj\n");
    }
}

pub fn pdf(cut: &Cut) -> Vec<u8> {
    let [lo, hi] = cut.bounds();
    let size = [0, 1].map(|k| (10.0 * (hi[k] - lo[k]) + 2.0 * FREE) * POINTS);
    let point = (size[0].max(size[1]) / LONGEST).ceil();
    let scale = POINTS / point;

    // On the page all is told in millimetres, as in the film.
    let mut page = vec![];
    number(&mut page, scale, 9);
    page.extend(b" 0 0 ");
    number(&mut page, scale, 9);
    page.push(b' ');
    numbers(&mut page, [0, 1].map(|k| (FREE - 10.0 * lo[k]) * scale), DIGITS);
    page.extend(b" cm\n");
    number(&mut page, cut.fine(), DIGITS);
    page.extend(b" w");
    // The first five things are the same in every file, and then come the layers.
    let layers = 6..6 + cut.parts.len();
    for (layer, part) in layers.clone().zip(&cut.parts) {
        let _ = write!(page, "\n/OC /L{layer} BDC");
        part.curves.iter().for_each(|c| curve(&mut page, c));
        page.extend(b"\nEMC");
    }

    let all = |name: &str| layers.clone().map(|l| format!("{name}{l} 0 R")).collect::<Vec<_>>().join(" ");
    let mut file = Things { out: b"%PDF-1.6\n".to_vec(), ..Things::default() };
    file.thing(format!("<< /Type /Catalog /Pages 2 0 R /OCProperties << /OCGs [{0}] /D << /Order [{0}] >> >> >>", all("")).as_bytes());
    file.thing(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    let mut sheet = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ".to_vec();
    numbers(&mut sheet, size.map(|s| s / point), DIGITS);
    let named = layers.clone().map(|l| format!("/L{l} {l} 0 R")).collect::<Vec<_>>().join(" ");
    let _ = write!(sheet, "] /UserUnit {point} /Contents 4 0 R /Resources << /Properties << {named} >> >> >>");
    file.thing(&sheet);
    file.thing(&[format!("<< /Length {} >>\nstream\n", page.len()).as_bytes(), &page, b"\nendstream"].concat());
    let mut title = format!("{}, cut at ", cut.name).into_bytes();
    number(&mut title, 10.0 * cut.at, DIGITS);
    title.extend(b" mm");
    file.thing(format!("<< /Title {} >>", words(&String::from_utf8_lossy(&title))).as_bytes());
    cut.parts.iter().for_each(|p| file.thing(format!("<< /Type /OCG /Name {} >>", words(&p.name)).as_bytes()));

    // The table of them all has lines of the same length.
    let Things { mut out, begin } = file;
    let table = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", begin.len() + 1);
    begin.iter().for_each(|at| out.extend(format!("{at:010} 00000 n \n").bytes()));
    let _ = write!(out, "trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{table}\n%%EOF\n", begin.len() + 1);
    out
}

/// A text outside of the page.
fn words(text: &str) -> String {
    if text.is_ascii() {
        let mut out = String::from("(");
        for c in text.chars() {
            if matches!(c, '(' | ')' | '\\') {
                out.push('\\');
            }
            out.push(c);
        }
        out + ")"
    } else {
        format!("<FEFF{}>", text.encode_utf16().map(|u| format!("{u:04X}")).collect::<String>())
    }
}

fn curve(out: &mut Vec<u8>, c: &Curve) {
    let mut to = |points: &[P2], what: &str| {
        for (k, p) in points.iter().enumerate() {
            out.push(if k == 0 { b'\n' } else { b' ' });
            numbers(out, p.map(|v| 10.0 * v), DIGITS);
        }
        out.extend(what.bytes());
    };
    let closed = match c {
        Curve::Circle { middle, radius } => {
            let from = [middle[0] + radius, middle[1]];
            to(&[from], " m");
            round(from, *middle, TAU).iter().for_each(|p| to(p, " c"));
            true
        }
        Curve::Path { from, steps, closed } => {
            to(&[*from], " m");
            let mut at = *from;
            for s in drawn(steps, *closed) {
                match s.circle(at) {
                    Some((middle, _)) => round(at, middle, s.turn).iter().for_each(|p| to(p, " c")),
                    None => to(&[s.to], " l"),
                }
                at = s.to;
            }
            *closed
        }
    };
    out.extend(if closed { &b"\ns"[..] } else { b"\nS" });
}

/// Curves that go from `from` around `middle`: each by the two places that pull at
/// it and the one where it ends.
fn round(from: P2, middle: P2, turn: f64) -> Vec<[P2; 3]> {
    let pieces = (turn.abs() / ROUND - 1e-6).ceil().max(1.0);
    let each = turn / pieces;
    let pull = 4.0 / 3.0 * (0.25 * each).tan();
    // As seen from the middle.
    let place = |k: f64| {
        let (s, c) = (k * each).sin_cos();
        let (x, y) = (from[0] - middle[0], from[1] - middle[1]);
        [c * x - s * y, s * x + c * y]
    };
    let piece = |k: usize| {
        let (a, b) = (place(k as f64), place(k as f64 + 1.0));
        [[a[0] - pull * a[1], a[1] + pull * a[0]], [b[0] + pull * b[1], b[1] - pull * b[0]], b].map(|[x, y]| [middle[0] + x, middle[1] + y])
    };
    (0..pieces as usize).map(piece).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cut::{tests::cut_sample, Section};
    use em_body::curve::Step;

    /// What a file is made of, as its table has it.
    fn things(file: &str) -> Vec<&str> {
        let (_, end) = file.split_once("\nstartxref\n").unwrap();
        let table = file[end.strip_suffix("\n%%EOF\n").unwrap().parse().unwrap()..].strip_prefix("xref\n0 ").unwrap();
        let (count, lines) = table.split_once('\n').unwrap();
        let count: usize = count.parse().unwrap();
        assert!(lines[20 * count..].starts_with(&format!("trailer\n<< /Size {count} /Root 1 0 R /Info 5 0 R >>\n")));
        let thing = |k: usize| {
            let at = lines[20 * k..][..20].strip_suffix(" 00000 n \n").unwrap();
            file[at.parse().unwrap()..].strip_prefix(&format!("{k} 0 obj\n")).unwrap().split_once("\nendobj\n").unwrap().0
        };
        (1..count).map(thing).collect()
    }

    /// The numbers that follow on `name`.
    fn numbers_of(thing: &str, name: &str) -> Vec<f64> {
        thing.split_once(name).unwrap().1.split([' ', '[', ']']).skip_while(|w| w.is_empty()).map_while(|w| w.parse().ok()).collect()
    }

    fn page(all: &[&'static str]) -> &'static str {
        let (told, rest) = all[3].split_once(" >>\nstream\n").unwrap();
        let page = rest.strip_suffix("\nendstream").unwrap();
        assert_eq!(told, format!("<< /Length {}", page.len()));
        page
    }

    /// What is on the page, by layers, and how far its lines are from the lower left
    /// corner of that and how far they go, in millimetres.
    fn read(file: Vec<u8>) -> (Vec<Section>, [P2; 2], P2) {
        let all = things(String::from_utf8(file).unwrap().leak());
        let point = numbers_of(all[2], "/UserUnit")[0];
        let size = numbers_of(all[2], "/MediaBox");
        assert!(size[..2] == [0.0; 2] && size[2..].iter().all(|s| *s <= LONGEST), "{size:?}");
        let (mut parts, mut reach, mut to_page) = (vec![], [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], vec![]);
        let (mut n, mut line, mut name) = (vec![], Vec::<P2>::new(), "");
        for word in page(&all).split_whitespace() {
            match word {
                "cm" => to_page = std::mem::take(&mut n),
                "BDC" => {
                    let thing = all[2].split_once(&format!("{name} ")).unwrap().1.split_once(" 0 R").unwrap().0.parse::<usize>().unwrap();
                    parts.push(Section { name: all[thing - 1].strip_prefix("<< /Type /OCG /Name (").unwrap().strip_suffix(") >>").unwrap().into(), curves: vec![] });
                }
                "m" => line = vec![[n[0], n[1]]],
                "l" => line.push([n[0], n[1]]),
                "c" => {
                    let from = *line.last().unwrap();
                    line.extend([0.25, 0.5, 0.75, 1.0].map(|t: f64| {
                        let u = 1.0 - t;
                        [0, 1].map(|k| u * u * u * from[k] + 3.0 * u * u * t * n[k] + 3.0 * u * t * t * n[2 + k] + t * t * t * n[4 + k])
                    }));
                }
                "s" | "S" => {
                    for p in &line {
                        for k in 0..2 {
                            let at = (p[k] * to_page[3 * k] + to_page[4 + k]) * point / POINTS;
                            reach[0][k] = reach[0][k].min(at);
                            reach[1][k] = reach[1][k].max(at);
                        }
                    }
                    line.dedup();
                    if line.len() > 1 && line[0] == line[line.len() - 1] {
                        line.pop();
                    }
                    let line: Vec<P2> = line.iter().map(|p| p.map(|v| v / 10.0)).collect();
                    parts.last_mut().unwrap().curves.push(Curve::through(&line, word == "s", 1e-5).unwrap());
                }
                "w" | "EMC" => {}
                _ if word.starts_with('/') => name = word,
                _ => {
                    n.push(word.parse().unwrap());
                    continue;
                }
            }
            n.clear();
        }
        (parts, reach, [2, 3].map(|k| size[k] * point / POINTS))
    }

    #[test]
    fn outlines_come_back_at_their_true_size() {
        for at in [80.0, 74.4] {
            let cut = cut_sample(at);
            let (parts, [near, far], size) = read(pdf(&cut));
            cut.is_like(&parts);
            let [lo, hi] = cut.bounds();
            for k in 0..2 {
                assert!((near[k] - FREE).abs() < 2e-3 && (far[k] - near[k] - 10.0 * (hi[k] - lo[k])).abs() < 3e-3 && (size[k] - far[k] - FREE).abs() < 3e-3, "{near:?} {far:?} {size:?}");
            }
        }
    }

    fn alone(name: &str, curve: Curve) -> Cut {
        Cut { name: name.into(), at: 1.0, parts: vec![Section { name: "ear".into(), curves: vec![curve] }] }
    }

    #[test]
    fn what_is_larger_than_a_page_may_be_has_larger_points() {
        let steps = [[2003.0, -4.0], [2003.0, 996.0], [3.0, -4.0]].map(|to| Step { to, turn: 0.0 }).to_vec();
        let cut = alone("it", Curve::Path { from: [3.0, -4.0], steps, closed: true });
        let (parts, [near, far], size) = read(pdf(&cut));
        assert!((far[0] - near[0] - 20_000.0).abs() < 0.01 && (size[1] - 10_020.0).abs() < 0.01, "{near:?} {far:?} {size:?}");
        cut.is_like(&parts);
    }

    #[test]
    fn round_corners_keep_their_sides() {
        let steps = |turn: f64| vec![Step { to: [1.0, 0.0], turn: 0.0 }, Step { to: [1.0, 2.0], turn }, Step { to: [0.0, 0.0], turn: 0.0 }];
        for turn in [PI / 2.0, -PI / 2.0, 1.5 * PI, -1.5 * PI] {
            let cut = alone("it", Curve::Path { from: [0.0; 2], steps: steps(turn), closed: true });
            cut.is_like(&read(pdf(&cut)).0);
        }
    }

    #[test]
    fn a_name_is_told_in_every_language() {
        assert_eq!(["a (b\\c)", "Öse"].map(words), ["(a \\(b\\\\c\\))", "<FEFF00D600730065>"]);
        let file = String::from_utf8(pdf(&alone("Öse", Curve::Circle { middle: [0.0; 2], radius: 1.0 }))).unwrap();
        assert!(things(&file)[4].starts_with("<< /Title <FEFF00D6"));
    }
}
