//! COLLADA 1.4.1 [Khronos Group 2008]: XML with a tree of named parts.
//! Centimetres, y up, both said.

use crate::body::Body;
use crate::model::Model;
use crate::space::CENTIMETRES;
use crate::stuff::{shown, Stuff};
use crate::text::{escaped, number, numbers};
use crate::wide::{wide, W3};
use em_base::{Xf, V3};
use std::io::Write;

/// A file has to say when it was made. It would not be the same twice if it
/// did, so it says when such files began.
const DAY: &str = "2004-10-13T00:00:00Z";

pub fn dae(model: &Model) -> Vec<u8> {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<COLLADA xmlns=\"http://www.collada.org/2005/11/COLLADASchema\" version=\"1.4.1\">\n<asset><contributor><authoring_tool>em {}</authoring_tool></contributor><created>{DAY}</created><modified>{DAY}</modified><unit name=\"centimeter\" meter=\"0.01\"/><up_axis>Y_UP</up_axis></asset>\n<library_effects>",
        env!("CARGO_PKG_VERSION")
    )
    .into_bytes();
    model.stuffs.iter().enumerate().for_each(|(k, s)| effect(&mut out, k, s));
    out.extend(b"\n</library_effects>\n<library_materials>");
    for (k, s) in model.stuffs.iter().enumerate() {
        let _ = write!(out, "\n<material id=\"stuff{k}\" name=\"{}\"><instance_effect url=\"#effect{k}\"/></material>", escaped(&s.name));
    }
    out.extend(b"\n</library_materials>\n<library_geometries>");
    for (k, body) in model.bodies.iter().enumerate() {
        let name = model.parts.iter().find(|p| p.body == Some(k)).map_or("", |p| &p.name);
        geometry(&mut out, k, name, body);
    }
    let _ = write!(out, "\n</library_geometries>\n<library_visual_scenes><visual_scene id=\"scene\" name=\"{}\">", escaped(&model.name));
    // Those that a part belongs to are open while it is written.
    let mut open: Vec<usize> = vec![];
    for (i, part) in model.parts.iter().enumerate() {
        while open.last().copied() != part.of && open.pop().is_some() {
            out.extend(b"</node>");
        }
        let _ = write!(out, "\n<node id=\"part{i}\" name=\"{}\">", escaped(&part.name));
        placed(&mut out, &model.local(part));
        if let Some(k) = part.body {
            let _ = write!(out, "<instance_geometry url=\"#body{k}\"><bind_material><technique_common>");
            for (run, stuff) in part.stuffs.iter().enumerate() {
                let _ = write!(out, "<instance_material symbol=\"run{run}\" target=\"#stuff{stuff}\"/>");
            }
            out.extend(b"</technique_common></bind_material></instance_geometry>");
        }
        open.push(i);
    }
    open.iter().for_each(|_| out.extend(b"</node>"));
    out.extend(b"\n</visual_scene></library_visual_scenes>\n<scene><instance_visual_scene url=\"#scene\"/></scene>\n</COLLADA>\n");
    out
}

/// Where a part is within the one it belongs to, row by row.
fn placed(out: &mut Vec<u8>, xf: &Xf) {
    if *xf == Xf::ID {
        return;
    }
    let c = CENTIMETRES.columns(xf);
    out.extend(b"<matrix>");
    for k in 0..3 {
        numbers(out, [c[0][k], c[1][k], c[2][k], c[3][k]], 8);
        out.push(b' ');
    }
    out.extend(b"0 0 0 1</matrix>");
}

fn effect(out: &mut Vec<u8>, k: usize, s: &Stuff) {
    let color = |out: &mut Vec<u8>, name: &str, light: V3| {
        let _ = write!(out, "<{name}><color>");
        numbers(out, shown(light), 4);
        let _ = write!(out, " 1</color></{name}>");
    };
    let _ = write!(out, "\n<effect id=\"effect{k}\"><profile_COMMON><technique sid=\"common\"><phong>");
    color(out, "emission", s.glowing());
    color(out, "diffuse", s.plain() * (1.0 - s.metal));
    color(out, "specular", s.mirrored());
    let _ = write!(
        out,
        "<shininess><float>{:.1}</float></shininess><transparent opaque=\"A_ONE\"><color>1 1 1 1</color></transparent><transparency><float>{:.3}</float></transparency><index_of_refraction><float>{:.3}</float></index_of_refraction></phong></technique></profile_COMMON></effect>",
        s.shine().clamp(0.0, 1000.0),
        s.alpha(),
        s.ior
    );
}

