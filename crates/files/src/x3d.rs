//! VRML 97 and X3D 3.3 [Web3D Consortium]: the same nodes, once with brackets
//! and once as XML. Metres, y up, as both have it. A body is described where it
//! stands first and called by its name after that.

use crate::model::{Model, Part};
use crate::space::METRES;
use crate::stuff::{shown, Stuff};
use crate::text::{escaped, number, numbers, quoted, Words};
use em_base::Xf;
use em_body::wide::{cross, dot, unit, wide, W3};
use em_body::Body;
use std::collections::HashMap;
use std::io::Write;

pub fn wrl(model: &Model) -> Vec<u8> {
    let mut out = b"#VRML V2.0 utf8\n".to_vec();
    for node in scene(model) {
        node.brackets(&mut out);
        out.push(b'\n');
    }
    out
}

pub fn x3d(model: &Model) -> Vec<u8> {
    let mut out = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE X3D PUBLIC \"ISO//Web3D//DTD X3D 3.3//EN\" \"https://www.web3d.org/specifications/x3d-3.3.dtd\">\n<X3D profile=\"Interchange\" version=\"3.3\">\n<Scene>\n".to_vec();
    for node in scene(model) {
        node.xml(&mut out);
        out.push(b'\n');
    }
    out.extend(b"</Scene>\n</X3D>\n");
    out
}

enum Value {
    /// One number or one tuple of them.
    One(Vec<u8>),
    /// As many as there are.
    Many(Vec<u8>),
    Sure(bool),
    Text(String),
}

/// How a node is called for others.
enum Name {
    None,
    Def(String),
    /// It is one that has been there.
    Use(String),
}

struct Node {
    /// Of which field of the one it is in: only brackets say that.
    role: &'static str,
    kind: &'static str,
    name: Name,
    fields: Vec<(&'static str, Value)>,
    within: Vec<Node>,
}

impl Node {
    fn new(role: &'static str, kind: &'static str) -> Node {
        Node { role, kind, name: Name::None, fields: vec![], within: vec![] }
    }

    fn field(mut self, name: &'static str, value: Value) -> Node {
        self.fields.push((name, value));
        self
    }

    fn tuple<const N: usize>(self, name: &'static str, v: [f64; N], digits: usize) -> Node {
        let mut out = vec![];
        numbers(&mut out, v, digits);
        self.field(name, Value::One(out))
    }

    fn brackets(&self, out: &mut Vec<u8>) {
        match &self.name {
            Name::Use(n) => return drop(write!(out, "USE {n}")),
            Name::Def(n) => drop(write!(out, "DEF {n} ")),
            Name::None => {}
        }
        let _ = write!(out, "{} {{", self.kind);
        for (name, value) in &self.fields {
            let _ = write!(out, " {name} ");
            match value {
                Value::One(v) => out.extend(v),
                Value::Many(v) => {
                    out.push(b'[');
                    out.extend(v);
                    out.push(b']');
                }
                Value::Sure(v) => out.extend(if *v { &b"TRUE"[..] } else { b"FALSE" }),
                Value::Text(v) => out.extend(quoted(v).bytes()),
            }
        }
        // Children are many, everything else is one.
        for of in self.within.chunk_by(|a, b| a.role == b.role) {
            let many = of[0].role == "children";
            let _ = write!(out, " {}{}", of[0].role, if many { " [" } else { "" });
            for node in of {
                out.push(if many { b'\n' } else { b' ' });
                node.brackets(out);
            }
            if many {
                out.push(b']');
            }
        }
        out.extend(b" }");
    }

