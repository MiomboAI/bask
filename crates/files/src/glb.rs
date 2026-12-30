//! glTF 2.0 [Khronos Group 2021]: one binary file (`.glb`), or text that has
//! the numbers in it as letters (`.gltf`). Metres, y up. Copies of a thing
//! share its numbers.
//!
//! A corner is there once for every normal that it has, since a reader looks
//! up both by one number. So that a solid is still known to be closed, a list
//! goes with it of the corners that are one (`EXT_mesh_manifold`).

use crate::body::Body;
use crate::model::Model;
use crate::stuff::Stuff;
use crate::text::{base64, quoted};
use em_base::{Xf, V3};
use std::collections::{BTreeSet, HashMap};

/// A centimetre in metres.
const SCALE: f64 = 0.01;

/// What the numbers in a buffer are of.
const SHORT: u32 = 5123;
const LONG: u32 = 5125;
const FLOAT: u32 = 5126;
/// What a stretch of it is read for.
const CORNERS: u32 = 34962;
const TRIANGLES: u32 = 34963;

pub fn glb(model: &Model) -> Vec<u8> {
    let (mut json, mut data) = document(model, false);
    json.resize(json.len().next_multiple_of(4), b' ');
    data.resize(data.len().next_multiple_of(4), 0);
    let mut out = Vec::with_capacity(json.len() + data.len() + 28);
    out.extend(b"glTF");
    [2, (28 + json.len() + data.len()) as u32, json.len() as u32].iter().for_each(|n| out.extend(n.to_le_bytes()));
    out.extend(b"JSON");
    out.append(&mut json);
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.append(&mut data);
    out
}

pub fn gltf(model: &Model) -> Vec<u8> {
    document(model, true).0
}

/// The text, and the numbers it speaks of. With `inside` they are part of it.
fn document(model: &Model, inside: bool) -> (Vec<u8>, Vec<u8>) {
    let mut b = Buffer::default();
    let kept: Vec<Kept> = model.bodies.iter().map(|body| b.keep(body)).collect();
    let mut extensions = BTreeSet::new();
    let mut meshes: Vec<String> = vec![];
    let mut known: HashMap<(usize, &[usize]), usize> = HashMap::new();
    let mut children: Vec<Vec<usize>> = vec![vec![]; model.parts.len()];
    let mut roots = vec![];
    let mut nodes = vec![];
    for (i, part) in model.parts.iter().enumerate() {
        match part.of {
            Some(k) => children[k].push(i),
            None => roots.push(i),
        }
        let mesh = part.body.map(|k| {
            *known.entry((k, &part.stuffs)).or_insert_with(|| {
                meshes.push(kept[k].mesh(&part.name, &part.stuffs, &mut extensions));
                meshes.len() - 1
            })
        });
        let mesh = mesh.map_or(String::new(), |k| format!(",\"mesh\":{k}"));
        nodes.push(format!("{{\"name\":{}{mesh}{}", quoted(&part.name), placed(&model.local(part))));
    }
    for (node, children) in nodes.iter_mut().zip(children) {
        if !children.is_empty() {
            node.push_str(&format!(",\"children\":{children:?}"));
        }
        node.push('}');
    }
    let materials: Vec<String> = (0..model.stuffs.len()).map(|k| material(model, k, &mut extensions)).collect();
    let mut json = format!(
        "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"em {}\"}},\"scene\":0,\"scenes\":[{{\"name\":{},\"nodes\":{roots:?}}}]",
        env!("CARGO_PKG_VERSION"),
        quoted(&model.name)
    );
    let extensions: Vec<String> = extensions.into_iter().map(quoted).collect();
    let data = if inside { format!(",\"uri\":\"data:application/octet-stream;base64,{}\"", base64(&b.bytes)) } else { String::new() };
    let buffers = vec![format!("{{\"byteLength\":{}{data}}}", b.bytes.len())];
    let lists = [
        ("extensionsUsed", extensions),
        ("nodes", nodes),
        ("meshes", meshes),
        ("materials", materials),
        ("accessors", b.accessors),
        ("bufferViews", b.views),
        ("buffers", buffers),
    ];
    // An empty list is not allowed.
    for (name, list) in lists.iter().filter(|l| !l.1.is_empty()) {
        json.push_str(&format!(",\"{name}\":[{}]", list.join(",")));
    }
    json.push('}');
    (json.into_bytes(), b.bytes)
}

