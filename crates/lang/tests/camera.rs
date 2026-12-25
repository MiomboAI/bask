//! Where the camera stands and how it moves.

use em_base::V3;
use em_lang::{Cache, Film};
use em_scene::Camera;

/// The cameras of the first shot at the given seconds.
fn seen(src: &str, times: &[f32]) -> Vec<Camera> {
    let film = Film::compile(&format!("{src}\nvoid")).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    let mut stage = film.stage(0, Cache::default()).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    times.iter().map(|t| stage.scene_between(*t, *t).unwrap_or_else(|e| panic!("{src}: {e:?}")).camera).collect()
}

fn eyes(src: &str) -> [V3; 2] {
    let c = seen(src, &[0.0, 4.0]);
    [c[0].xf[0].o, c[1].xf[0].o]
}

fn near(a: V3, b: V3) -> bool {
    (a - b).len() < 0.05
}

const BALL: &str = "ball 5 at 0,-5,0\nshot 4s 50mm still ";

#[test]
fn from_a_to_b_travels_when_it_looks_at_something() {
    let [a, b] = eyes(&format!("{BALL}from -40,20,80 to 40,20,80 on ball"));
    assert!(near(a, V3::new(-40.0, 20.0, 80.0)) && near(b, V3::new(40.0, 20.0, 80.0)), "{a:?} {b:?}");
    // Without a subject the second point is what it looks at.
    let c = &seen(&format!("{BALL}from 0,20,80 to 0,20,0"), &[0.0, 4.0]);
    assert!(near(c[1].xf[0].o, V3::new(0.0, 20.0, 80.0)) && near(-c[1].xf[0].z, -V3::Z), "{:?}", c[1].xf[0]);
}

#[test]
fn a_camera_with_a_fixed_place_can_still_orbit() {
    let [a, b] = eyes(&format!("{BALL}from 0,0,80 on ball orbit 60"));
    assert!((a.x + 40.0).abs() < 0.1 && (b.x - 40.0).abs() < 0.1 && (a.len() - 80.0).abs() < 0.1, "{a:?} {b:?}");
}

#[test]
fn settings_of_the_camera_follow_the_clock() {
    let [a, b] = eyes(&format!("{BALL}from 0,20,80-10*t on ball"));
    assert!(near(a, V3::new(0.0, 20.0, 80.0)) && near(b, V3::new(0.0, 20.0, 40.0)), "{a:?} {b:?}");
    let [a, b] = eyes(&format!("{BALL}on ball around t*20"));
    assert!(a.x.abs() < 0.1 && b.x > 1.0 && ((a - V3::ZERO).len() - (b - V3::ZERO).len()).abs() < 0.1, "{a:?} {b:?}");
}

#[test]
fn moves_take_lengths_and_directions() {
    let [a, b] = eyes(&format!("{BALL}from 0,0,80 on ball push 30cm"));
    assert!((a.z - 80.0).abs() < 0.1 && (b.z - 50.0).abs() < 0.1, "{a:?} {b:?}");
    let [a, b] = eyes(&format!("{BALL}from 0,0,80 on ball truck left 20cm"));
    assert!((a.x - 10.0).abs() < 0.1 && (b.x + 10.0).abs() < 0.1, "{a:?} {b:?}");
    assert_eq!(eyes(&format!("{BALL}on ball truck 20% left")), eyes(&format!("{BALL}on ball truck -20%")));
    let c = seen(&format!("{BALL}on ball zoom 85mm"), &[0.0, 4.0]);
    assert!((c[0].focal - 50.0).abs() < 1.0 && (c[1].focal - 85.0).abs() < 1.5, "{} {}", c[0].focal, c[1].focal);
}

/// Share of the picture's height that a ball of radius 5 at the origin takes.
fn share(c: &Camera, aspect: f32) -> f32 {
    let half = (5.0 / c.xf[0].o.len()).asin().tan();
    half / (18.0 / c.focal / aspect)
}

#[test]
fn fill_is_measured_on_what_one_sees() {
    for fill in [30.0, 100.0] {
        let c = &seen(&format!("{BALL}on ball fill {fill}%"), &[0.0])[0];
        let s = share(c, 16.0 / 9.0) * 100.0;
        assert!((s - fill).abs() < 0.04 * fill, "fill {fill}% gives {s}%");
    }
}

#[test]
fn a_camera_going_around_a_long_thing_keeps_its_distance() {
    let src = "box 60,5,5 at 0,-2.5,0\nshot 4s 50mm still on box up 0 around t*20";
    let [a, b] = eyes(src);
    assert!((a.len() - b.len()).abs() < 0.5, "{} {}", a.len(), b.len());
}