    fn xml(&self, out: &mut Vec<u8>) {
        let _ = write!(out, "<{}", self.kind);
        match &self.name {
            Name::Use(n) => return drop(write!(out, " USE=\"{n}\"/>")),
            Name::Def(n) => drop(write!(out, " DEF=\"{n}\"")),
            Name::None => {}
        }
        for (name, value) in &self.fields {
            let _ = write!(out, " {name}=\"");
            match value {
                Value::One(v) | Value::Many(v) => out.extend(v),
                Value::Sure(v) => drop(write!(out, "{v}")),
                Value::Text(v) => out.extend(escaped(v).bytes()),
            }
            out.push(b'"');
        }
        if self.within.is_empty() {
            out.extend(b"/>");
            return;
        }
        out.push(b'>');
        for node in &self.within {
            if node.role == "children" {
                out.push(b'\n');
            }
            node.xml(out);
        }
        let _ = write!(out, "</{}>", self.kind);
    }
}

fn scene<'a>(model: &'a Model) -> Vec<Node> {
    let mut words = Words::default();
    let names: Vec<String> = model.parts.iter().map(|p| words.word(&p.name)).collect();
    // A body is described where it comes first, and with the colours of its
    // faces, if they have several.
    let mut known: HashMap<(usize, &[usize]), String> = HashMap::new();
    let mut shape = |part: &'a Part, k: usize| {
        let paint = if part.stuffs.len() > 1 { &model.stuffs[..] } else { &[] };
        let own: &[usize] = if paint.is_empty() { &[] } else { &part.stuffs };
        let geometry = match (parted(part), known.get(&(k, own))) {
            (None, _) => faces(&model.bodies[k], Some(part), paint, own),
            (_, Some(name)) => Node { name: Name::Use(name.clone()), ..Node::new("geometry", "IndexedFaceSet") },
            _ => {
                let name = words.word("body");
                known.insert((k, own), name.clone());
                Node { name: Name::Def(name), ..faces(&model.bodies[k], None, paint, own) }
            }
        };
        Node { within: vec![appearance(&model.stuffs[part.stuffs[0]]), geometry], ..Node::new("children", "Shape") }
    };
    let mut nodes: Vec<Node> = vec![];
    for (part, name) in model.parts.iter().zip(names) {
        let from = part.of.map_or([0.0; 3], |k| METRES.point(wide(model.parts[k].xf.o)));
        // One without a turn has its places where they are in the end.
        let (o, turn, size) = parted(part).unwrap_or(([0.0; 3], [0.0; 4], [1.0; 3]));
        let mut node = Node { name: Name::Def(name), ..Node::new("children", "Transform") };
        node = node.tuple("translation", std::array::from_fn::<f64, 3, _>(|k| o[k] - from[k]), 7);
        if turn[3] != 0.0 {
            node = node.tuple("rotation", turn, 7);
        }
        if size != [1.0; 3] {
            node = node.tuple("scale", size, 7);
        }
        node.within.extend(part.body.map(|k| shape(part, k)));
        nodes.push(node);
    }
    // Whatever belongs to a part comes after it, so from the last to the first
    // all that a node holds has been put there before it is put away itself.
    let mut within: Vec<Vec<Node>> = nodes.iter().map(|_| vec![]).collect();
    let mut top = vec![];
    for (i, mut node) in nodes.into_iter().enumerate().rev() {
        node.within.extend(within[i].drain(..).rev());
        model.parts[i].of.map_or(&mut top, |k| &mut within[k]).push(node);
    }
    top.push(Node::new("children", "WorldInfo").field("title", Value::Text(model.name.clone())));
    top.reverse();
    top
}

/// The place, the turn (an axis and an angle) and the sizes along the axes of a
/// part, if these are all that makes it what it is. A slanted one and a mirror
/// image have none.
fn parted(part: &Part) -> Option<(W3, [f64; 4], W3)> {
    let [x, y, z, o] = [part.xf.x, part.xf.y, part.xf.z, part.xf.o].map(wide);
    let m = [unit(x), unit(y), unit(z)];
    if [(0, 1), (1, 2), (2, 0)].iter().any(|(a, b)| dot(m[*a], m[*b]).abs() > 1e-5) || dot(cross(m[0], m[1]), m[2]) < 0.0 {
        return None;
    }
    let size = [x, y, z].map(|v| (dot(v, v).sqrt() * 1e7).round() / 1e7);
    // From a matrix to a turn by way of a quaternion [Shepperd 1978].
    let trace = m[0][0] + m[1][1] + m[2][2];
    let square = [m[0][0], m[1][1], m[2][2], trace].map(|d| (1.0 + 2.0 * d - trace).max(0.0));
    let most = (0..4).max_by(|a, b| square[*a].total_cmp(&square[*b])).expect("one of four");
    let q = match most {
        0 => [square[0], m[0][1] + m[1][0], m[2][0] + m[0][2], m[1][2] - m[2][1]],
        1 => [m[0][1] + m[1][0], square[1], m[1][2] + m[2][1], m[2][0] - m[0][2]],
        2 => [m[2][0] + m[0][2], m[1][2] + m[2][1], square[2], m[0][1] - m[1][0]],
        _ => [m[1][2] - m[2][1], m[2][0] - m[0][2], m[0][1] - m[1][0], square[3]],
    };
    let axis = [q[0], q[1], q[2]];
    let long = dot(axis, axis).sqrt();
    let angle = 2.0 * long.atan2(q[3]);
    let turn = if long < 1e-6 { [0.0; 4] } else { [axis[0] / long, axis[1] / long, axis[2] / long, angle] };
    Some((METRES.point(o), turn, size))
}

