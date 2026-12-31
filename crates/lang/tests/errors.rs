//! What an author is told when something is wrong.

use em_lang::Film;

fn told(src: &str) -> Vec<(u32, String)> {
    let all = Film::compile(src).map_or_else(|e| e, |film| film.proofread());
    all.into_iter().map(|e| (e.span.line, e.msg)).collect()
}

#[test]
fn all_mistakes_are_told_at_once_and_only_once() {
    let src = "ball 3 oakk\nmug\n  spoon at 1,flat\nlight lefft\nshot 2s\n  camera 50mm on ball clse\nshot 2s\n  sun nun\n  camera on mug farr";
    let lines: Vec<u32> = told(src).iter().map(|e| e.0).collect();
    assert_eq!(lines, [1, 3, 4, 6, 8, 9], "{:?}", told(src));
}

#[test]
fn a_mistake_about_the_wind_is_told_once_though_much_goes_by_it() {
    for place in ["ground grass\nsun 20\nhaze 80m", "mug"] {
        let e = told(&format!("{place}\nwind briskly\nshot 2s from 0,100,300 to 0,50,0"));
        assert!(e.len() == 1 && e[0].1.contains("a speed in m/s"), "{place}: {e:?}");
    }
}

#[test]
fn a_word_far_from_all_others_is_answered_with_those_that_fit() {
    let e = told("sky wispy\nmug\nshot 2s close on mug");
    assert!(e.len() == 1 && e[0].1.contains("it takes clear partly"), "{e:?}");
}

#[test]
fn a_setting_behind_the_parent_is_told_where_it_belongs() {
    let e = told("mat a color=#888\n  rough = .5\nmat b : a color=#777 far=8\n  color = color*fract(p.x/far)\nball 3 b");
    assert!(e.len() == 1 && e[0].1.contains("before the colon: mat b far="), "{e:?}");
}

/// Cheap models met both again and again, and the old words told them nothing.
#[test]
fn what_belongs_to_a_place_or_to_the_lens_is_told_as_such() {
    let e = told("def cove\n  ball 3\n  sun 12 left\nshot 2s on cove\n  cove");
    assert!(e.len() == 1 && e[0].1.contains("'set' instead of 'def'"), "{e:?}");
    let place = "set cove\n  ground sand lake\n  sun 12 left\n  rock 40 mossy .3 at 150,0,-120\nshot 2s from 0,60,300 to 0,80,-3000\n  cove";
    assert!(told(place).is_empty(), "{:?}", told(place));
    let e = told("table\n  f2 = ball 3\nshot 2s on table");
    assert!(e.len() == 1 && e[0].1.contains("call it a2"), "{e:?}");
    let e = told("table\n  3 mug\nshot 2s on table");
    assert!(e.len() == 1 && e[0].1.contains("row 3 mug"), "{e:?}");
}

#[test]
fn a_right_film_has_nothing_to_tell() {
    assert!(told("table\n  mug\nlight left\nshot 2s close on mug").is_empty());
}

#[test]
fn a_camera_cannot_stand_in_two_places() {
    let e = told("ball 3\ncamera from 0,20,60 on ball low");
    assert!(e.len() == 1 && e[0].1.contains("leave out 'low'"), "{e:?}");
}

#[test]
fn numbers_a_camera_has_no_use_for_are_refused() {
    let e = told("ball 3\ncamera on ball focus 0,20");
    assert!(e.len() == 1 && e[0].1.contains("a point x,y,z or a distance"), "{e:?}");
    for word in ["up", "around", "roll", "fill"] {
        let e = told(&format!("ball 3\ncamera on ball {word} 20,3"));
        assert!(e.len() == 1 && e[0].1.contains("takes one number"), "{word}: {e:?}");
    }
}

