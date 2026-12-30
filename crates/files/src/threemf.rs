//! 3MF [3MF Consortium 2015]: what printers of things take today, a zip file
//! with the model as XML in it. Millimetres, z up. A solid is one there by its
//! corners, copies are told by where they are, and everything has its name.

use crate::body::Body;
use crate::model::{Model, Part};
use crate::space::PRINTED;
use crate::text::{escaped, number, numbers};
use crate::wide::wide;
use crate::zip::{zip, Member};
use em_base::Xf;
use std::collections::HashMap;
use std::io::Write;

const TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#;

const START: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#;

pub fn threemf(model: &Model) -> Vec<u8> {
    let member = |name, data| Member { name, data };
    zip(vec![member("[Content_Types].xml", TYPES.into()), member("_rels/.rels", START.into()), member("3D/3dmodel.model", document(model))])
}

/// Number of the list of materials.
const STUFFS: usize = 1;

/// The objects of a model. Whoever is spoken of has to come first: bodies, and
/// parts before what holds them.
struct Objects<'a> {
    model: &'a Model,
    out: Vec<u8>,
    last: usize,
    /// Bodies made of something, by their numbers, and the first part of each.
    made: HashMap<(usize, &'a [usize]), (usize, usize)>,
}

fn document(model: &Model) -> Vec<u8> {
    let mut out = br#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">"#.to_vec();
    let _ = write!(out, "\n<metadata name=\"Title\">{}</metadata><metadata name=\"Application\">em {}</metadata>", escaped(&model.name), env!("CARGO_PKG_VERSION"));
    let _ = write!(out, "\n<resources>\n<basematerials id=\"{STUFFS}\">");
    for s in &model.stuffs {
        let [r, g, b] = s.bytes();
        let _ = write!(out, "<base name=\"{}\" displaycolor=\"#{r:02X}{g:02X}{b:02X}{:02X}\"/>", escaped(&s.name), (s.alpha() * 255.0).round() as u8);
    }
    out.extend(b"</basematerials>");
    let mut objects = Objects { model, out, last: STUFFS, made: HashMap::new() };
    let mut within: Vec<Vec<usize>> = vec![vec![]; model.parts.len()];
    let mut top = vec![];
    model.parts.iter().enumerate().for_each(|(i, p)| p.of.map_or(&mut top, |k| &mut within[k]).push(i));
    let mut number = vec![0; model.parts.len()];
    for i in 0..model.parts.len() {
        objects.body(i);
    }
    for (i, part) in model.parts.iter().enumerate().rev() {
        number[i] = objects.part(i, part, &within[i], &number);
    }
    let mut out = objects.out;
    out.extend(b"\n</resources>\n<build>");
    for i in top {
        let _ = write!(out, "\n<item objectid=\"{}\"", number[i]);
        placed(&mut out, model, &model.parts[i]);
    }
    out.extend(b"\n</build>\n</model>\n");
    out
}

/// Where a part is within what it belongs to, if not at the same place.
fn placed(out: &mut Vec<u8>, model: &Model, part: &Part) {
    let columns = PRINTED.columns(&model.local(part));
    if columns != [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]] {
        out.extend(b" transform=\"");
        for c in &columns[..3] {
            numbers(out, *c, 7);
            out.push(b' ');
        }
        numbers(out, columns[3], 6);
        out.push(b'"');
    }
    out.extend(b"/>");
}

impl<'a> Objects<'a> {
    /// Begin an object; what number does it have?
    fn begin(&mut self, name: &str) -> usize {
        self.last += 1;
        let _ = write!(self.out, "\n<object id=\"{}\" name=\"{}\"", self.last, escaped(name));
        self.last
    }

    /// The body of part `i`, unless it is there.
    fn body(&mut self, i: usize) {
        let part = &self.model.parts[i];
        let Some(k) = part.body.filter(|k| !self.made.contains_key(&(*k, &part.stuffs[..]))) else { return };
        let new = self.begin(&part.name);
        self.made.insert((k, &part.stuffs), (new, i));
        let body = &self.model.bodies[k];
        mesh(&mut self.out, body, &part.stuffs);
    }

    /// A part by what it is made of. A body goes by the name of the first part
    /// that has it; a copy has only its own name and where to look.
    fn part(&mut self, i: usize, part: &Part, within: &[usize], number: &[usize]) -> usize {
        let body = part.body.map(|k| self.made[&(k, &part.stuffs[..])]);
        match body {
            Some((n, first)) if first == i => return n,
            _ => {}
        }
        let new = self.begin(&part.name);
        self.out.extend(b"><components>");
        if let Some((n, _)) = body {
            let _ = write!(self.out, "<component objectid=\"{n}\"/>");
        }
        for &c in within {
            let _ = write!(self.out, "<component objectid=\"{}\"", number[c]);
            placed(&mut self.out, self.model, &self.model.parts[c]);
        }
        self.out.extend(b"</components></object>");
        new
    }
}