/// Where a part stands, if not where the one stands that it belongs to.
fn placed(xf: &Xf) -> String {
    let o = xf.o.to_array().map(|c| (c as f64 * SCALE) as f32);
    if *xf == (Xf { o: xf.o, ..Xf::ID }) {
        return if xf.o == V3::ZERO { String::new() } else { format!(",\"translation\":{}", list(&o)) };
    }
    let [x, y, z] = [xf.x, xf.y, xf.z].map(|v| v.to_array());
    let columns: Vec<f32> = [x, y, z, o].iter().zip([0.0, 0.0, 0.0, 1.0]).flat_map(|(c, last)| [c[0], c[1], c[2], last]).collect();
    format!(",\"matrix\":{}", list(&columns))
}

fn list(all: &[f32]) -> String {
    let all: Vec<String> = all.iter().map(|v| (v + 0.0).to_string()).collect();
    format!("[{}]", all.join(","))
}

fn material(model: &Model, k: usize, extensions: &mut BTreeSet<&'static str>) -> String {
    let s = &model.stuffs[k];
    let bodies = || model.placed().filter(|(p, _)| p.stuffs.contains(&k)).map(|(_, b)| b);
    let glow = s.glow.max_comp();
    let mut more: Vec<(&'static str, String)> = vec![];
    if glow > 0.0 {
        more.push(("KHR_materials_emissive_strength", format!("\"emissiveStrength\":{glow}")));
    }
    if s.clear > 0.0 {
        more.push(("KHR_materials_transmission", format!("\"transmissionFactor\":{}", s.clear)));
        more.push(("KHR_materials_ior", format!("\"ior\":{}", s.ior)));
        // How thick it is matters to programs that do not follow the light.
        if let Some((volume, area)) = bodies().find(|b| b.is_solid()).filter(|_| !s.thin).map(Body::measure) {
            let thick = (2.0 * volume / area * SCALE) as f32;
            more.push(("KHR_materials_volume", format!("\"thicknessFactor\":{thick}{}", taken(s))));
        }
    }
    if s.coat[0] > 0.0 {
        more.push(("KHR_materials_clearcoat", format!("\"clearcoatFactor\":{},\"clearcoatRoughnessFactor\":{}", s.coat[0], s.coat[1])));
    }
    let mut out = format!(
        "{{\"name\":{},\"pbrMetallicRoughness\":{{\"baseColorFactor\":{},\"metallicFactor\":{},\"roughnessFactor\":{}}}",
        quoted(&s.name),
        list(&[s.color.x, s.color.y, s.color.z, s.cover]),
        s.metal,
        s.rough
    );
    if glow > 0.0 {
        out.push_str(&format!(",\"emissiveFactor\":{}", list(&(s.glow / glow).to_array())));
    }
    if s.cover < 1.0 {
        out.push_str(",\"alphaMode\":\"BLEND\"");
    }
    if s.thin || bodies().any(|b| !b.is_solid()) {
        out.push_str(",\"doubleSided\":true");
    }
    if !more.is_empty() {
        let all: Vec<String> = more.iter().map(|(name, what)| format!("\"{name}\":{{{what}}}")).collect();
        out.push_str(&format!(",\"extensions\":{{{}}}", all.join(",")));
        extensions.extend(more.iter().map(|m| m.0));
    }
    out.push('}');
    out
}

/// What a centimetre of it leaves of white light.
fn taken(s: &Stuff) -> String {
    if s.absorb == V3::ZERO {
        return String::new();
    }
    format!(",\"attenuationDistance\":{SCALE},\"attenuationColor\":{}", list(&(s.absorb * -1.0).map(f32::exp).to_array()))
}

/// The numbers of a model, and what is where among them.
#[derive(Default)]
struct Buffer {
    bytes: Vec<u8>,
    views: Vec<String>,
    accessors: Vec<String>,
}

/// Where the numbers of a body are.
struct Kept {
    corners: usize,
    normals: usize,
    /// The triangles of every run.
    runs: Vec<usize>,
    /// All triangles between corners that are one, and where these differ
    /// from the runs. None if it is not closed.
    solid: Option<(usize, Option<[usize; 2]>)>,
}

impl Buffer {
    /// Note where what has been added since `from` is.
    fn view(&mut self, from: usize, target: Option<u32>) -> usize {
        let target = target.map_or(String::new(), |t| format!(",\"target\":{t}"));
        self.views.push(format!("{{\"buffer\":0,\"byteOffset\":{from},\"byteLength\":{}{target}}}", self.bytes.len() - from));
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        self.views.len() - 1
    }

    fn accessor(&mut self, view: usize, offset: usize, of: u32, count: usize, kind: &str, more: &str) -> usize {
        self.accessors.push(format!("{{\"bufferView\":{view},\"byteOffset\":{offset},\"componentType\":{of},\"count\":{count},\"type\":\"{kind}\"{more}}}"));
        self.accessors.len() - 1
    }

    /// Whole numbers, in as few bytes as those below `end` take.
    fn whole(&mut self, all: impl Iterator<Item = u32>, end: usize) -> u32 {
        // The highest number is kept free: it ends a strip.
        if end <= u16::MAX as usize {
            all.for_each(|i| self.bytes.extend((i as u16).to_le_bytes()));
            SHORT
        } else {
            all.for_each(|i| self.bytes.extend(i.to_le_bytes()));
            LONG
        }
    }

    fn keep(&mut self, body: &Body) -> Kept {
        let (count, sides) = (body.p.len(), 3 * body.tri.len());
        let from = self.bytes.len();
        let of = self.whole(body.tri.iter().flatten().copied(), count);
        let triangles = self.view(from, Some(TRIANGLES));
        let size = if of == SHORT { 2 } else { 4 };
        let runs = body.runs.iter().map(|(_, r)| self.accessor(triangles, 3 * r.start * size, of, 3 * r.len(), "SCALAR", "")).collect();

        let from = self.bytes.len();
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for p in &body.p {
            let p = p.to_array().map(|c| (c as f64 * SCALE) as f32);
            (lo, hi) = (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])));
            p.iter().for_each(|c| self.bytes.extend(c.to_le_bytes()));
        }
        let corners = self.view(from, Some(CORNERS));
        let corners = self.accessor(corners, 0, FLOAT, count, "VEC3", &format!(",\"min\":{},\"max\":{}", list(&lo), list(&hi)));

        let from = self.bytes.len();
        body.n.iter().flat_map(|n| n.to_array()).for_each(|c| self.bytes.extend(c.to_le_bytes()));
        let normals = self.view(from, Some(CORNERS));
        let normals = self.accessor(normals, 0, FLOAT, count, "VEC3", "");

        let solid = body.is_solid().then(|| {
            let joined: Vec<(u32, u32)> = body.tri.iter().flatten().zip(0..).map(|(&i, k)| (k, i, body.one[i as usize])).filter(|(_, i, one)| i != one).map(|(k, _, one)| (k, one)).collect();
            if joined.is_empty() {
                return (self.accessor(triangles, 0, of, sides, "SCALAR", ""), None);
            }
            let from = self.bytes.len();
            let places = self.whole(joined.iter().map(|j| j.0), sides);
            let at = self.view(from, None);
            let from = self.bytes.len();
            self.whole(joined.iter().map(|j| j.1), count);
            let to = self.view(from, None);
            let sparse = format!(",\"sparse\":{{\"count\":{},\"indices\":{{\"bufferView\":{at},\"componentType\":{places}}},\"values\":{{\"bufferView\":{to}}}}}", joined.len());
            let whole = self.accessor(triangles, 0, of, sides, "SCALAR", &sparse);
            (whole, Some([self.accessor(at, 0, places, joined.len(), "SCALAR", ""), self.accessor(to, 0, of, joined.len(), "SCALAR", "")]))
        });
        Kept { corners, normals, runs, solid }
    }
}

