//! A film that asks for more than there is room for is told so at once.

use em_lang::{Cache, Film};
use std::time::{Duration, Instant};

/// What is refused at once takes a second or two, and what is not takes minutes
/// or never ends. Between them is room for a machine that has much else to do.
const SOON: Duration = Duration::from_secs(120);

fn told(src: &str) -> Vec<(u32, String)> {
    let all = Film::compile(src).map_or_else(|e| e, |film| {
        let all = film.proofread();
        if !all.is_empty() {
            return all;
        }
        film.stage(0, Cache::default()).and_then(|mut stage| stage.scene(0)).err().unwrap_or_default()
    });
    all.into_iter().map(|e| (e.span.line, e.msg)).collect()
}

#[test]
fn more_than_there_is_room_for_is_refused_at_once() {
    let long = |n: usize, one: &str| [one].repeat(n).join("+");
    let noises = (0..400).map(|k| format!("fbm(p+{k})")).collect::<Vec<_>>().join("+");
    let films = [
        ("solid 10,10,10 len(p-(0,5,0))-3 res .0001", "res 0.0001 is too fine: 0.0199 is the finest for this size"),
        ("solid 10,10,10 len(p-(0,5,0))-3 res 1e-12", "is too fine"),
        ("height 100,100 fbm(p*.1)*5 res .001", "res 0.001 is too fine"),
        // The same size takes longer the more there is to work out at a point.
        ("solid 10,10,10 fbm(p,8)+fbm(p+9,8)+fbm(p+19,8)+fbm(p+29,8)-1 res .02", "res 0.02 is too fine: 0.031"),
        ("solid 10,10,10 sin(p.x*60)+sin(p.y*60)+sin(p.z*60) res .05", "more than 4000000 triangles"),
        (&format!("height 9,9 {noises}"), "this takes as long as"),
        (&format!("mat busy\n  bump = {noises}\nball 3 busy"), "and 200 are the most: fewer of them, or fewer octaves"),
        ("cut\n  ball 20 seg 1000\n  box 9 at 0,0,20", "cut takes 500000 triangles at most, and these bodies have"),
        ("join\n  ball 20 seg 1000\n  ball 5", "join takes 500000 triangles at most"),
        ("blades 1000000 6", "count 1000000: 100000 at most"),
        ("blades 100000 6 seg 64", "more than 4000000 triangles"),
        ("fronds 400 60 pairs 400 lobes 64", "more than 4000000 triangles"),
        ("grid 1000x1000 ball 1", "grid 1000000: 200000 at most"),
        ("fairylights 10000", "fairylights cannot be made like this: with this the shot comes to more than 16000000 triangles"),
        ("scatter 1e30 ball 1", "count is 1e30: that is more than there can be"),
        ("pile 5000 ball 1", "pile 5000: 1000 at most"),
        ("drop 5000 ball 1", "drop 5000: 1000 at most"),
        ("stack 6000 ball 1", "stack 6000: 5000 at most"),
        ("for i 1e9\n  ball 1", "it goes from 0 to 200000 times"),
        ("for i 100000\n  for j 100000\n    x = i*j", "loops do so 2000000 times in one shot at most"),
        ("hang linen 9000,9000", "a cloth of 9000 x 9000 cm is too large"),
        ("hang linen 1500,1500", "55.6 m² and 2000 cm to a side at most"),
        ("table\n  drape linen 1500,1500 on table", "40 m² and 2000 cm to a side at most"),
        ("land stone\nsow tuft every .01", "too many of tuft"),
        ("rainfall thick 900", "rainfall cannot be made like this: too many of raindrop in the air"),
        ("fall ball .4 every 40 to 1000km", "too many of ball in the air: let them fall farther apart (every 80), or less far (to 1800)"),
        ("fall ball .4 every .001", "ball is 0.8 cm wide: closer than that they would fall in each other (every 1.6)"),
        ("table\n  drape linen rumpled (2^40)", "rumpled 1.1e12: it goes from 0, ironed, to 20, half as wide for all its folds"),
        ("hang linen 40,20 rumpled -1", "rumpled -1: it goes from 0, ironed, to 20"),
        ("row 60\n  drape linen 9,9 at -9,0\n  drape linen 9,9 at 9,0", "with this 102 things flow, smoke or are cloth in this shot, and 100 are the most"),
        ("row 300\n  pile 4 ball 1", "with this 1004 things fall in this shot, and 1000 are the most"),
        ("table\n  row 200 tumbler with soda 70%", "with this 200 things flow, smoke or are cloth in this shot, and 100 are the most"),
        ("for i 120\n  hang linen 5,5 at i*8,0", "with this 101 things flow, smoke or are cloth in this shot, and 100 are the most"),
        ("table\n  drop 700 ball .3\n  drop 700 ball .3", "with this 1400 things fall in this shot, and 1000 are the most"),
        ("table\n  drop 3 ball 1 after -9999", "after -9999: nothing begins more than 3600 s before the film"),
        ("table\n  ball 1 loose after -9999", "after -9999: nothing begins more than 3600 s before the film"),
        ("table\n  drop 3 ball 1 from 1000km", "it starts 1000 km away, and what falls is followed for 1"),
        ("table\n  drop 3 ball 1 from 0,1e30,0", "km away, and what falls is followed for 1"),
        ("ball 1 at 0,1000km,0 loose", "nothing can be farther away than 100 km"),
        ("ball 1 at 0,20km,0 loose", "it flies up to 20 km, and it is followed for 1: from lower, or with less push"),
        ("table\n  ball 1 loose push 0,1e6,0", "km, and it is followed for 1: from lower, or with less push"),
        ("table\n  ball 1 loose push 1e6,0,0", "km, and it is followed for 1: from lower, or with less push"),
        ("plate\npour milk on plate rate 9000", "rate 9000 for 1 s comes to 9000 cm³, and 5000 are the most: for 0.556"),
        ("plate\npour milk on plate after -500 for 2", "a liquid is followed for 120 s at most, and here that would be 501: a shorter shot"),
        (&format!("text \"{}\" 5", "A".repeat(3_000)), "2000 letters at most"),
        (&format!("ball {}", long(100_000, "1")), "2000 signs in a row at most"),
        (&format!("x = p.x+{}", long(100_000, "p.y")), "2000 signs in a row at most"),
        (&format!("ball {}1{}", "(".repeat(100_000), ")".repeat(100_000)), "200 deep at most"),
        (&format!("ball {}1", "-".repeat(100_000)), "200 deep at most"),
        (&format!("ball {}1{}", "abs(".repeat(100_000), ")".repeat(100_000)), "200 deep at most"),
    ];
    for (line, what) in films {
        let began = Instant::now();
        let e = told(&format!("void\n{line}\nshot 1s"));
        let short = &line[..line.len().min(60)];
        assert!(e.len() == 1 && e[0].0 >= 2 && e[0].1.contains(what), "{short}: {e:?}");
        assert!(began.elapsed() < SOON, "{short} took {:?}", began.elapsed());
    }
}

