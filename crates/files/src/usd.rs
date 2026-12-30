//! USD [Pixar 2016] as text, and the same within a zip file, which telephones
//! open. Centimetres, y up, both said. A thing that stands there several times is
//! described once, and each of them refers to that.

use crate::body::Body;
use crate::model::{Model, Part};
use crate::space::CENTIMETRES;
use crate::stuff::Stuff;
use crate::text::{number, quoted, Words};
use crate::wide::{wide, W3};
use crate::zip::{zip, Lies, Member};
use em_base::{Xf, V3};
use std::collections::HashMap;
use std::io::Write;

/// Where bodies are that several parts have.
const SHARED: &str = "Bodies";
/// Where the materials are, within the model.
const LOOKS: &str = "Looks";

/// The numbers in it can be read where they lie: that takes places that are a
/// multiple of 64.
pub fn usdz(model: &Model) -> Vec<u8> {
    zip(vec![Member { name: "model.usda", data: usda(model) }], Lies::Aligned(64))
}

pub fn usda(model: &Model) -> Vec<u8> {
    let root = Words::default().word(&model.name);
    let mut words = Words::default();
    let looks: Vec<String> = model.stuffs.iter().map(|s| words.word(&s.name)).collect();
    let mut within: Vec<Vec<usize>> = vec![vec![]; model.parts.len()];
    let mut top = vec![];
    model.parts.iter().enumerate().for_each(|(i, p)| p.of.map_or(&mut top, |k| &mut within[k]).push(i));
    let mut stage = Stage { model, looks: looks.iter().map(|l| format!("</{root}/{LOOKS}/{l}>")).collect(), shared: HashMap::new(), within, out: vec![] };
    let _ = write!(stage.out, "#usda 1.0\n(\n    defaultPrim = \"{root}\"\n    doc = \"Made by em {}\"\n    metersPerUnit = 0.01\n    upAxis = \"Y\"\n)\n", env!("CARGO_PKG_VERSION"));
    stage.share();
    let _ = write!(stage.out, "\ndef Xform \"{root}\" (\n    kind = \"component\"\n)\n{{\n    def Scope \"{LOOKS}\"\n    {{");
    for (name, s) in looks.iter().zip(&model.stuffs) {
        look(&mut stage.out, &root, name, s);
    }
    stage.out.extend(b"\n    }\n");
    let mut words = Words::default();
    words.word(LOOKS);
    for i in top {
        stage.part(i, 1, &mut words);
    }
    stage.out.extend(b"}\n");
    stage.out
}

struct Stage<'a> {
    model: &'a Model,
    /// The paths of the materials.
    looks: Vec<String>,
    /// How the bodies are called that several parts have.
    shared: HashMap<usize, String>,
    /// What belongs to every part.
    within: Vec<Vec<usize>>,
    out: Vec<u8>,
}

fn indent(deep: usize) -> String {
    "    ".repeat(deep)
}