fn appearance(s: &Stuff) -> Node {
    // The exponent of a highlight goes up to 128 here.
    let material = Node::new("material", "Material")
        .tuple("diffuseColor", shown(s.plain() * (1.0 - s.metal)), 4)
        .tuple("specularColor", shown(s.mirrored()), 4)
        .tuple("emissiveColor", shown(s.glowing()), 4)
        .tuple("shininess", [(s.shine() / 128.0).clamp(0.0, 1.0) as f64], 4)
        .tuple("transparency", [1.0 - s.alpha() as f64], 4);
    Node { within: vec![material], ..Node::new("appearance", "Appearance") }
}

/// Places once each, and beside them the normals. With `at` they are where that
/// part has them. If there is `paint` every face has a colour of its own, that
/// of its run.
fn faces(body: &Body, at: Option<&Part>, paint: &[Stuff], stuffs: &[usize]) -> Node {
    let (p, joints) = body.joints();
    let digits = METRES.digits(body.size(at.map_or(&Xf::ID, |part| &part.xf)));
    let (mut points, mut vectors, mut places, mut looks) = (vec![], vec![], vec![], vec![]);
    for p in p {
        numbers(&mut points, at.map_or_else(|| METRES.point(wide(p)), |part| METRES.placed(part, p)), digits);
        points.push(b' ');
    }
    let back = at.map(|part| part.xf.inverse());
    for n in &body.n {
        numbers(&mut vectors, wide(back.map_or(*n, |b| b.normal_by_inverse(*n).norm())), 4);
        vectors.push(b' ');
    }
    let tri: Vec<[u32; 3]> = at.map_or_else(|| body.tri.clone(), |part| body.outwards(&part.xf).collect());
    for t in tri {
        for (out, i) in t.iter().flat_map(|i| [(false, joints[*i as usize]), (true, *i)]) {
            let out = if out { &mut looks } else { &mut places };
            number(out, i as f64, 0);
            out.push(b' ');
        }
        places.extend(b"-1 ");
        looks.extend(b"-1 ");
    }
    let mut node = Node::new("geometry", "IndexedFaceSet").field("solid", Value::Sure(body.is_solid())).field("coordIndex", Value::Many(places)).field("normalIndex", Value::Many(looks));
    if !paint.is_empty() {
        let (mut colors, mut of) = (vec![], vec![]);
        for (k, ((_, run), stuff)) in body.runs.iter().zip(stuffs).enumerate() {
            numbers(&mut colors, shown(paint[*stuff].plain()), 4);
            colors.push(b' ');
            run.clone().for_each(|_| {
                number(&mut of, k as f64, 0);
                of.push(b' ');
            });
        }
        node = node.field("colorPerVertex", Value::Sure(false)).field("colorIndex", Value::Many(of));
        node.within.push(Node::new("color", "Color").field("color", Value::Many(colors)));
    }
    node.within.push(Node::new("coord", "Coordinate").field("point", Value::Many(points)));
    node.within.push(Node::new("normal", "Normal").field("vector", Value::Many(vectors)));
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::place::Place;
    use crate::read::xml::Tag;
    use crate::read::{check, sample, Found};

    fn numbers(tag: &Tag, key: &str) -> Vec<f64> {
        tag.find(key).unwrap_or("").split_whitespace().map(|n| n.parse().unwrap()).collect()
    }

    /// A node that is only named is that of this name.
    fn named<'a>(tag: &'a Tag, name: &str) -> Option<&'a Tag> {
        if tag.find("DEF") == Some(name) { Some(tag) } else { tag.within.iter().find_map(|t| named(t, name)) }
    }

    fn walk(scene: &Tag, node: &Tag, m: Place, out: &mut Vec<Found>) {
        let mut own = Place::HERE;
        if let [x, y, z, a] = numbers(node, "rotation")[..] {
            // By the formula of Rodrigues.
            let turned = |v: W3| {
                let (k, s, c) = ([x, y, z], a.sin(), a.cos());
                let (across, along) = (cross(k, v), dot(k, v) * (1.0 - c));
                std::array::from_fn(|i| v[i] * c + across[i] * s + k[i] * along)
            };
            [0, 1, 2].iter().for_each(|&i| own.0[i] = turned(own.0[i]));
        }
        if let [x, y, z] = numbers(node, "scale")[..] {
            assert!(x > 0.0 && y > 0.0 && z > 0.0, "sizes are above nothing");
            [x, y, z].iter().enumerate().for_each(|(i, s)| own.0[i] = own.0[i].map(|c| c * s));
        }
        own.0[3] = numbers(node, "translation").try_into().unwrap();
        let m = m.with(own);
        for shape in node.all("Shape") {
            let faces = shape.one("IndexedFaceSet");
            let faces = faces.find("USE").map_or(faces, |name| named(scene, name).expect("it has been there"));
            let p: Vec<W3> = numbers(faces.one("Coordinate"), "point").chunks(3).map(|c| m.at([c[0], c[1], c[2]]).map(|c| c * 100.0)).collect();
            let tri: Vec<[usize; 3]> = numbers(faces, "coordIndex").chunks(4).map(|c| m.face([c[0], c[1], c[2]].map(|i| i as usize))).collect();
            assert!(numbers(faces, "coordIndex").chunks(4).all(|c| c[3] == -1.0) && numbers(faces, "normalIndex").len() == 4 * tri.len());
            out.push(Found::of(node.get("DEF"), &p, &tri));
        }
        node.all("Transform").for_each(|n| walk(scene, n, m, out));
    }

    #[test]
    fn every_part_comes_back_where_it_is() {
        let model = sample();
        let file = Tag::parse(&x3d(&model));
        let scene = file.one("Scene");
        let mut found = vec![];
        scene.all("Transform").for_each(|n| walk(scene, n, Place::HERE, &mut found));
        // Names are single words there, and none is given twice.
        let names: Vec<String> = found.iter().map(|f| f.name.clone()).collect();
        assert_eq!(names, ["oak", "steel", "glass", "steel_2", "steel_2_2", "steel_3", "note__A___B___1_"]);
        for (f, (part, _)) in found.iter_mut().zip(model.placed()) {
            f.name = part.name.clone();
        }
        check(&model, &found, str::to_string);
        // Two nuts are one mesh; the third is the mirror image, which no turn makes.
        assert_eq!(scene.one("WorldInfo").get("title"), "a_table");
        let text = String::from_utf8(x3d(&model)).unwrap();
        assert_eq!((text.matches(" USE=").count(), text.matches("<Coordinate ").count()), (1, 6));
    }

    #[test]
    fn both_kinds_say_the_same() {
        let model = sample();
        let (new, old) = (String::from_utf8(x3d(&model)).unwrap(), String::from_utf8(wrl(&model)).unwrap());
        let numbers = |text: &str| text.split(|c: char| !(c.is_ascii_digit() || "+-.".contains(c))).filter_map(|w| w.parse::<f64>().ok()).collect::<Vec<_>>();
        assert_eq!(numbers(new.split_once("<Scene>").unwrap().1.split_once("</Scene>").unwrap().0), numbers(old.split_once('\n').unwrap().1));
        assert!(old.starts_with("#VRML V2.0 utf8\n"));
        for (a, b) in [('{', '}'), ('[', ']')] {
            assert_eq!(old.matches(a).count(), old.matches(b).count());
        }
        assert!(old.contains("DEF table Transform {") && old.contains("geometry USE ") && old.contains("solid FALSE"));
    }
}
