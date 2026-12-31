//! Bodies made of others: what `join` and `cut` make of the things below them.

mod measure;

use em_base::Aabb;
use em_lang::{Cache, Film};
use measure::{closed, items, volume, whole};
use std::f32::consts::PI;

/// All that is wrong with a source, each with its line.
fn faults(src: &str) -> Vec<(u32, String)> {
    let film = Film::compile(&format!("{src}\nvoid")).unwrap_or_else(|e| panic!("{e:?}"));
    let made = film.stage(0, Cache::default()).and_then(|mut s| s.scene(0).map(|_| ()));
    made.err().unwrap_or_default().into_iter().map(|e| (e.span.line, e.msg)).collect()
}

#[test]
fn bodies_are_joined_and_cut_without_a_gap() {
    let ball = PI * 4.0 / 3.0;
    for (src, want) in [
        ("join\n  box 2 round 0\n  box 2 round 0 at 2,0,0", 16.0),
        ("join\n  cyl 3 1 round 0\n  cyl 1 3 round 0", PI * 11.0),
        // As deep as the plate is thick, and still sharp at both ends.
        ("cut\n  box 4,1,4 round 0\n  cyl 1 1", 16.0 - PI),
        ("cut\n  box 4,1,4 round 0\n  box 1,1,4 at 1.5,0,0", 12.0),
        ("cut\n  box 6,1,2 round 0\n  row 3 gap 1 cyl .5 1", 12.0 - 0.75 * PI),
        ("cut\n  box 4 round 0\n  ball 1 at 0,3,0", 64.0 - 0.5 * ball),
        // One within the other.
        ("cut\n  ball 2\n  ball 1 at 0,1,0", 7.0 * ball),
        ("cut\n  join\n    cyl 3 1 round 0\n    cyl 1 3 round 0\n  cyl .5 3", PI * (11.0 - 0.75)),
        ("cut\n  box 3 round 0\n  join\n    box 1,3,1\n    box 1,3,1 at .5,0,.5", 27.0 - 3.0 * 1.75),
        // Then it is worked as one thing, and put up in a row.
        ("cut twist 60\n  box 4,9,4 round 0\n  box 2,9,2", 12.0 * 9.0),
        ("row 3 gap 1\n  cut\n    box 2 round 0\n    box 1,2,1", 18.0),
    ] {
        let m = whole(src);
        assert!(closed(&m), "{src} has a gap");
        assert!((volume(&m) / want - 1.0).abs() < 0.006, "{src}: {} instead of {want}", volume(&m));
    }
    // What is made of several solids need not be joined with others.
    let gears = ["gear", "join\n  gear"].map(|src| volume(&whole(src)));
    assert!((gears[0] / gears[1] - 1.077).abs() < 2e-3, "{gears:?}");
    for src in ["cut\n  gear\n  box 9,9,.3", "cut\n  mug\n  box 9,30,30 at 0,-1,15", "join\n  spring\n  cyl 2 .3", "cut\n  box 6,2,3\n  text \"EM\" 2 depth .5 at 0,.4,1.2"] {
        assert!(closed(&whole(src)), "{src} has a gap");
    }
}

#[test]
fn the_walls_of_a_cut_are_of_what_was_cut_unless_the_tool_says_otherwise() {
    let of = |src: &str| -> Vec<(String, usize)> {
        let i = items(src);
        let m = &i[0].shape.mesh;
        let count = |s: usize| (0..m.tri.len()).filter(|t| m.slot_of(*t) as usize == s).count();
        let all = i[0].materials.iter().enumerate().map(|(s, mat)| (mat.name.clone(), count(s)));
        all.filter(|(_, n)| *n > 0).collect()
    };
    let names = |src: &str| of(src).into_iter().map(|m| m.0).collect::<Vec<_>>();
    assert_eq!(names("cut\n  box 4 steel\n  ball 1 at 0,3,0"), ["steel"]);
    assert_eq!(names("cut\n  box 4 steel\n  ball 1 wax at 0,3,0"), ["steel", "wax"]);
    // However the tool lies, the grain goes on.
    assert_eq!(names("cut oak\n  box 4\n  cyl 1 9 tilt 90 at -4.5,2,0"), ["oak"]);
    assert_eq!(names("join\n  box 4 steel\n  ball 1 wax at 0,4,0"), ["steel", "wax"]);
    // The same shape twice, but not of the same.
    let two = items("cut\n  box 4 steel\n  ball 1 at 0,3,0\ncut at 9\n  box 4 steel\n  ball 1 wax at 0,3,0");
    assert_eq!(two.iter().map(|i| i.shape.mesh.slot.iter().any(|s| *s > 0)).collect::<Vec<_>>(), [false, true]);
}