impl Stage<'_> {
    /// Describe once what is there several times. Nobody sees a class.
    fn share(&mut self) {
        let mut count = vec![0; self.model.bodies.len()];
        self.model.parts.iter().filter_map(|p| p.body).for_each(|k| count[k] += 1);
        if count.iter().all(|c| *c < 2) {
            return;
        }
        let _ = write!(self.out, "\nclass \"{SHARED}\"\n{{");
        let mut words = Words::default();
        for part in &self.model.parts {
            let Some(k) = part.body.filter(|k| count[*k] > 1 && !self.shared.contains_key(k)) else { continue };
            let name = words.word(&part.name);
            let _ = write!(self.out, "\n    def Mesh \"{name}\"\n    {{\n");
            mesh(&mut self.out, &self.model.bodies[k], 2);
            self.out.extend(b"    }\n");
            self.shared.insert(k, name);
        }
        self.out.extend(b"}\n");
    }

    fn part(&mut self, i: usize, deep: usize, words: &mut Words) {
        let part = &self.model.parts[i];
        let (tab, more) = (indent(deep), indent(deep + 1));
        let name = words.word(&part.name);
        let kind = if part.body.is_some() { "Mesh" } else { "Xform" };
        let mut told = vec![];
        if part.body.is_some() {
            told.push("prepend apiSchemas = [\"MaterialBindingAPI\"]".into());
        }
        if let Some(body) = part.body.and_then(|k| self.shared.get(&k)) {
            told.push(format!("prepend references = </{SHARED}/{body}>"));
        }
        if name != part.name {
            told.push(format!("displayName = {}", quoted(&part.name)));
        }
        let _ = write!(self.out, "\n{tab}def {kind} \"{name}\"");
        if !told.is_empty() {
            let _ = write!(self.out, " (\n{more}{}\n{tab})", told.join(&format!("\n{more}")));
        }
        let _ = write!(self.out, "\n{tab}{{\n");
        placed(&mut self.out, &self.model.local(part), &more);
        if let Some(k) = part.body {
            let body = &self.model.bodies[k];
            if !self.shared.contains_key(&k) {
                mesh(&mut self.out, body, deep + 1);
            }
            self.made_of(part, body, deep + 1);
        }
        let mut words = Words::default();
        for c in std::mem::take(&mut self.within[i]) {
            self.part(c, deep + 1, &mut words);
        }
        let _ = writeln!(self.out, "{tab}}}");
    }

    /// Bind the materials of a part: that of most of it to its mesh, and others to
    /// their triangles.
    fn made_of(&mut self, part: &Part, body: &Body, deep: usize) {
        let tab = indent(deep);
        let _ = writeln!(self.out, "{tab}rel material:binding = {}", self.looks[part.stuffs[0]]);
        if !body.is_solid() || part.stuffs.iter().any(|s| self.model.stuffs[*s].thin) {
            let _ = writeln!(self.out, "{tab}uniform bool doubleSided = 1");
        }
        if body.runs.len() > 1 {
            let _ = writeln!(self.out, "{tab}uniform token subsetFamily:materialBind:familyType = \"nonOverlapping\"");
        }
        for (k, ((_, run), stuff)) in body.runs.iter().zip(&part.stuffs).enumerate().skip(1) {
            let _ = write!(self.out, "\n{tab}def GeomSubset \"run_{k}\" (\n{tab}    prepend apiSchemas = [\"MaterialBindingAPI\"]\n{tab})\n{tab}{{\n{tab}    uniform token elementType = \"face\"\n{tab}    uniform token familyName = \"materialBind\"\n{tab}    int[] indices = [");
            listed(&mut self.out, run.clone(), |out, i| number(out, i as f64, 0));
            let _ = writeln!(self.out, "]\n{tab}    rel material:binding = {}\n{tab}}}", self.looks[*stuff]);
        }
    }
}

/// Where something is within what it belongs to, if not at the same place.
fn placed(out: &mut Vec<u8>, xf: &Xf, tab: &str) {
    if *xf == Xf::ID {
        return;
    }
    let op = if *xf == Xf::translate(xf.o) { "translate" } else { "transform" };
    if op == "translate" {
        let _ = write!(out, "{tab}double3 xformOp:translate = ");
        bracketed(out, wide(xf.o), 6);
    } else {
        let _ = write!(out, "{tab}matrix4d xformOp:transform = ( ");
        for (k, c) in CENTIMETRES.columns(xf).into_iter().enumerate() {
            out.extend(if k > 0 { &b", ("[..] } else { b"(" });
            c.iter().for_each(|c| {
                number(out, *c, 8);
                out.extend(b", ");
            });
            out.extend(if k == 3 { b"1)" } else { b"0)" });
        }
        out.extend(b" )");
    }
    let _ = write!(out, "\n{tab}uniform token[] xformOpOrder = [\"xformOp:{op}\"]\n");
}

fn listed<T>(out: &mut Vec<u8>, all: impl IntoIterator<Item = T>, one: impl Fn(&mut Vec<u8>, T)) {
    for (k, v) in all.into_iter().enumerate() {
        if k > 0 {
            out.extend(b", ");
        }
        one(out, v);
    }
}