impl Kept {
    /// The body as something made of `stuffs`.
    fn mesh(&self, name: &str, stuffs: &[usize], extensions: &mut BTreeSet<&'static str>) -> String {
        let of = |(run, stuff): (&usize, &usize)| format!("{{\"attributes\":{{\"POSITION\":{},\"NORMAL\":{}}},\"indices\":{run},\"material\":{stuff}}}", self.corners, self.normals);
        let runs: Vec<String> = self.runs.iter().zip(stuffs).map(of).collect();
        let solid = self.solid.as_ref().map_or(String::new(), |(all, joined)| {
            extensions.insert("EXT_mesh_manifold");
            let joined = joined.map_or(String::new(), |[at, to]| format!(",\"mergeIndices\":{at},\"mergeValues\":{to}"));
            format!(",\"extensions\":{{\"EXT_mesh_manifold\":{{\"manifoldPrimitive\":{{\"attributes\":{{\"POSITION\":{}}},\"indices\":{all}}}{joined}}}}}", self.corners)
        });
        format!("{{\"name\":{},\"primitives\":[{}]{solid}}}", quoted(name), runs.join(","))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::json::Json;
    use crate::read::{check, sample, Found};
    use crate::wide::W3;

    /// The JSON and the numbers of a `.glb`.
    fn chunks(file: &[u8]) -> (Json, Vec<u8>) {
        let four = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((&file[..4], four(4), four(8), &file[16..20]), (&b"glTF"[..], 2, file.len(), &b"JSON"[..]));
        let end = 20 + four(12);
        assert_eq!((end % 4, end + 8 + four(end), &file[end + 4..end + 8]), (0, file.len(), &b"BIN\0"[..]));
        (Json::parse(&file[20..end]), file[end + 8..].to_vec())
    }

    /// All numbers of an accessor.
    fn numbers(g: &Json, data: &[u8], accessor: &Json) -> Vec<f64> {
        let a = &g.get("accessors").list()[accessor.whole()];
        let part = |view: &Json, offset: usize, of: &Json, count: usize| -> Vec<f64> {
            let view = &g.get("bufferViews").list()[view.whole()];
            let size = if of.whole() as u32 == SHORT { 2 } else { 4 };
            let from = view.get("byteOffset").whole() + offset;
            assert!(from % size == 0 && offset + count * size <= view.get("byteLength").whole(), "it reaches beyond its view");
            let one = |b: &[u8]| match of.whole() as u32 {
                SHORT => u16::from_le_bytes([b[0], b[1]]) as f64,
                LONG => u32::from_le_bytes(b.try_into().unwrap()) as f64,
                _ => f32::from_le_bytes(b.try_into().unwrap()) as f64,
            };
            data[from..from + count * size].chunks(size).map(one).collect()
        };
        let each = if a.get("type").text() == "VEC3" { 3 } else { 1 };
        let mut all = part(a.get("bufferView"), a.get("byteOffset").whole(), a.get("componentType"), each * a.get("count").whole());
        if let Some(s) = a.find("sparse") {
            let (at, to, count) = (s.get("indices"), s.get("values"), s.get("count").whole());
            let at = part(at.get("bufferView"), 0, at.get("componentType"), count);
            for (k, v) in at.iter().zip(part(to.get("bufferView"), 0, a.get("componentType"), count)) {
                all[*k as usize] = v;
            }
        }
        all
    }

    fn triples<T: Copy>(all: &[T]) -> Vec<[T; 3]> {
        all.chunks(3).map(|c| [c[0], c[1], c[2]]).collect()
    }

    /// Every node with a mesh. What says that it is closed is read as it says.
    fn found(g: &Json, data: &[u8]) -> Vec<Found> {
        let nodes = g.get("nodes").list();
        let mut out = vec![];
        let first = &g.get("scenes").list()[0];
        let mut next: Vec<(usize, [W3; 4])> = first.get("nodes").list().iter().rev().map(|n| (n.whole(), [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]])).collect();
        while let Some((k, m)) = next.pop() {
            let node = &nodes[k];
            let turned = |v: &[f64], o: f64| -> W3 { std::array::from_fn(|r| m[0][r] * v[0] + m[1][r] * v[1] + m[2][r] * v[2] + m[3][r] * o) };
            let own = match (node.find("matrix"), node.find("translation")) {
                (Some(a), _) => a.numbers(),
                (_, Some(o)) => [&[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0][..], &o.numbers(), &[1.0]].concat(),
                _ => vec![1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
            };
            let m: [W3; 4] = std::array::from_fn(|c| turned(&own[4 * c..], own[4 * c + 3]));
            if let Some(mesh) = node.find("mesh") {
                let mesh = &g.get("meshes").list()[mesh.whole()];
                let runs = mesh.get("primitives").list();
                let place = runs[0].get("attributes");
                let p = triples(&numbers(g, data, place.get("POSITION")));
                assert!(triples(&numbers(g, data, place.get("NORMAL"))).iter().all(|n| (n.iter().map(|c| c * c).sum::<f64>() - 1.0).abs() < 1e-5));
                let all: Vec<f64> = runs.iter().flat_map(|r| numbers(g, data, r.get("indices"))).collect();
                let solid = mesh.find("extensions").map(|e| numbers(g, data, e.get("EXT_mesh_manifold").get("manifoldPrimitive").get("indices")));
                assert!(solid.iter().flatten().zip(&all).all(|(a, b)| p[*a as usize] == p[*b as usize]), "corners that are one are at one place");
                let world: Vec<W3> = p.iter().map(|p| std::array::from_fn(|r| 100.0 * (m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r]))).collect();
                let mirrored = m[0][0] * (m[1][1] * m[2][2] - m[2][1] * m[1][2]) - m[1][0] * (m[0][1] * m[2][2] - m[2][1] * m[0][2]) + m[2][0] * (m[0][1] * m[1][2] - m[1][1] * m[0][2]) < 0.0;
                let tri = triples(&solid.unwrap_or(all)).iter().map(|t| t.map(|i| i as usize)).map(|[a, b, c]| if mirrored { [a, c, b] } else { [a, b, c] }).collect();
                out.push(Found { name: node.get("name").text().into(), p: world, tri });
            }
            next.extend(node.find("children").into_iter().flat_map(|c| c.list()).rev().map(|c| (c.whole(), m)));
        }
        out
    }

