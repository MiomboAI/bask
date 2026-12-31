//! Where the camera stands and how it moves.

use em_base::V3;
use em_lang::{Cache, Film};
use em_scene::Camera;

/// The cameras of the first shot at the given seconds, with nothing around it.
fn seen(src: &str, times: &[f32]) -> Vec<Camera> {
    there(&format!("{src}\nvoid"), times)
}

/// The same where the film says what is around.
fn there(src: &str, times: &[f32]) -> Vec<Camera> {
    let film = Film::compile(src).unwrap_or_else(|e| panic!("{src}: {e:?}"));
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

/// `sea` and a sun are a picture of the sea, and not of the water at one's feet.
#[test]
fn in_open_country_it_looks_out_to_the_horizon() {
    let look = |words: &str| {
        let c = there(&format!("sea\nsun sunset\nshot 4s still {words}"), &[0.0]).remove(0);
        (c.xf[0].o, -c.xf[0].z, c.focal, c.fstop)
    };
    let (eye, way, focal, stop) = look("");
    assert!(near(eye, V3::new(0.0, 170.0, 300.0)) && near(way, -V3::Z) && focal == 35.0 && stop == 8.0, "{eye:?} {way:?} {focal} {stop}");
    let (eye, way, focal, _) = look("85mm around 90");
    assert!(near(eye, V3::new(300.0, 170.0, 0.0)) && near(way, -V3::X) && focal == 85.0, "{eye:?} {way:?} {focal}");
    let [low, high] = ["low", "high"].map(|w| look(w));
    assert!(low.0.y < 60.0 && low.1.y == 0.0 && high.0.y > 500.0 && (-0.2..0.0).contains(&high.1.y), "{low:?} {high:?}");
    // Land may lie higher there, 90 cm on this slope, and nobody stands in it.
    let hill = |words: &str| there(&format!("land p.z*.3 grass\nshot 1s still {words}"), &[0.0]).remove(0).xf[0].o.y;
    assert!((hill("") - 260.0).abs() < 3.0 && (hill("low") - 130.0).abs() < 3.0, "{} {}", hill(""), hill("low"));
    // What stands there is looked at as ever, and so is a point.
    assert!(look("from 0,900,0 to 0,0,-3000").0.y == 900.0);
    let ball = there("sea\nsun sunset\nball 5 at 0,5,0\nshot 4s still", &[0.0]).remove(0);
    assert!(ball.xf[0].o.len() < 200.0, "{:?}", ball.xf[0].o);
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

#[test]
fn a_lens_has_a_length_or_a_number() {
    let camera = |words: &str| seen(&format!("ball 5\nshot {words} on ball"), &[0.0]).remove(0);
    let plain = camera("50mm");
    for same in ["50mm lens", "lens 50mm"] {
        assert_eq!((camera(same).focal, camera(same).make), (plain.focal, plain.make), "{same}");
    }
    let [seven, eight] = [camera("50mm lens 7"), camera("lens 8 50mm")];
    assert!(seven.focal == plain.focal && eight.focal == plain.focal);
    assert!(seven.make != plain.make && seven.make != eight.make);
    for (wrong, hint) in [("lens 85", "85mm"), ("lens 200 50mm", "1 to 99"), ("lens 1.5 50mm", "1 to 99"), ("lens 0 50mm", "1 to 99")] {
        let e = format!("{:?}", Film::compile(&format!("ball 5\nshot {wrong} on ball")).and_then(|f| f.stage(0, Cache::default()).map(|_| ())).unwrap_err());
        assert!(e.contains(hint), "{wrong}: {e}");
    }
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

#[test]
fn parts_inside_objects_can_be_looked_at() {
    let watch = "def watch\n  plate = box 40,2,40\n  balance = ball 2 at 15,2,0\nwatch\n";
    let whole = &seen(&format!("{watch}shot 4s 50mm still on watch"), &[0.0])[0];
    let part = &seen(&format!("{watch}shot 4s 50mm still on watch.balance shift 0"), &[0.0])[0];
    // Much closer, aimed at the ball and not at the middle of the plate.
    assert!(part.xf[0].o.len() * 3.0 < whole.xf[0].o.len(), "{:?} {:?}", part.xf[0].o, whole.xf[0].o);
    let to = V3::new(15.0, 4.0, 0.0) - part.xf[0].o;
    assert!(to.norm().dot(-part.xf[0].z) > 0.999, "{:?}", part.xf[0]);
}

#[test]
fn parts_go_where_their_object_goes() {
    let watch = "def watch\n  box 40,2,40 as plate\n  ball 2 as balance at 15,2,0\n";
    let at = |place: &str| {
        let c = &seen(&format!("{watch}watch {place}\nshot 4s 50mm still from 0,60,200 on watch.balance"), &[0.0])[0];
        // Where the axis of the lens meets the height of the ball.
        let (o, d) = (c.xf[0].o, -c.xf[0].z);
        o + d * ((4.0 - o.y) / d.y)
    };
    assert!(near(at("at 0,0,0"), V3::new(15.0, 4.0, 0.0)), "{:?}", at("at 0,0,0"));
    assert!(near(at("at 30,0,0 turn 90"), V3::new(30.0, 4.0, 15.0)), "{:?}", at("at 30,0,0 turn 90"));
}

#[test]
fn a_part_that_does_not_exist_is_reported_with_those_that_do() {
    let src = "def watch\n  box 40,2,40 as plate\n  ball 2 at 15,2,0 as balance\nwatch\nshot 4s on watch.balanse";
    let film = Film::compile(src).unwrap();
    let e = film.stage(0, Cache::default()).err().expect("no such part").iter().map(|e| e.msg.clone()).collect::<Vec<_>>().join("; ");
    assert!(e.contains("watch.balanse"), "{e}");
}

#[test]
fn what_falls_is_looked_at_where_it_lands() {
    let src = "table\n  d = drop 5 dice from 16\nshot 4s 100mm still from 0,90,60 on d";
    let film = Film::compile(src).unwrap();
    let mut stage = film.stage(0, Cache::default()).unwrap();
    let end = stage.scene_between(3.9, 3.9).unwrap();
    let dice = end.items.iter().filter(|i| i.materials[0].name == "_ivory").map(|i| i.shape.bounds().transformed(&i.xf[0]));
    let all = dice.reduce(|a, b| a.union(&b)).expect("dice lie there").center();
    // From the eye along the view down to where they lie.
    let c = &seen(src, &[0.0])[0];
    let (eye, ahead) = (c.xf[0].o, -c.xf[0].z);
    let at = eye + ahead * ((all.y - eye.y) / ahead.y);
    assert!((at - all).len() < 2.0, "looks at {at:?}, they lie around {all:?}");
}

/// How far to the right of the middle a point is seen, in half widths.
fn aside(c: &Camera, p: V3) -> f32 {
    let d = p - c.xf[0].o;
    d.dot(c.xf[0].x) / -d.dot(c.xf[0].z) * c.focal / 18.0
}

#[test]
fn what_is_not_said_is_judged_by_what_stands_there() {
    let two = "a = ball 5 at 0,-5,0\nball 4 at 20,-4,-4\n";
    let c = &seen(&format!("{two}shot 4s still on a medium"), &[0.0])[0];
    // Room for the other one, which lies behind it rather than beside it.
    assert!((-0.6..-0.1).contains(&aside(c, V3::ZERO)), "{}", aside(c, V3::ZERO));
    assert!(aside(c, V3::new(20.0, 0.0, -4.0)) < 0.95 && c.xf[0].o.x < -5.0, "{:?}", c.xf[0].o);
    // What is said holds.
    let c = &seen(&format!("{two}shot 4s 85mm f4 still on a medium front up 10 shift 0"), &[0.0])[0];
    let o = c.xf[0].o;
    assert!(aside(c, V3::ZERO).abs() < 0.01 && o.x.abs() < 0.05 && (o.y / o.z - 10f32.to_radians().tan()).abs() < 0.01, "{o:?}");
    assert!((c.focal - 85.0).abs() < 1.0 && c.fstop == 4.0);
}

#[test]
fn no_strip_of_the_floor_shows_beyond_a_table() {
    for way in ["", " high", " low", " wide", " close"] {
        let c = &seen(&format!("table oak at 0,0\nb = bowl\nshot 4s still on b{way}"), &[0.0])[0];
        let d = V3::new(0.0, 74.0, -45.0) - c.xf[0].o;
        let up = d.dot(c.xf[0].y) / -d.dot(c.xf[0].z) * c.focal / 18.0 * 16.0 / 9.0;
        assert!(!(0.78..0.99).contains(&up), "{way}: {up}");
    }
}

/// Few pictures a second are a rate and no shape, once the unit says so.
#[test]
fn a_film_has_the_size_the_shape_and_the_rate_it_asks_for() {
    for (asked, is) in [
        ("film 960x540 5fps", (960, 540, 5.0)),
        ("film 960x540 2fps", (960, 540, 2.0)),
        ("film 30", (1920, 1080, 30.0)),
        ("film 2.4", (1920, 800, 24.0)),
        ("film 960x540 2.4 12fps", (960, 400, 12.0)),
    ] {
        let film = Film::compile(&format!("{asked}\nmug\nshot 1s")).unwrap();
        assert_eq!((film.w, film.h, film.fps), is, "{asked}");
    }
}