/// Places once each, and beside them the normals.
fn geometry(out: &mut Vec<u8>, k: usize, name: &str, body: &Body) {
    let _ = write!(out, "\n<geometry id=\"body{k}\" name=\"{}\"><mesh>", escaped(name));
    let (p, joints) = body.joints();
    let p: Vec<W3> = p.into_iter().map(wide).collect();
    source(out, &format!("body{k}p"), &p, CENTIMETRES.digits(body.size(&Xf::ID)));
    let n: Vec<W3> = body.n.iter().map(|n| wide(*n)).collect();
    source(out, &format!("body{k}n"), &n, 4);
    let _ = write!(out, "\n<vertices id=\"body{k}v\"><input semantic=\"POSITION\" source=\"#body{k}p\"/></vertices>");
    for (run, (_, all)) in body.runs.iter().enumerate() {
        let _ = write!(
            out,
            "\n<triangles material=\"run{run}\" count=\"{}\"><input semantic=\"VERTEX\" source=\"#body{k}v\" offset=\"0\"/><input semantic=\"NORMAL\" source=\"#body{k}n\" offset=\"1\"/><p>",
            all.len()
        );
        for (c, i) in body.tri[all.clone()].iter().flatten().enumerate() {
            if c > 0 {
                out.push(b' ');
            }
            number(out, joints[*i as usize] as f64, 0);
            out.push(b' ');
            number(out, *i as f64, 0);
        }
        out.extend(b"</p></triangles>");
    }
    out.extend(b"\n</mesh></geometry>");
}

fn source(out: &mut Vec<u8>, id: &str, all: &[W3], digits: usize) {
    let _ = write!(out, "\n<source id=\"{id}\"><float_array id=\"{id}a\" count=\"{}\">", 3 * all.len());
    for (k, v) in all.iter().enumerate() {
        if k > 0 {
            out.push(b' ');
        }
        numbers(out, *v, digits);
    }
    let _ = write!(
        out,
        "</float_array><technique_common><accessor source=\"#{id}a\" count=\"{}\" stride=\"3\"><param name=\"X\" type=\"float\"/><param name=\"Y\" type=\"float\"/><param name=\"Z\" type=\"float\"/></accessor></technique_common></source>",
        all.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::place::Place;
    use crate::read::xml::Tag;
    use crate::read::{check, sample, Found};

    fn triples(source: &Tag) -> Vec<W3> {
        let all = source.one("float_array").numbers();
        let told = source.one("technique_common").one("accessor");
        assert_eq!((all.len(), told.number::<usize>("stride")), (3 * told.number::<usize>("count"), 3));
        all.chunks(3).map(|c| [c[0], c[1], c[2]]).collect()
    }

    fn walk(library: &Tag, node: &Tag, m: Place, out: &mut Vec<Found>) {
        let own = node.all("matrix").next().map_or(Place::HERE, |t| {
            let n = t.numbers();
            assert_eq!(n[12..], [0.0, 0.0, 0.0, 1.0]);
            Place(std::array::from_fn(|c| std::array::from_fn(|r| n[4 * r + c])))
        });
        let m = m.with(own);
        for of in node.all("instance_geometry") {
            let id = of.get("url").strip_prefix('#').unwrap();
            let mesh = library.all("geometry").find(|g| g.get("id") == id).unwrap().one("mesh");
            let source = |url: &str| mesh.all("source").find(|s| Some(s.get("id")) == url.strip_prefix('#')).unwrap();
            let p: Vec<W3> = triples(source(mesh.one("vertices").one("input").get("source"))).into_iter().map(|p| m.at(p)).collect();
            let mut tri = vec![];
            for run in mesh.all("triangles") {
                let n = run.one("p").numbers();
                assert_eq!(n.len(), 6 * run.number::<usize>("count"));
                assert!(of.one("bind_material").one("technique_common").all("instance_material").any(|b| b.get("symbol") == run.get("material")));
                tri.extend(n.chunks(6).map(|c| m.face([c[0], c[2], c[4]].map(|i| i as usize))));
            }
            out.push(Found::of(node.get("name"), &p, &tri));
        }
        node.all("node").for_each(|n| walk(library, n, m, out));
    }

    #[test]
    fn every_part_comes_back_with_its_stuffs() {
        let model = sample();
        let file = Tag::parse(&dae(&model));
        let asset = file.one("asset");
        assert_eq!((asset.one("unit").get("meter"), asset.one("up_axis").text.as_str()), ("0.01", "Y_UP"));
        let mut found = vec![];
        let scene = file.one("library_visual_scenes").one("visual_scene");
        scene.all("node").for_each(|n| walk(file.one("library_geometries"), n, Place::HERE, &mut found));
        check(&model, &found, str::to_string);
        // Three nuts are one mesh, and everything has its name.
        assert_eq!(file.one("library_geometries").all("geometry").map(|g| g.get("name")).collect::<Vec<_>>(), ["oak", "steel", "glass", "steel", "note \"A & B\" <1>"]);
        let stuffs: Vec<&str> = file.one("library_materials").all("material").map(|m| m.get("name")).collect();
        assert_eq!(stuffs, ["oak", "steel", "glass", "paper"]);
    }
}
