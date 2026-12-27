//! What an author is told when something is wrong.

use em_lang::Film;

fn told(src: &str) -> Vec<(u32, String)> {
    let film = Film::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
    film.proofread().into_iter().map(|e| (e.span.line, e.msg)).collect()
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
