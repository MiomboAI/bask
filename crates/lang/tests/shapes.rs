//! What primitives, cuts and coverings make of a source text.

use em_geo::Mesh;
use em_lang::{Cache, Film};
use em_scene::Item;
use std::sync::Arc;

fn items(src: &str) -> Vec<Item> {
    let film = Film::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
    let mut stage = film.stage(0, Cache::default()).unwrap_or_else(|e| panic!("{e:?}"));
    stage.scene(0).unwrap_or_else(|e| panic!("{e:?}")).items
}

fn volume(m: &Mesh) -> f32 {
    let one = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| m.p[i as usize]);
        a.dot(b.cross(c)) / 6.0
    };
    m.tri.iter().map(one).sum()
}

#[test]
fn a_cut_shows_the_inner_material() {
    let i = items("solid 4,4,4 len(p-(0,2,0))-2 cut p.y-2.31 matte color=red inner wax");
    let names: Vec<&str> = i[0].materials.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["matte", "wax"]);
    let m = &i[0].shape.mesh;
    for (t, tri) in m.tri.iter().enumerate() {
        let off = tri.iter().map(|&i| m.p[i as usize].y - 2.31).fold(-9.0, f32::max);
        assert!(if m.slot_of(t) == 1 { off.abs() < 1e-3 } else { off < 1e-3 }, "triangle {t}: {off}");
    }
}

#[test]
fn warping_a_primitive_moves_its_points() {
    let i = items("box 10,1,2 warp (p.x,p.y+.02*p.x*p.x,p.z)");
    let b = i[0].shape.mesh.bounds();
    assert!((b.hi.y - 1.5).abs() < 0.02 && b.lo.y.abs() < 1e-3, "{b:?}");
}

#[test]
fn covering_sets_copies_on_all_sides_and_presses_them_in() {
    let src = |press: &str| format!("def berry : matte\n  ball 2\n    cover 60 spiral {press} ball .1 steel\nberry");
    let (plain, pressed) = (items(&src("")), items(&src("press .2")));
    let (a, b) = (&plain[0].shape.mesh, &pressed[0].shape.mesh);
    let studs = |m: &Mesh| {
        let own = (0..m.tri.len()).filter(|&t| m.slot_of(t) == 1).map(|t| m.p[m.tri[t][0] as usize]);
        own.collect::<Vec<_>>()
    };
    let list = studs(a);
    println!("{} items {} studs {:?} {:?}", plain.len(), list.len(), a.bounds(), plain[0].materials.iter().map(|m| m.name.clone()).collect::<Vec<_>>());
    for side in [-1.0, 1.0] {
        assert!(studs(a).iter().any(|p| p.x * side > 1.8) && studs(a).iter().any(|p| (p.y - 2.0) * side > 1.8));
    }
    assert!(volume(b) < volume(a) - 0.1, "{} vs {}", volume(b), volume(a));
}

#[test]
fn shapes_and_materials_are_shared_between_copies() {
    let i = items("row 5 ball 2 matte color=red");
    assert_eq!(i.len(), 5);
    assert!(i.iter().all(|x| Arc::ptr_eq(&x.shape, &i[0].shape) && Arc::ptr_eq(&x.materials[0], &i[0].materials[0])));
}