    #[test]
    fn every_part_comes_back_from_both_kinds() {
        let model = sample();
        let (g, data) = chunks(&glb(&model));
        check(&model, &found(&g, &data), str::to_string);
        // The same numbers as text.
        let text = gltf(&model);
        let t = Json::parse(&text);
        let told = t.get("buffers").list()[0].get("uri").text();
        assert_eq!(told.strip_prefix("data:application/octet-stream;base64,"), Some(base64(&data[..g.get("buffers").list()[0].get("byteLength").whole()]).as_str()));
        check(&model, &found(&t, &data), str::to_string);
        assert_eq!(glb(&model), glb(&sample()), "the same bytes every time");
    }

    #[test]
    fn copies_share_their_numbers_and_stand_where_they_belong() {
        let (g, _) = chunks(&glb(&sample()));
        let nodes = g.get("nodes").list();
        let of = |name: &str| nodes.iter().find(|n| n.get("name").text() == name).unwrap_or_else(|| panic!("there is no {name}"));
        let within = |name: &str| of(name).get("children").list().iter().map(|k| nodes[k.whole()].get("name").text()).collect::<Vec<_>>();
        assert_eq!(within("table"), ["oak", "steel", "glass", "row of nut"], "steam has no body");
        assert_eq!(within("row of nut"), ["steel", "steel 2", "steel 3"]);
        let copies: Vec<usize> = of("row of nut").get("children").list().iter().map(|k| nodes[k.whole()].get("mesh").whole()).collect();
        assert!(copies.iter().all(|m| *m == copies[0]), "{copies:?}");
        assert_eq!(g.get("meshes").list().len(), 5);
        assert_eq!(g.get("scenes").list()[0].get("nodes").numbers().len(), 2);
    }

