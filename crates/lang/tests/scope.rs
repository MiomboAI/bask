//! Values set at the top of a film: who sees them, and what a shot can change.

use em_lang::{Cache, Film};
use em_scene::{Scene, Slot};

/// Every shot of a film at `frame`, one cache going through all of them.
fn shots(src: &str, frame: usize) -> Vec<Scene> {
    let film = Film::compile(&format!("{src}\nvoid")).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    let mut cache = Cache::default();
    let mut one = |s: usize| {
        let mut stage = film.stage(s, std::mem::take(&mut cache)).unwrap_or_else(|e| panic!("{src}: {e:?}"));
        let scene = stage.scene(frame).unwrap_or_else(|e| panic!("{src}: {e:?}"));
        cache = std::mem::take(&mut stage.cache);
        scene
    };
    (0..film.shots.len()).map(&mut one).collect()
}

/// Width of the first thing when the shutter opens.
fn width(s: &Scene) -> f32 {
    let i = &s.items[0];
    let x = i.shape.mesh.p.iter().map(|p| i.xf[0].point(*p).x);
    x.clone().fold(f32::NEG_INFINITY, f32::max) - x.fold(f32::INFINITY, f32::min)
}

#[test]
fn clean_holds_for_the_materials_made_from_it() {
    let r = |src: &str| red(&shots(src, 0)[0]);
    let own = "\nmat flat : matte clean\n  color = (.25,.5,.5)\n";
    assert_eq!((r(&format!("{own}ball 3 flat")), r(&format!("{own}mat top : flat\nball 3 top"))), (0.25, 0.25));
}

/// Red of the first object's material.
fn red(s: &Scene) -> f32 {
    let m = &s.items[0].materials[0];
    // A value at its default is left out.
    let k = m.slots.iter().position(|s| *s == Slot::ColorR);
    k.map_or(Slot::DEFAULTS[Slot::ColorR as usize], |k| m.program.eval(1, |_, _| 0.0)[k][0])
}

#[test]
fn definitions_and_materials_see_the_films_values() {
    let s = &shots("w = 7\nk = .25\nmat flat : matte clean\n  color = (k,.5,.5)\ndef slab : flat\n  box w,1,1\ncase = 1\nslab", 0)[0];
    assert!((width(s) - 7.0).abs() < 1e-3 && (red(s) - 0.25).abs() < 1e-3, "{} {}", width(s), red(s));
}

#[test]
fn the_library_does_not_see_them() {
    // Names of settings and measures used inside the library, against names
    // that nobody uses.
    let set = |names: [&str; 11]| names.map(|n| format!("{n} = 90\n")).concat();
    let odd = set(["r", "h", "color", "radius", "depth", "rough", "glow", "k", "w", "d", "n"]);
    let none = set(["q0", "q1", "q2", "q3", "q4", "q5", "q6", "q7", "q8", "q9", "q"]);
    for thing in ["mug", "ball 3 oak", "ball 3 honey", "candle"] {
        let (a, b) = (&shots(&format!("{none}{thing}"), 0)[0], &shots(&format!("{odd}{thing}"), 0)[0]);
        assert_eq!((a.items.len(), width(a), a.lights.len()), (b.items.len(), width(b), b.lights.len()), "{thing}");
        let show = |s: &Scene| s.items.iter().flat_map(|i| i.materials.iter()).map(|m| format!("{:?} {}", m.slots, m.program.key())).collect::<Vec<_>>();
        assert_eq!(show(a), show(b), "{thing}");
    }
}

#[test]
fn a_shot_changes_a_value_everywhere_in_it() {
    let src = "w = 7\ntone = .25\nmat flat : matte clean\n  color = (tone,.5,.5)\ndef slab : flat\n  box w,1,1\nslab\nshot 1s\nshot 1s\n  w = 9\n  tone = .75\nshot 1s";
    let s = shots(src, 0);
    let got: Vec<_> = s.iter().map(|s| ((width(s) * 100.0).round(), (red(s) * 100.0).round())).collect();
    assert_eq!(got, [(700.0, 25.0), (900.0, 75.0), (700.0, 25.0)]);
}

#[test]
fn values_that_change_with_time_do_so_inside_definitions() {
    let src = "w = 2+t\ntone = t/4\nmat flat : matte clean\n  color = (tone,.5,.5)\ndef slab : flat\n  box w,1,1\nslab";
    let (a, b) = (&shots(src, 24)[0], &shots(src, 48)[0]);
    assert!((width(a) - 3.0).abs() < 0.01 && (width(b) - 4.0).abs() < 0.01, "{} {}", width(a), width(b));
    assert!((red(a) - 0.25).abs() < 0.01 && (red(b) - 0.5).abs() < 0.01, "{} {}", red(a), red(b));
}

/// Chance goes by what a line makes, so nobody loses the bunch of flowers they
/// like by adding a lamp, and it is the same one when the camera comes closer.
#[test]
fn other_lines_do_not_change_what_chance_has_made() {
    let rods = |src: &str| -> Vec<Vec<f32>> {
        let heights = |s: &Scene| {
            let rods = s.items.iter().map(|i| i.shape.mesh.bounds().size()).filter(|b| b.x < 3.0);
            rods.map(|b| b.y).collect()
        };
        shots(&format!("def rod\n  cyl 1 5..90\n{src}"), 0).iter().map(heights).collect()
    };
    let one = rods("shot 1s\n  rod at -20\n  rod at 20");
    assert!(one[0].len() == 2 && one[0][0] != one[0][1], "{one:?}");
    let more = rods("shot 1s\n  h = 3..4\n  box 30\n  rod at -20\n  ball 9\n  rod at 20\nshot 1s\n  rod at 0\n  rod at 10");
    assert_eq!(more, [one[0].clone(), one[0].clone()]);
}