fn bracketed(out: &mut Vec<u8>, v: W3, digits: usize) {
    out.push(b'(');
    listed(out, v, |out, c| number(out, c, digits));
    out.push(b')');
}

/// Places once each, and beside them the normals, of which a place has one for
/// every side of an edge.
fn mesh(out: &mut Vec<u8>, body: &Body, deep: usize) {
    let tab = indent(deep);
    let (p, joints) = body.joints();
    let digits = CENTIMETRES.digits(body.size(&Xf::ID));
    let reach = body.bounds(&Xf::ID);
    let _ = write!(out, "{tab}float3[] extent = [");
    listed(out, [reach.lo, reach.hi], |out, v| bracketed(out, wide(v), digits));
    let _ = write!(out, "]\n{tab}int[] faceVertexCounts = [");
    listed(out, &body.tri, |out, _| out.push(b'3'));
    let _ = write!(out, "]\n{tab}int[] faceVertexIndices = [");
    listed(out, body.tri.iter().flatten(), |out, i| number(out, joints[*i as usize] as f64, 0));
    let _ = write!(out, "]\n{tab}point3f[] points = [");
    listed(out, p, |out, p| bracketed(out, wide(p), digits));
    let _ = write!(out, "]\n{tab}normal3f[] primvars:normals = [");
    listed(out, &body.n, |out, n| bracketed(out, wide(*n), 4));
    let _ = write!(out, "] (\n{tab}    interpolation = \"faceVarying\"\n{tab})\n{tab}int[] primvars:normals:indices = [");
    listed(out, body.tri.iter().flatten(), |out, i| number(out, *i as f64, 0));
    let _ = write!(out, "]\n{tab}uniform token subdivisionScheme = \"none\"\n");
}

