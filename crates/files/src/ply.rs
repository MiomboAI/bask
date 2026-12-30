//! PLY [Turk 1994], in bytes: corners with their normals and triangles with
//! their colours. Metres, y up. The format has no word for parts: every triangle
//! has the number of its own, and the names stand in the lines before.

use crate::model::Model;
use crate::space::METRES;
use std::io::Write;

pub fn ply(model: &Model) -> Vec<u8> {
    let (corners, triangles) = (model.placed().map(|(_, b)| b.p.len()).sum::<usize>(), model.triangles());
    let mut out = format!("ply\nformat binary_little_endian 1.0\ncomment in metres, y up, by em {}\n", env!("CARGO_PKG_VERSION")).into_bytes();
    for (i, (part, _)) in model.placed().enumerate() {
        let _ = writeln!(out, "comment part {i} is {}", part.name.replace('\n', " "));
    }
    let of = |kind: &str, names: &[&str]| names.iter().map(|n| format!("property {kind} {n}\n")).collect::<String>();
    let _ = write!(out, "element vertex {corners}\n{}", of("float", &["x", "y", "z", "nx", "ny", "nz"]));
    let _ = write!(out, "element face {triangles}\nproperty list uchar uint vertex_indices\n{}property uint part\nend_header\n", of("uchar", &["red", "green", "blue", "alpha"]));
    for (part, body) in model.placed() {
        let back = part.xf.inverse();
        for (p, n) in body.p.iter().zip(&body.n) {
            METRES.placed(part, *p).iter().for_each(|c| out.extend((*c as f32).to_le_bytes()));
            back.normal_by_inverse(*n).norm().to_array().iter().for_each(|c| out.extend(c.to_le_bytes()));
        }
    }
    let mut first = 0;
    for (i, (part, body)) in model.placed().enumerate() {
        let tri: Vec<[u32; 3]> = body.outwards(part).collect();
        for ((_, run), stuff) in body.runs.iter().zip(&part.stuffs) {
            let s = &model.stuffs[*stuff];
            let [r, g, b] = s.bytes();
            let like = [r, g, b, (s.alpha() * 255.0).round() as u8];
            for t in &tri[run.clone()] {
                out.push(3);
                t.iter().for_each(|c| out.extend((first + c).to_le_bytes()));
                out.extend(like);
                out.extend((i as u32).to_le_bytes());
            }
        }
        first += body.p.len() as u32;
    }
    out
}