#[test]
fn what_a_tool_does_not_reach_stays_as_it_is() {
    let src = "cut\n  group\n    box 2\n    box 2 at 5,0\n  ball .5 at 0,1.5,0";
    let (all, free) = (items(src), items("box 2"));
    assert_eq!(all.len(), 2);
    assert!(all[1].shape.mesh.p == free[0].shape.mesh.p && all[0].shape.mesh.p != free[0].shape.mesh.p);
}

/// For a plain picture everything is made only as fine as it shows. That tells how fine the bodies
/// are, and not whether they are joined and cut.
#[test]
fn for_a_glance_they_are_coarser_and_just_as_closed() {
    for (src, share, leeway) in [
        ("cut\n  cyl 5 2 round 0\n  ring 6 radius 3 cyl .8 2\n  cyl 1.5 2", 0.5, 0.05),
        ("join\n  ball 4\n  tube 0,4,0 12,4,0 radius 1", 0.5, 0.05),
        // A notch less deep than the plate is coarse: then it is made as in a film.
        ("cut\n  cyl 5 2 round 0\n  cyl .2 2 at 4.975,0,1.333", 1.0, 0.5),
    ] {
        let film = Film::compile(&format!("void\n{src}")).unwrap();
        let shapes = film.shapes(0, 0.0, &mut Cache::default(), |_| move |_: &Aabb| leeway).unwrap_or_else(|e| panic!("{src}: {e:?}"));
        let (seen, all) = (&shapes.scene.items[0].shape.mesh, whole(src));
        assert!(closed(seen), "{src} has a gap");
        assert!((volume(seen) / volume(&all) - 1.0).abs() < 0.05, "{src}: {} instead of {}", volume(seen), volume(&all));
        let less = seen.tri.len() as f32 / all.tri.len() as f32;
        assert!(if share < 1.0 { less < share } else { less == 1.0 }, "{src}: {less} of the triangles");
    }
}

#[test]
fn what_cannot_be_joined_or_cut_is_told_once_and_with_its_line() {
    for (src, line, said) in [
        ("cut", 1, "cut needs things below it, a line for each: first what is cut"),
        ("cut\n  box 5", 1, "cut needs things below it"),
        ("join", 1, "join needs things below it"),
        ("join\n  box 5\n  bulb 1", 3, "join is for what is solid: a lamp"),
        ("cut\n  box 5\n  ball 1 at 0,4.5,0\n  ball 1 at 20", 4, "does not reach what it is to be taken out of: 16.5 or more lie between them"),
        // Within its reach, but beside it.
        ("cut\n  ball 5\n  ball .5 at 4.4,8.9,4.4", 1, "nothing is cut"),
        ("join\n  box 5\n  box 5 at 5\n  box 5 at 20", 4, "touches nothing that it is to be one with: 10 or more lie between them"),
        ("cut\n  box 5\n  ball 9 at 0,-3,0", 1, "nothing is left"),
        ("cut\n  sheet 9,9\n  ball 1 at 0,-1,0", 2, "closed all round"),
        ("cut\n  box 9\n  ball 1\n  sheet 5,5 at 0,3,0", 4, "closed all round"),
        ("for i 3\n  cut at 9*i\n    box 5 bogus\n    ball 1", 3, "bogus"),
        ("for i 3\n  join at 9*i\n    bogus", 3, "bogus"),
        ("union\n  box 5\n  ball 1", 1, "did you mean join?"),
    ] {
        let all = faults(src);
        assert!(all.len() == 1 && all[0].0 == line && all[0].1.contains(said), "{src}: {all:?}");
    }
    // What moves may be anywhere.
    assert_eq!(items("cut\n  box 2\n  ball 1 at 0,20-t,0").len(), 1);
}
