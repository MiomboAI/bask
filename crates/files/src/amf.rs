//! AMF [ASTM F2915, 2011]: XML for printers of things that print in colours.
//! Millimetres, z up. Every part is an object by itself where it stands.

use crate::model::Model;
use crate::space::PRINTED;
use crate::stuff::{shown, Stuff};
use crate::text::{escaped, number};
use std::io::Write;

pub fn amf(model: &Model) -> Vec<u8> {
    let version = env!("CARGO_PKG_VERSION");
    let mut out = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<amf unit=\"millimeter\" version=\"1.1\">\n<metadata type=\"name\">{}</metadata><metadata type=\"cad\">em {version}</metadata>", escaped(&model.name)).into_bytes();
    // Material 0 is no material.
    for (k, s) in model.stuffs.iter().enumerate() {
        let _ = write!(out, "\n<material id=\"{}\"><metadata type=\"name\">{}</metadata>{}</material>", k + 1, escaped(&s.name), color(s));
    }
    for (i, (part, body)) in model.placed().enumerate() {
        let _ = write!(out, "\n<object id=\"{}\"><metadata type=\"name\">{}</metadata><mesh><vertices>\n", i + 1, escaped(&part.name));
        let (p, joints) = body.joints();
        let digits = PRINTED.digits(body.size(&part.xf));
        for p in p {
            out.extend(b"<vertex><coordinates>");
            for (name, c) in ["x", "y", "z"].iter().zip(PRINTED.placed(part, p)) {
                let _ = write!(out, "<{name}>");
                number(&mut out, c, digits);
                let _ = write!(out, "</{name}>");
            }
            out.extend(b"</coordinates></vertex>\n");
        }
        // A volume has to be closed, so all of a part is one, and what is of
        // another material than most of it has its own colour.
        let _ = write!(out, "</vertices><volume materialid=\"{}\">\n", part.stuffs[0] + 1);
        let tri: Vec<[u32; 3]> = body.outwards(&part.xf).collect();
        for ((_, run), stuff) in body.runs.iter().zip(&part.stuffs) {
            let own = if *stuff == part.stuffs[0] { String::new() } else { color(&model.stuffs[*stuff]) };
            for t in &tri[run.clone()] {
                out.extend(b"<triangle>");
                out.extend(own.bytes());
                for (name, i) in ["v1", "v2", "v3"].iter().zip(t) {
                    let _ = write!(out, "<{name}>");
                    number(&mut out, joints[*i as usize] as f64, 0);
                    let _ = write!(out, "</{name}>");
                }
                out.extend(b"</triangle>\n");
            }
        }
        out.extend(b"</volume></mesh></object>");
    }
    out.extend(b"\n</amf>\n");
    out
}

fn color(s: &Stuff) -> String {
    let [r, g, b] = shown(s.plain());
    format!("<color><r>{r:.4}</r><g>{g:.4}</g><b>{b:.4}</b><a>{:.4}</a></color>", s.alpha())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::xml::Tag;
    use crate::read::{check, sample, Found};
    use em_body::wide::W3;

    #[test]
    fn every_part_is_an_object_with_one_volume() {
        let model = sample();
        let file = Tag::parse(&amf(&model));
        assert_eq!(file.get("unit"), "millimeter");
        let whole = |t: &Tag, k: &str| t.one(k).text.parse::<usize>().unwrap();
        let object = |o: &Tag| {
            let mesh = o.one("mesh");
            let place = |v: &Tag| -> W3 {
                let [x, y, z] = ["x", "y", "z"].map(|k| v.one("coordinates").one(k).numbers()[0] / 10.0);
                [x, z, -y]
            };
            let volumes: Vec<&Tag> = mesh.all("volume").collect();
            assert_eq!(volumes.len(), 1);
            Found { name: o.one("metadata").text.clone(), p: mesh.one("vertices").all("vertex").map(place).collect(), tri: volumes[0].all("triangle").map(|t| ["v1", "v2", "v3"].map(|k| whole(t, k))).collect() }
        };
        check(&model, &file.all("object").map(object).collect::<Vec<_>>(), escaped);
        // Of the foot, half of it is oak.
        let foot = file.all("object").nth(1).unwrap().one("mesh").one("volume");
        assert_eq!(foot.all("triangle").filter(|t| t.all("color").next().is_some()).count() * 2, foot.all("triangle").count());
        assert_eq!(file.all("material").nth(foot.number::<usize>("materialid") - 1).unwrap().one("metadata").text, "steel");
    }
}