#[test]
fn what_goes_wrong_in_the_library_is_told_at_the_line_of_the_author() {
    let film = Film::compile("table\n  mug\n  gear n 0\n  shelves 0").unwrap();
    let told: Vec<String> = film.proofread().into_iter().map(|e| e.to_string()).collect();
    assert!(told.len() == 2 && told[0].starts_with("3:3 gear cannot be made like this: ") && told[1].starts_with("4:3 shelves cannot"), "{told:?}");
}

#[test]
fn a_material_is_no_thing() {
    let e = told("table\n  glass blue");
    assert!(e.len() == 1 && e[0].1.contains("glass is a material: say first what is made of it, as in: ball 3 glass"), "{e:?}");
}

/// `light 40 500` would set up a lamp of the language and leave the film's own
/// out, without a word about it.
#[test]
fn nobody_can_name_a_thing_like_a_word_of_the_language() {
    for word in ["light", "moon", "row", "ball", "bulb", "group", "music"] {
        let e = Film::compile(&format!("mug\ndef {word} size=2\n  cyl size 3\n{word} 40")).err().unwrap_or_default();
        assert!(e.len() == 1 && e[0].span.line == 2 && e[0].msg.contains("another name"), "{word}: {e:?}");
    }
    // A look, a place and a word of the library may be called anything.
    assert!(Film::compile("def saucer\n  cyl 7 1\nsaucer").is_ok());
}

/// Numbers that nothing real has are slips, and are told where they stand.
#[test]
fn what_cannot_be_is_refused() {
    let shot = |line: &str| (format!("mug\n{line}"), 2);
    let thing = |line: &str| (format!("{line}\nshot 1s"), 1);
    let all = [
        (shot("shot -3s"), "a shot takes from 0.04 to 3600 seconds, not -3"),
        (shot("shot 0s"), "a shot takes from 0.04 to 3600 seconds, not 0"),
        (shot("sun 25:99"), "25:99 is no time of day"),
        (shot("film 1x1"), "each side of a film has 16 to 8192 pixels: film 1920x1080"),
        (shot("film 0"), "each side of a film has 16 to 8192 pixels: film 1920x1080"),
        (shot("film 0fps"), "a film has 1 to 1000 pictures a second, not 0: film 24fps"),
        (shot("shot 1s 50mm 85mm"), "two lenses for one shot: 50mm and 85mm"),
        (shot("shot 1s f2 f4"), "two stops for one shot: f2 and f4"),
        (shot("shot 1s f0.1"), "there is no stop like f0.1: they go from f0.7 to f128"),
        (shot("shot 1s 1mm"), "there is no lens like 1mm: they go from 3mm to 3000mm"),
        (shot("shot 1s orbit 9999"), "orbit 9999: that is 28 times around in one shot; 1080 degrees are the most"),
        (shot("shot 1s on mug fill 300%"), "fill 300%: 100% is as high or wide as the picture, 250% the most; for a part of it say on a.b or from x,y,z"),
        (thing("cyl 20 40 hole 30"), "hole 30 is as wide as the cylinder or wider: its radius is 20"),
        (thing("box 40 round 50"), "round 50 is more than half of its smallest side, 20"),
        (thing("ball 20 seg 1"), "seg 1: what is round has 3 to 1024 sides"),
        (thing("cyl 3 -5"), "height is -5: a length is more than 0"),
        (thing(&format!("solid 9,9,9{} cut p.y-1", " p.x-1".repeat(32))), "solid takes 32 expressions, not 33: max(a,b) is where both are, min(a,b) where one of them is"),
        (thing("height 9,9 noise(p) noise(p*2)"), "height takes one expression over p, and noise(p*2) is a second one"),
    ];
    for ((src, line), said) in all {
        assert_eq!(told(&src), [(line, said.to_string())], "{src}");
    }
    // The library bends to any size, and what grows begins with nothing.
    for src in ["mug tall 1\nshot 1s", "ball t*2\nshot 1s", "sun 24:00\nball 3\nshot 1s", "box 4 round 2\nshot 1s 300mm f1.0 orbit -720 fill 250%"] {
        assert!(told(src).is_empty(), "{src} {:?}", told(src));
    }
}