fn mesh(out: &mut Vec<u8>, body: &Body, stuffs: &[usize]) {
    // What is no solid must say so.
    let kind = if body.is_solid() { "model" } else { "surface" };
    let _ = write!(out, " type=\"{kind}\" pid=\"{STUFFS}\" pindex=\"{}\"><mesh><vertices>\n", stuffs[0]);
    let (p, joints) = body.joints();
    let digits = PRINTED.digits(body, &Xf::ID);
    for p in p {
        for (name, c) in [&b"<vertex x=\""[..], b"\" y=\"", b"\" z=\""].into_iter().zip(PRINTED.point(wide(p))) {
            out.extend(name);
            number(out, c, digits);
        }
        out.extend(b"\"/>\n");
    }
    out.extend(b"</vertices><triangles>\n");
    for ((_, run), stuff) in body.runs.iter().zip(stuffs) {
        let of = if *stuff == stuffs[0] { String::new() } else { format!("\" pid=\"{STUFFS}\" p1=\"{stuff}") };
        for t in &body.tri[run.clone()] {
            for (name, i) in [&b"<triangle v1=\""[..], b"\" v2=\"", b"\" v3=\""].into_iter().zip(t) {
                out.extend(name);
                number(out, joints[*i as usize] as f64, 0);
            }
            out.extend(of.bytes());
            out.extend(b"\"/>\n");
        }
    }
    out.extend(b"</triangles></mesh></object>");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::inflate::unzip;
    use crate::read::xml::Tag;
    use crate::read::{check, sample, Found};
    use crate::wide::W3;

    const HERE: [W3; 4] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]];

    fn matrix(tag: &Tag) -> [W3; 4] {
        let Some(told) = tag.find("transform") else { return HERE };
        let all: Vec<f64> = told.split(' ').map(|n| n.parse().unwrap()).collect();
        assert_eq!(all.len(), 12);
        std::array::from_fn(|r| std::array::from_fn(|c| all[3 * r + c]))
    }

    fn at(m: &[W3; 4], p: W3) -> W3 {
        std::array::from_fn(|k| m[0][k] * p[0] + m[1][k] * p[1] + m[2][k] * p[2] + m[3][k])
    }

    /// All meshes that are built, by the name of the object that places each: one
    /// that has nothing but another in it is a copy of that.
    fn build(resources: &Tag, of: &Tag, m: [W3; 4], name: Option<&str>, out: &mut Vec<Found>) {
        let object = resources.all("object").find(|o| o.get("id") == of.get("objectid")).expect("it is there");
        let own = matrix(of);
        let turn = |c: W3| at(&[m[0], m[1], m[2], [0.0; 3]], c);
        let m = [turn(own[0]), turn(own[1]), turn(own[2]), at(&m, own[3])];
        let name = name.unwrap_or(object.get("name"));
        if let Some(parts) = object.all("components").next() {
            assert!(object.find("pid").is_none() && !parts.within.is_empty());
            let single = parts.within.len() == 1 && parts.within[0].find("transform").is_none();
            parts.all("component").for_each(|c| build(resources, c, m, single.then_some(name), out));
            return;
        }
        let mesh = object.one("mesh");
        let p: Vec<W3> = mesh.one("vertices").all("vertex").map(|v| at(&m, ["x", "y", "z"].map(|k| v.number(k)))).map(|[x, y, z]| [x / 10.0, z / 10.0, -y / 10.0]).collect();
        let mirrored = crate::wide::six_volumes([m[0], m[1], m[2]]) < 0.0;
        let one = |t: &Tag| [t.number("v1"), t.number(if mirrored { "v3" } else { "v2" }), t.number(if mirrored { "v2" } else { "v3" })];
        let found = Found { name: name.into(), p, tri: mesh.one("triangles").all("triangle").map(one).collect() };
        // What is a model must be closed, with every place there once.
        assert_eq!(object.get("type") == "model", found.open() == 0, "{name}");
        out.push(found);
    }

    #[test]
    fn every_part_comes_back_with_its_name() {
        let model = sample();
        let files = unzip(&threemf(&model));
        assert_eq!(files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["[Content_Types].xml", "_rels/.rels", "3D/3dmodel.model"]);
        let start = Tag::parse(&files[1].1);
        assert_eq!(start.one("Relationship").get("Target"), "/3D/3dmodel.model");
        let m = Tag::parse(&files[2].1);
        assert_eq!(m.get("unit"), "millimeter");
        let mut found = vec![];
        m.one("build").all("item").for_each(|i| build(m.one("resources"), i, HERE, None, &mut found));
        check(&model, &found, str::to_string);
        let colours: Vec<&str> = m.one("resources").one("basematerials").all("base").map(|b| b.get("displaycolor")).collect();
        // Half as bright in light is much more than half on a screen.
        assert_eq!(colours[0], "#BC9559FF");
        // Three nuts are one mesh.
        assert_eq!(m.one("resources").all("object").filter(|o| o.all("mesh").next().is_some()).count(), 5);
    }
}