fn look(out: &mut Vec<u8>, root: &str, name: &str, s: &Stuff) {
    let rgb = |v: V3| {
        let mut out = vec![];
        bracketed(&mut out, wide(v), 5);
        String::from_utf8(out).expect("only digits")
    };
    let _ = write!(
        out,
        r#"
        def Material "{name}"
        {{
            token outputs:surface.connect = </{root}/{LOOKS}/{name}/Shader.outputs:surface>

            def Shader "Shader"
            {{
                uniform token info:id = "UsdPreviewSurface"
                color3f inputs:diffuseColor = {}
                color3f inputs:emissiveColor = {}
                float inputs:roughness = {:.4}
                float inputs:metallic = {:.4}
                float inputs:clearcoat = {:.4}
                float inputs:clearcoatRoughness = {:.4}
                float inputs:opacity = {:.4}
                float inputs:ior = {:.4}
                token outputs:surface
            }}
        }}
"#,
        rgb(s.plain()),
        rgb(s.glowing()),
        s.rough,
        s.metal,
        s.coat[0],
        s.coat[1],
        s.alpha(),
        s.ior
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::inflate::unzip;
    use crate::read::place::Place;
    use crate::read::{check, sample, Found};

    /// What stands between the brackets of one description.
    #[derive(Default)]
    struct Prim {
        path: String,
        kind: String,
        /// Its name and what is said about it before its properties.
        told: HashMap<String, String>,
    }

    impl Prim {
        fn numbers(&self, key: &str) -> Vec<f64> {
            self.told.get(key).unwrap_or_else(|| panic!("{} has no {key}", self.path)).split(|c: char| "()[], ".contains(c)).filter(|w| !w.is_empty()).map(|w| w.parse().unwrap()).collect()
        }
    }

    /// Everything that is described, in order, with its path. Every property and
    /// every bracket has a line of its own.
    fn prims(text: &str) -> Vec<Prim> {
        let mut out: Vec<Prim> = vec![];
        let mut open: Vec<usize> = vec![];
        let mut told = None;
        for line in text.lines().map(str::trim) {
            if let Some((kind, rest)) = line.strip_prefix("def ").or(line.strip_prefix("class ")).and_then(|l| l.split_once('"')) {
                let name = rest.split_once('"').unwrap().0;
                let path = format!("{}/{name}", open.last().map_or("", |k| &out[*k].path));
                assert!(out.iter().all(|p| p.path != path), "{path} is there twice");
                told = Some(out.len());
                out.push(Prim { path, kind: kind.trim().into(), told: [("displayName".into(), name.into())].into() });
            } else if line == "{" {
                open.extend(told.take());
            } else if line == "}" {
                open.pop().unwrap();
            } else if let (Some((key, value)), Some(k)) = (line.split_once(" = "), told.or(open.last().copied())) {
                out[k].told.insert(key.rsplit(' ').next().unwrap().into(), value.into());
            }
        }
        assert!(open.is_empty());
        out
    }

    fn found(text: &str) -> Vec<Found> {
        let all = prims(text);
        let of = |path: &str| all.iter().find(|p| p.path == path).unwrap_or_else(|| panic!("there is no {path}"));
        let mut out = vec![];
        for prim in all.iter().filter(|p| p.kind == "Mesh" && !p.path.starts_with("/Bodies/")) {
            let mut m = Place::HERE;
            for (end, _) in prim.path.match_indices('/').skip(1).chain([(prim.path.len(), "")]) {
                let above = of(&prim.path[..end]);
                let mut own = Place::HERE;
                if above.told.contains_key("xformOp:translate") {
                    own.0[3] = above.numbers("xformOp:translate").try_into().unwrap();
                }
                if above.told.contains_key("xformOp:transform") {
                    let n = above.numbers("xformOp:transform");
                    own = Place(std::array::from_fn(|r| std::array::from_fn(|c| n[4 * r + c])));
                }
                m = m.with(own);
            }
            let body = prim.told.get("references").map_or(prim, |path| of(path.trim_matches(['<', '>'])));
            let p: Vec<W3> = body.numbers("points").chunks(3).map(|c| m.at([c[0], c[1], c[2]])).collect();
            let at = body.numbers("faceVertexIndices");
            assert!(body.numbers("faceVertexCounts") == vec![3.0; at.len() / 3] && body.numbers("primvars:normals:indices").len() == at.len());
            assert!(all.iter().any(|m| m.kind == "Material" && prim.told["material:binding"] == format!("<{}>", m.path)));
            out.push(Found::of(prim.told["displayName"].trim_matches('"'), &p, &at.chunks(3).map(|c| m.face([c[0], c[1], c[2]].map(|i| i as usize))).collect::<Vec<_>>()));
        }
        out
    }

    #[test]
    fn every_part_comes_back_with_its_name() {
        let model = sample();
        let text = String::from_utf8(usda(&model)).unwrap();
        assert!(text.starts_with("#usda 1.0\n") && text.contains("metersPerUnit = 0.01") && text.contains("upAxis = \"Y\""));
        let marks = |name: &str| quoted(name).trim_matches('"').into();
        check(&model, &found(&text), marks);
        // Three nuts are one mesh; of the foot every other triangle is oak.
        assert_eq!((text.matches("point3f[] points").count(), text.matches("references = </Bodies/steel>").count()), (5, 3));
        assert_eq!(prims(&text).iter().find(|p| p.kind == "GeomSubset").unwrap().numbers("indices").len(), 6);
    }

    #[test]
    fn a_package_has_its_numbers_at_multiples_of_64() {
        let file = usdz(&sample());
        let name = u16::from_le_bytes([file[26], file[27]]) as usize + u16::from_le_bytes([file[28], file[29]]) as usize;
        assert_eq!(((30 + name) % 64, &file[8..10]), (0, &[0, 0][..]), "stored, and at its place");
        let inside = unzip(&file);
        assert_eq!((inside.len(), inside[0].0.as_str()), (1, "model.usda"));
        assert_eq!(inside[0].1, usda(&sample()));
    }
}
