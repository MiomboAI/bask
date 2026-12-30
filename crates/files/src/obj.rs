//! OBJ and the MTL beside it [Wavefront 1992]: text that everything reads.
//! Metres, y up, which is said in its first line, for the format has no word for
//! it. A place has one number however many normals there are.

use crate::model::Model;
use crate::space::METRES;
use crate::stuff::Stuff;
use crate::text::{number, numbers};
use crate::wide::wide;
use em_base::V3;
use std::io::Write;

/// Digits of a normal behind the point: a tenth of a minute of arc.
const NORMAL: usize = 5;

pub fn obj(model: &Model) -> Vec<u8> {
    let mut out = format!("# in metres, y up, by em {}\nmtllib {}.mtl\n", env!("CARGO_PKG_VERSION"), model.name).into_bytes();
    // Numbers go on from part to part.
    let (mut places, mut normals) = (1, 1);
    for (part, body) in model.placed() {
        let _ = writeln!(out, "o {}", worded(&part.name));
        let (p, joints) = body.joints();
        let digits = METRES.digits(body, &part.xf);
        for p in &p {
            out.extend(b"v ");
            numbers(&mut out, METRES.placed(part, *p), digits);
            out.push(b'\n');
        }
        let back = part.xf.inverse();
        for n in &body.n {
            out.extend(b"vn ");
            numbers(&mut out, wide(back.normal_by_inverse(*n).norm()), NORMAL);
            out.push(b'\n');
        }
        let tri: Vec<[u32; 3]> = body.outwards(part).collect();
        for ((_, run), stuff) in body.runs.iter().zip(&part.stuffs) {
            let _ = writeln!(out, "usemtl {}", worded(&model.stuffs[*stuff].name));
            for t in &tri[run.clone()] {
                out.push(b'f');
                for i in t {
                    out.push(b' ');
                    number(&mut out, (places + joints[*i as usize]) as f64, 0);
                    out.extend(b"//");
                    number(&mut out, (normals + i) as f64, 0);
                }
                out.push(b'\n');
            }
        }
        places += p.len() as u32;
        normals += body.n.len() as u32;
    }
    out
}

pub fn mtl(model: &Model) -> Vec<u8> {
    let mut out = String::new();
    for s in &model.stuffs {
        out.push_str(&stuff(s));
    }
    out.into_bytes()
}

/// The words of 1992, and behind them those that readers know today for
/// roughness, metal and varnish.
fn stuff(s: &Stuff) -> String {
    let rgb = |v: V3| {
        let mut out = vec![];
        numbers(&mut out, wide(v), 4);
        String::from_utf8(out).expect("only digits")
    };
    let mirror = V3::splat(((s.ior - 1.0) / (s.ior + 1.0)).powi(2)).mix(s.plain(), s.metal);
    // The highlight that is as wide as one of that roughness.
    let shine = (2.0 / s.rough.max(0.02).powi(4) - 2.0).clamp(0.0, 1000.0);
    let more = if s.clear > 0.0 { format!("Ni {:.3}\nTf {}\nillum 7\n", s.ior, rgb(s.plain())) } else { "illum 2\n".into() };
    format!(
        "newmtl {}\nKd {}\nKs {}\nNs {shine:.0}\nKe {}\nd {:.3}\n{more}Pr {:.3}\nPm {:.3}\nPc {:.3}\nPcr {:.3}\n",
        worded(&s.name),
        rgb(s.plain() * (1.0 - s.metal)),
        rgb(mirror),
        rgb(s.glow),
        s.alpha(),
        s.rough,
        s.metal,
        s.coat[0],
        s.coat[1]
    )
}

/// A name without spaces: they end it for many readers.
fn worded(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join("_")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::{check, sample, Found};
    use crate::wide::{dot, W3};

    fn read(file: &str) -> Vec<Found> {
        let (mut p, mut n): (Vec<W3>, Vec<W3>) = (vec![], vec![]);
        let mut parts: Vec<(&str, Vec<[usize; 3]>)> = vec![];
        for line in file.lines() {
            let words: Vec<&str> = line.split(' ').collect();
            let three = || std::array::from_fn(|k| words[k + 1].parse::<f64>().unwrap());
            match words[0] {
                "v" => p.push(three().map(|c| c * 100.0)),
                "vn" => n.push(three()),
                "o" => parts.push((words[1], vec![])),
                "f" => {
                    let corner = |k: usize| words[k + 1].split_once("//").map(|(a, b)| (a.parse::<usize>().unwrap() - 1, b.parse::<usize>().unwrap() - 1)).unwrap();
                    assert!(words.len() == 4 && (0..3).all(|k| (dot(n[corner(k).1], n[corner(k).1]) - 1.0).abs() < 1e-4));
                    parts.last_mut().unwrap().1.push([0, 1, 2].map(|k| corner(k).0));
                }
                "#" | "mtllib" | "usemtl" => {}
                _ => panic!("{line}"),
            }
        }
        parts.iter().map(|(name, tri)| Found::of(name, &p, tri)).collect()
    }

    #[test]
    fn every_part_comes_back_with_its_stuffs() {
        let model = sample();
        let text = String::from_utf8(obj(&model)).unwrap();
        assert!(text.starts_with("# in metres, y up"));
        check(&model, &read(&text), worded);
        let library = String::from_utf8(mtl(&model)).unwrap();
        let used: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix("usemtl ")).collect();
        assert_eq!(used, ["oak", "steel", "oak", "glass", "steel", "steel", "steel", "paper"]);
        assert!(used.iter().all(|u| library.contains(&format!("newmtl {u}\n"))));
        assert!(text.contains("\nmtllib a_table.mtl\n"));
    }
}
