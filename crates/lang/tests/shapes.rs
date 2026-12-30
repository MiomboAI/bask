//! What primitives, cuts and coverings make of a source text.

use em_base::V3;
use em_geo::Mesh;
use em_lang::{Cache, Film};
use em_scene::Item;
use std::sync::Arc;

/// The items a source makes, with nothing around them.
fn items(src: &str) -> Vec<Item> {
    let film = Film::compile(&format!("{src}\nvoid")).unwrap_or_else(|e| panic!("{e:?}"));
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

/// It is pressed together first, and then set smaller.
#[test]
fn a_line_is_set_so_that_it_fits() {
    let size = |words: &str| items(&format!("text \"MARLOW\" 9 {words}"))[0].shape.mesh.bounds().size();
    let [free, wide, near, tight] = ["", "within 99", "within 40", "within 20"].map(size);
    assert!(free.x > 45.0 && wide == free);
    assert!((38.0..40.01).contains(&near.x) && near.y == free.y, "{near:?}");
    assert!((19.0..20.01).contains(&tight.x) && tight.y < 0.7 * free.y, "{tight:?}");
}

/// Water on the level is as round as its foot. On a slope it hangs downhill, and
/// where that is too steep for so much of it, it is told.
#[test]
fn water_lies_as_it_would() {
    let bead = |words: &str| items(&format!("bead .4,.4,.17 {words} water"))[0].shape.mesh.clone();
    let middle = |m: &Mesh| {
        let top = m.p.iter().copied().reduce(|a, b| if b.y > a.y { b } else { a }).unwrap();
        assert!(volume(m) > 0.0);
        top.x
    };
    let (level, slope) = (bead(""), bead("slope 60"));
    assert!(middle(&level).abs() < 0.02 && middle(&slope) > 0.02, "{} {}", middle(&level), middle(&slope));
    assert!((volume(&slope) / volume(&level) - 1.0).abs() < 0.12, "{} {}", volume(&slope), volume(&level));
    let film = Film::compile("bead 2,2,1.4 slope 90 water\nvoid").unwrap();
    let e = film.stage(0, Cache::default()).and_then(|mut s| s.scene(0)).err().expect("it runs down");
    assert!(e[0].msg.contains("does not hold"), "{e:?}");
}

/// No two windows are alike, but the same one stays as it is.
#[test]
fn every_pane_has_its_own_rain() {
    let drops = |src: &str| items(src).iter().map(|i| i.shape.mesh.p.clone()).filter(|p| p.len() > 1000).collect::<Vec<_>>();
    let two = drops("rainpane 20 20 at -15,0\nrainpane 20 20 at 15,0");
    assert!(two.len() == 2 && two[0] != two[1]);
    assert_eq!(two, drops("rainpane 20 20 at -15,0\nrainpane 20 20 at 15,0"));
    // A drizzle has left small ones only, and a camera close by gets finer ones.
    let count = |words: &str| drops(&format!("rainpane 20 20 seed 3 runs 0 {words}")).iter().map(Vec::len).sum::<usize>();
    assert!(count("detail 3") > count("") * 5 / 4, "{} {}", count("detail 3"), count(""));
    let deep = |words: &str| drops(&format!("rainpane 20 20 seed 3 runs 0 {words}"))[0].iter().map(|p| p.z.abs()).fold(0.0, f32::max);
    assert!(deep("big .1") < 0.6 * deep("") && deep("greasy 1") > 1.3 * deep(""), "{} {} {}", deep("big .1"), deep(""), deep("greasy 1"));
}

/// Is every edge shared by two triangles that run along it in opposite ways?
fn closed(m: &Mesh) -> bool {
    let key = |i: u32| m.p[i as usize].map(|v| (v * 1e3).round()).map(|v| if v == 0.0 { 0.0 } else { v });
    let key = |i: u32| [key(i).x.to_bits(), key(i).y.to_bits(), key(i).z.to_bits()];
    let mut edges = std::collections::HashMap::new();
    for t in &m.tri {
        for (a, b) in [(0, 1), (1, 2), (2, 0)].map(|(a, b)| (key(t[a]), key(t[b]))).into_iter().filter(|(a, b)| a != b) {
            *edges.entry(if a < b { (a, b) } else { (b, a) }).or_insert(0) += if a < b { 1 } else { -1 };
        }
    }
    edges.values().all(|n| *n == 0)
}

#[test]
fn turned_things_may_be_open_in_the_middle() {
    use std::f32::consts::PI;
    for (src, want) in [
        ("cyl 3 5 hole 1 round 0", PI * 8.0 * 5.0),
        // The section of a ring closes itself.
        ("lathe 3,0 4,0 4,2 3,2", PI * 7.0 * 2.0),
        // A tube: a wall without a floor.
        ("lathe 3,0 3,10 shell .2", 2.0 * PI * 2.9 * 0.2 * 10.0),
        ("lathe 0,0 3,0 3,10 shell .2", PI * 9.0 * 0.2 + 2.0 * PI * 2.9 * 0.2 * 9.8),
    ] {
        let m = &items(src)[0].shape.mesh;
        assert!((volume(m) / want - 1.0).abs() < 0.03, "{src}: {} instead of {want}", volume(m));
        assert!(closed(m), "{src} has a gap");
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

#[test]
fn copies_of_a_kind_share_their_shapes() {
    let i = items("def stone kinds=3 : granite\n  ball 1..2\n    cover 5 ball .3 steel\nrow 20 stone");
    let mut kinds: Vec<*const em_geo::Shape> = i.iter().map(|x| Arc::as_ptr(&x.shape)).collect();
    kinds.sort();
    kinds.dedup();
    assert_eq!((i.len(), kinds.len()), (20, 3));
    assert!(i.iter().enumerate().all(|(k, x)| i[..k].iter().all(|y| y.id != x.id)), "every copy has its own id");
}

#[test]
fn a_definition_hands_its_parameters_on() {
    let color = |src: &str| {
        let i = items(&format!("mat skin ripe=0 : matte\n  color = (ripe,0,0)\ndef fig ripe=.2 : skin\n  ball ripe*0+1 ripe ripe clean\n{src}"));
        i[0].materials[0].program.eval_points(&[em_base::V3::ZERO], 0.0)[0]
    };
    assert_eq!((color("fig"), color("fig ripe .7")), (0.2, 0.7));
}

#[test]
fn grain_runs_along_a_part_however_it_stands_in_the_object() {
    let rings = "mat rings : matte clean\n  color = gray(step(.5,fract(grain.x)))\n";
    let i = items(&format!("{rings}def frame : rings\n  box 30,2,4\n  box 30,2,4 tilt 0,90 at 9,0,9\nframe"));
    assert_eq!((i.len(), i[0].materials.len()), (1, 2), "one mesh, two directions");
    // Does the colour change on the way from the middle along each axis?
    let changes = |m: &em_scene::Material| {
        [V3::X, V3::Y, V3::Z].map(|axis| {
            let red = m.slots.iter().position(|s| *s == em_scene::Slot::ColorR).unwrap();
            let c = m.program.eval(2, |i, k| em_field::at_point(i, axis * (0.2 + 0.5 * k as f32), 0.0)).swap_remove(red);
            c[0] != c[1]
        })
    };
    assert_eq!(changes(&i[0].materials[0]), [true, false, false]);
    assert_eq!(changes(&i[0].materials[1]), [false, true, false]);
}

/// `solid 4,4,4 A B cut C D` is what lies within A and within B, less what lies
/// within both C and D.
#[test]
fn a_solid_heeds_all_its_expressions() {
    let of = |words: &str| {
        let m = items(&format!("solid 4,4,4 {words}"))[0].shape.mesh.clone();
        (m.bounds().size(), m.tri.len())
    };
    let (size, n) = of("len(p.x,p.z)-1.5 p.y-2");
    assert!((size.y - 2.0).abs() < 0.02 && (size.x - 3.0).abs() < 0.02, "{size:?}");
    assert_eq!((size, n), of("(len(p.x,p.z)-1.5,p.y-2)"));
    assert_eq!(of("len(p)-1.5 cut p.x-.5 p.z res .1"), of("len(p)-1.5 cut (p.x-.5,p.z) res .1"));
}

#[test]
fn a_height_that_the_library_gets_wrong_ends_nothing() {
    assert!(items("gear h -8").iter().all(|i| i.shape.mesh.bounds().size().is_finite()));
}
