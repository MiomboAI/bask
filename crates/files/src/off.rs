//! OFF [Geomview, 1986]: places, and triangles between them with their colours, as
//! text. Metres, y up. The names of the parts stand before what they have, as
//! remarks.

use crate::model::Model;
use crate::space::METRES;
use crate::text::{number, numbers};
use std::io::Write;

pub fn off(model: &Model) -> Vec<u8> {
    let joined: Vec<_> = model.placed().map(|(_, b)| b.joints()).collect();
    let mut out = format!("OFF\n# in metres, y up, by em {}\n{} {} 0\n", env!("CARGO_PKG_VERSION"), joined.iter().map(|j| j.0.len()).sum::<usize>(), model.triangles()).into_bytes();
    let told = |out: &mut Vec<u8>, name: &str| {
        let _ = writeln!(out, "# {}", name.replace('\n', " "));
    };
    for ((part, body), (p, _)) in model.placed().zip(&joined) {
        told(&mut out, &part.name);
        let digits = METRES.digits(body.size(&part.xf));
        for p in p {
            numbers(&mut out, METRES.placed(part, *p), digits);
            out.push(b'\n');
        }
    }
    let mut first = 0;
    for ((part, body), (p, joints)) in model.placed().zip(&joined) {
        told(&mut out, &part.name);
        let tri: Vec<[u32; 3]> = body.outwards(&part.xf).collect();
        for ((_, run), stuff) in body.runs.iter().zip(&part.stuffs) {
            let [r, g, b] = model.stuffs[*stuff].bytes();
            let like = format!(" {r} {g} {b}\n");
            for t in &tri[run.clone()] {
                out.push(b'3');
                for i in t {
                    out.push(b' ');
                    number(&mut out, (first + joints[*i as usize]) as f64, 0);
                }
                out.extend(like.bytes());
            }
        }
        first += p.len() as u32;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::{check, sample, Found};
    use em_body::wide::W3;

    #[test]
    fn every_part_comes_back_by_its_remark() {
        let model = sample();
        let text = String::from_utf8(off(&model)).unwrap();
        let mut lines = text.lines().filter(|l| !l.starts_with('#'));
        assert_eq!(lines.next(), Some("OFF"));
        let mut counts = lines.next().unwrap().split(' ').map(|n| n.parse::<usize>().unwrap());
        let (places, faces) = (counts.next().unwrap(), counts.next().unwrap());
        let p: Vec<W3> = lines.by_ref().take(places).map(|l| l.split(' ').map(|n| n.parse::<f64>().unwrap() * 100.0).collect::<Vec<_>>().try_into().unwrap()).collect();
        assert_eq!(lines.count(), faces);
        // The names stand twice: before the places and before the faces.
        let names = model.placed().count();
        let mut found: Vec<(&str, Vec<[usize; 3]>)> = vec![];
        for line in text.lines() {
            match (line.strip_prefix("# "), line.strip_prefix("3 ")) {
                (Some(name), _) => found.push((name, vec![])),
                (_, Some(face)) if found.len() > 1 + names => {
                    let n: Vec<usize> = face.split(' ').map(|n| n.parse().unwrap()).collect();
                    assert_eq!(n.len(), 6);
                    found.last_mut().unwrap().1.push([n[0], n[1], n[2]]);
                }
                _ => {}
            }
        }
        check(&model, &found[1 + names..].iter().map(|(n, tri)| Found::of(n, &p, tri)).collect::<Vec<_>>(), str::to_string);
        assert!(text.contains(" 188 149 89\n"), "oak is light brown on a screen");
    }
}