    #[test]
    fn stuffs_say_what_they_are() {
        let (g, _) = chunks(&glb(&sample()));
        let materials = g.get("materials").list();
        let names: Vec<&str> = materials.iter().map(|m| m.get("name").text()).collect();
        assert_eq!(names, ["oak", "steel", "glass", "paper"]);
        let close = |a: &Json, b: &[f64]| a.numbers().iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6);
        let [oak, steel, glass, paper] = [0, 1, 2, 3].map(|k| materials[k].get("pbrMetallicRoughness"));
        assert!(close(oak.get("baseColorFactor"), &[0.5, 0.3, 0.1, 1.0]) && (oak.get("roughnessFactor").number() - 0.4).abs() < 1e-6);
        assert!(steel.get("metallicFactor").number() == 1.0 && close(glass.get("baseColorFactor"), &[1.0; 4]));
        let more = |k: usize, name: &str| materials[k].get("extensions").get(name);
        assert_eq!(more(1, "KHR_materials_clearcoat").get("clearcoatFactor").number(), 0.5);
        assert_eq!(more(2, "KHR_materials_transmission").get("transmissionFactor").number(), 1.0);
        let within = more(2, "KHR_materials_volume");
        assert!(close(within.get("attenuationColor"), &[-0.2, -0.1, -0.3].map(|a: f64| a.exp())) && within.get("attenuationDistance").number() == 0.01);
        assert_eq!(more(3, "KHR_materials_emissive_strength").get("emissiveStrength").number(), 20.0);
        assert!(close(materials[3].get("emissiveFactor"), &[1.0, 0.5, 0.0]) && close(paper.get("baseColorFactor"), &[0.8, 0.8, 0.8, 0.5]));
        assert!(matches!(materials[3].get("doubleSided"), Json::Sure(true)) && materials[0].find("doubleSided").is_none());
        // What is used is said, and nothing else.
        let mut used: Vec<&str> = g.get("extensionsUsed").list().iter().map(Json::text).collect();
        used.sort_unstable();
        assert_eq!(used, ["EXT_mesh_manifold", "KHR_materials_clearcoat", "KHR_materials_emissive_strength", "KHR_materials_ior", "KHR_materials_transmission", "KHR_materials_volume"]);
    }
}
