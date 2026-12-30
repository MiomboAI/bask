//! PLY [Turk 1994], in bytes: corners with their normals and triangles with
//! their colours. Metres, y up. The format has no word for parts: every triangle
//! has the number of its own, and the names stand in the lines before.

use crate::model::Model;
use crate::space::METRES;
use std::io::Write;

pub fn ply(model: &Model) -> Vec<u8> {
    let parts: Vec<_> = model.placed().map(|(part, body)| METRES.single(part, body)).collect();
    let (corners, triangles) = parts.iter().fold((0, 0), |(p, t), (q, u)| (p + q.len(), t + u.len()));
    let mut out = format!("ply\nformat binary_little_endian 1.0\ncomment in metres, y up, by em {}\n", env!("CARGO_PKG_VERSION")).into_bytes();
    for (i, (part, _)) in model.placed().enumerate() {
        let _ = writeln!(out, "comment part {i} is {}", part.name.replace('\n', " "));
    }
    let of = |kind: &str, names: &[&str]| names.iter().map(|n| format!("property {kind} {n}\n")).collect::<String>();
    let _ = write!(out, "element vertex {corners}\n{}", of("float", &["x", "y", "z", "nx", "ny", "nz"]));
    let _ = write!(out, "element face {triangles}\nproperty list uchar uint vertex_indices\n{}property uint part\nend_header\n", of("uchar", &["red", "green", "blue", "alpha"]));
    for ((part, body), (p, _)) in model.placed().zip(&parts) {
        let back = part.xf.inverse();
        for (p, n) in p.iter().zip(&body.n) {
            let n = back.normal_by_inverse(*n).norm().to_array();
            p.iter().chain(&n).for_each(|c| out.extend(c.to_le_bytes()));
        }
    }
    let mut first = 0;
    for (i, ((part, _), (p, tri))) in model.placed().zip(&parts).enumerate() {
        let like = |s: &usize| {
            let [r, g, b] = model.stuffs[*s].bytes();
            [r, g, b, (model.stuffs[*s].alpha() * 255.0).round() as u8]
        };
        let colors: Vec<[u8; 4]> = part.stuffs.iter().map(like).collect();
        for (run, t) in tri {
            out.push(3);
            t.iter().for_each(|c| out.extend((first + c).to_le_bytes()));
            out.extend(colors[*run]);
            out.extend((i as u32).to_le_bytes());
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
    fn every_part_comes_back_with_its_colours() {
        let model = sample();
        let file = ply(&model);
        let end = file.windows(11).position(|w| w == b"end_header\n").unwrap() + 11;
        let head = std::str::from_utf8(&file[..end]).unwrap();
        let count = |what: &str| head.split_once(&format!("element {what} ")).unwrap().1.lines().next().unwrap().parse::<usize>().unwrap();
        let (corners, faces) = file[end..].split_at(24 * count("vertex"));
        assert_eq!(faces.len(), (1 + 12 + 4 + 4) * count("face"));
        let single = |b: &[u8]| f32::from_le_bytes(b.try_into().unwrap()) as f64 * 100.0;
        let whole = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap()) as usize;
        let p: Vec<W3> = corners.chunks(24).map(|c| [single(&c[..4]), single(&c[4..8]), single(&c[8..12])]).collect();
        let names: Vec<&str> = head.lines().filter_map(|l| l.strip_prefix("comment part ")?.split_once(" is ")).map(|n| n.1).collect();
        let mut parts: Vec<Vec<[usize; 3]>> = vec![vec![]; names.len()];
        for f in faces.chunks(21) {
            parts[whole(&f[17..])].push([whole(&f[1..5]), whole(&f[5..9]), whole(&f[9..13])]);
        }
        let found: Vec<Found> = names.iter().zip(&parts).map(|(n, tri)| Found::new(n, &p, tri)).collect();
        check(&model, &found, str::to_string);
        assert_eq!(faces[13..17], [188, 149, 89, 255], "oak is light brown on a screen");
    }
}