#[test]
fn a_first_copy_that_has_more_than_the_others_is_no_measure() {
    for film in [
        "void\nrow 60\n  if i < 1\n    pile 20 ball 1\n  else\n    ball 1\nshot 1s",
        "void\nfor i 60\n  if i < 1\n    pile 20 ball 1\n  else\n    ball 1 at 9*i,0\nshot 1s",
        // Of a scattering only a few copies are different, and equal cloths are laid once.
        "void\nscatter 150 radius 300\n  drape linen 5,5\nshot 1s",
    ] {
        assert_eq!(told(film), [], "{film}");
    }
}

#[test]
fn liquids_are_not_followed_all_through_an_hour() {
    let films = [
        ("table\n  mug\n  pour coffee in mug for 3", 3),
        ("tumbler with soda 70%", 1),
        ("b = bowl with milk 60%\ndrop ball .8 plastic on b", 1),
        ("def drink\n  mug\n  pour tea in mug\ndrink", 3),
    ];
    for (things, line) in films {
        let e = told(&format!("{things}\nshot 3600s"));
        assert!(e.len() == 1 && e[0].0 == line && e[0].1.contains("a liquid is followed for 120 s at most"), "{things}: {e:?}");
    }
    // What lies still takes no time.
    assert_eq!(told("table\n  mug with coffee\n  steam on mug\nshot 3600s"), []);
}

#[test]
fn a_loop_in_a_loop_ends_where_the_shot_is_full() {
    let e = told("void\nfor i 2000\n  for j 2000\n    ball 1 at i,0,j\nball 3\nshot 1s");
    assert!(e.len() == 1 && e[0].0 == 4 && e[0].1.contains("one shot holds 200000 things"), "{e:?}");
}

#[test]
fn blocks_and_branches_have_an_end() {
    let blocks: String = (0..3_000).map(|k| format!("{}group\n", " ".repeat(k))).collect();
    let e = told(&format!("{blocks}{}ball 1", " ".repeat(3_000)));
    assert!(e.len() == 1 && e[0].0 == 102 && e[0].1.contains("100 deep at most"), "{e:?}");
    let branches = format!("a = 1\nif a > 2\n  ball 1\n{}", "else if a > 3\n  ball 1\n".repeat(3_000));
    let e = told(&branches);
    assert!(!e.is_empty() && e[0].1.contains("200 else at most"), "{:?}", e.first());
}

#[test]
fn the_picture_has_a_size_and_a_rate_that_can_be_shown() {
    for (line, what) in [("film 100000x100000", "16 to 8192 pixels"), ("film 0x0", "16 to 8192 pixels"), ("film 1e9fps", "1 to 1000 pictures a second"), ("film .0001", "16 to 8192 pixels")] {
        let e = told(&format!("{line}\nball 1\nshot 1s"));
        assert!(e.len() == 1 && e[0].0 == 1 && e[0].1.contains(what), "{line}: {e:?}");
    }
    for line in ["film 7680x4320 60fps", "film 2.39", "film 1080x1920", "film 640x360 120fps"] {
        assert!(told(&format!("{line}\nball 1\nshot 1s")).is_empty(), "{line}");
    }
}

#[test]
fn a_long_film_of_many_lines_is_read_in_one_go() {
    let lines: String = (0..20_000).map(|k| format!("a{k} = ball .1 at {k},0,0\n")).collect();
    let began = Instant::now();
    assert!(Film::compile(&lines).is_ok());
    assert!(began.elapsed() < SOON, "{:?}", began.elapsed());
}
