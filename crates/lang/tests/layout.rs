//! Where things end up when the author says little about it.

use em_base::Aabb;
use em_lang::{Cache, Film};

/// Extents of everything in the first shot at `frame`.
fn boxes(src: &str, frame: usize) -> Vec<Aabb> {
    let film = Film::compile(src).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    let mut stage = film.stage(0, Cache::default()).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    let scene = stage.scene(frame).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    scene.items.iter().map(|i| i.shape.bounds().transformed(&i.xf[0])).collect()
}

#[test]
fn things_without_a_place_stay_on_their_support() {
    // Ten boxes fill the table: none may hang in the air beside it.
    let b = boxes(&format!("box 40,2,40{}", "\n  box 12".repeat(10)), 0);
    let all = b.iter().fold(Aabb::EMPTY, |a, b| a.union(b));
    assert!(all.lo.x > -24.0 && all.hi.x < 24.0 && all.lo.z > -24.0 && all.hi.z < 24.0, "{all:?}");
}

#[test]
fn rings_lie_inside_each_other() {
    let hoop = "def hoop r\n  lathe r,0 r+1,0 r+1,.5 r,.5 r,0\n";
    for b in boxes(&format!("{hoop}cyl 30 2\n  hoop 25\n  hoop 15"), 0) {
        assert!(b.center().x.abs() < 0.1 && b.center().z.abs() < 0.1, "{b:?}");
    }
}

#[test]
fn a_group_moves_as_one() {
    let b = boxes("shot 2s\ngroup turn t*90\n  box 1 at 10,0\n  ball 1 at 0,5,10", 24);
    let c: Vec<_> = b.iter().map(|b| b.center()).collect();
    // A quarter turn after one second.
    assert!(c.iter().any(|p| p.x.abs() < 0.2 && (p.z.abs() - 10.0).abs() < 0.2 && p.y < 1.0), "{c:?}");
    assert!(c.iter().any(|p| p.z.abs() < 0.2 && (p.x.abs() - 10.0).abs() < 0.2 && p.y > 5.0), "{c:?}");
}

#[test]
fn parameters_are_handed_on_by_name() {
    let size = |line: &str| {
        let b = boxes(&format!("def knob r=2 h=3\n  {line}\nknob 1 5"), 0)[0].size();
        [b.x, b.y].map(|v| (v * 10.0).round() / 10.0)
    };
    for line in ["cyl r h", "cyl radius r height h", "cyl h h radius r", "cyl height h r"] {
        assert_eq!(size(line), [2.0, 5.0], "{line}");
    }
    assert_eq!(size("cyl r r*2"), [2.0, 2.0]);
    assert_eq!(size("cyl r 7"), [2.0, 7.0]);
    assert_eq!(boxes("cyl r 1 h 5", 0)[0].size().y.round(), 5.0);
    let own = |line: &str| boxes(&format!("def rod r=1 h=2\n  cyl r h\ndef two r=1 h=9\n  rod {line}\ntwo"), 0)[0].size().y;
    assert_eq!([own("r h"), own("h 7"), own("h h"), own("h"), own("r 2")].map(f32::round), [9.0, 7.0, 9.0, 9.0, 2.0]);
}
