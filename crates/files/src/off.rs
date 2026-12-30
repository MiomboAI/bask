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
        let digits = METRES.digits(body, &part.xf);
        for p in p {
            numbers(&mut out, METRES.placed(part, *p), digits);
            out.push(b'\n');
        }
    }
    let mut first = 0;
    for ((part, body), (p, joints)) in model.placed().zip(&joined) {
        told(&mut out, &part.name);
        let tri: Vec<[u32; 3]> = body.outwards(part).collect();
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
