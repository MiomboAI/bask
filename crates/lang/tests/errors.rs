//! What an author is told when something is wrong.

use em_lang::{Cache, Film};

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

/// They were left out without a word.
#[test]
fn numbers_too_many_are_refused() {
    for (line, what) in [
        ("box 10,4,2,9,9", "box takes one to three lengths, not 5"),
        ("box 10 4 2 9", "box takes one to three lengths, not 4"),
        ("box size 1,2,3,4", "size takes one to three lengths, not 4"),
        ("sheet 21,30,40", "sheet takes one or two lengths, not 3"),
        ("panel 10,20,30", "panel takes one or two lengths, not 3"),
        ("grid 4x3x2 mug", "a grid counts to the right and to the back"),
    ] {
        let e = told(&format!("{line}\nshot 1s"));
        assert!(e.len() == 1 && e[0].1.contains(what), "{line}: {e:?}");
    }
    assert!(told("box 10 4,2\nsheet 21 30\ngrid 4x3 mug\nshot 1s").is_empty());
}

#[test]
fn letters_that_there_are_none_of_are_named() {
    let films = [
        ("text \"ΑΒΓ\" 5", "no letters for ΑΒΓ: there are Latin ones"),
        ("text \"5 € 日\" 5 serif", "no letters for €日"),
        ("title \"Доброе утро\"", "no letters for Добреут"),
        ("title \"ONE\" \"[two]\" low", "no letters for []"),
        ("def sign say=\"A\"\n  text say 5\nsign say \"Ж\"", "no letters for Ж"),
    ];
    for (line, what) in films {
        let e = told(&format!("void\nball 1\n{line}\nshot 2s"));
        assert!(e.len() == 1 && e[0].0 >= 3 && e[0].1.contains(what), "{line}: {e:?}");
    }
    let written = "void\ntext \"Ça va, señor: 100 % & it's Ångström\" 5\ntitle \"Élan\" \"it's 5·6 = 30\"\nshot 2s";
    assert!(told(written).is_empty(), "{:?}", told(written));
}

#[test]
fn a_rounding_that_finds_no_room_is_told() {
    let films = [
        // A flange .5 thick between two corners.
        ("lathe 0,0 1,0 1,.5 .5,.5 .5,3 0,3 round .3", "round corners of 0.3 find no room at 1,0: 0.25 is the most there"),
        ("cyl 1 .3 round .2", "round corners of 0.2 find no room at"),
        ("cyl 1 3 hole .7 round .2", "0.15 is the most there"),
        ("extrude 0,0 4,0 4,1 0,1 height 1 corner .6", "round corners of 0.6 find no room at"),
        ("extrude 0,0 4,0 4,1 0,1 height 1 round .6", "round 0.6 finds no room: 0.475 is the most there"),
        ("def foot r=1\n  lathe 0,0 r,0 r,.5 .5*r,.5 0,3 round .4\nfoot", "round corners of 0.4 find no room at 1,0"),
    ];
    for (line, what) in films {
        let e = told(&format!("void\n{line}\nshot 2s"));
        assert!(e.len() == 1 && e[0].0 >= 2 && e[0].1.contains(what), "{line}: {e:?}");
    }
    for fits in ["lathe 0,0 1,0 1,.5 .5,.5 .5,3 0,3 round .25", "cyl 1 .3 round .15", "cyl 1 3 hole .7 round .15", "extrude 0,0 4,0 4,1 0,1 height 1 corner .5", "extrude 0,0 4,0 4,1 0,1 height 1 round .475"] {
        assert_eq!(told(&format!("void\n{fits}\nshot 2s")), [], "{fits}");
    }
}

#[test]
fn a_thing_by_another_name_is_told_what_it_is_called() {
    let films = [
        ("ktichen", "unknown object 'ktichen' (did you mean kitchen?)"),
        ("sphere 4 red", "unknown object 'sphere' (did you mean ball?)"),
        ("cylinder 2 9", "unknown object 'cylinder' (did you mean cyl?)"),
        ("row of 5 apples", "row of what? unknown object 'apples' (did you mean apple?); the thing is named behind the number: row 9 orange"),
        ("mug\nscatter 20 qwrtz on mug", "scatter of what? unknown object 'qwrtz'; the thing is named behind the number"),
        ("ring 9 radius 3", "ring of what? the thing is named behind the number"),
    ];
    for (line, what) in films {
        let e = told(&format!("void\n{line}\nshot 2s"));
        assert!(e.len() == 1 && e[0].1.contains(what), "{line}: {e:?}");
    }
    // Where it goes may stand before the thing.
    for right in ["bowl\npile 3 in bowl\n  cherry", "plate\nscatter 3 on plate blueberry"] {
        assert_eq!(told(&format!("table\n  {}\nshot 2s", right.replace('\n', "\n  "))), [], "{right}");
    }
    let film = Film::compile("table\n  bowl\n  pile 3 in bowl\n    cherry\nshot 2s").unwrap();
    let sights = film.stage(0, Cache::default()).unwrap().survey().unwrap().sights;
    assert!(sights.iter().any(|s| s.name == "pile of cherry"));
}

/// The word that looks most like it leads away from what was meant.
#[test]
fn a_word_that_is_spelt_right_is_not_taken_for_another() {
    let films = [
        ("rain", "unknown object 'rain': it falls as rainfall; sound rain is only heard"),
        ("desk oak", "unknown object 'desk': a table serves as one, as in: table 120x60"),
        ("person", "unknown object 'person': there are no people"),
        ("qwrtz", "unknown object 'qwrtz'; em words lists all there are, and def qwrtz makes one of your own"),
        ("night", "night does not begin a line, it stands behind another word: sky night"),
        ("wet", "wet is a treatment: say first what has it, as in: ball 3 wet"),
        ("red", "red is a colour: say first what has it, as in: ball 3 red"),
        ("mug at left,2", "unknown name 'left'"),
        ("mug rough f(2)", "unknown function f()"),
        ("sound dog", "sound does not know 'dog'; it takes rain sea wind"),
    ];
    for (line, what) in films {
        let e = told(&format!("table\n{line}\nshot 2s"));
        assert!(e.len() == 1 && e[0].1.starts_with(what) && !e[0].1.contains("did you mean"), "{line}: {e:?}");
    }
}

#[test]
fn an_outline_that_crosses_itself_is_told() {
    let films = [
        ("extrude 0,0 4,4 4,0 0,4 height 1", "the outline crosses itself at 2,2: give its points in order"),
        ("extrude 0,0 4,4 4,0 0,4 height 1 smooth", "crosses itself at 2,2"),
        ("lathe 0,0 3,0 1,3 3,3 1,0 0,1", "crosses itself at 2,1.5"),
        ("lathe 1,0 4,0 4,2 2,2 2,.2 3,1", "crosses itself at 2,0.5"),
        ("sweep 0,0 4,4 4,0 0,4 0,0,0 9,0,0", "the outline crosses itself at 2,2: give its points in order"),
        ("loft 0,0,0 4,0,4 4,0,0 0,0,4 0,3,0", "at height 0, the outline crosses itself at 2,2: give its points in order"),
    ];
    for (line, what) in films {
        let e = told(&format!("void\n{line}\nshot 2s"));
        assert!(e.len() == 1 && e[0].0 == 2 && e[0].1.contains(what), "{line}: {e:?}");
    }
    for right in ["extrude 0,0 4,0 4,4 0,4 height 1", "lathe 0,0 3,0 1,1 1,3 3,3 0,4", "lathe 1,0 4,0 4,2 2,2 2,.6 3,1"] {
        assert_eq!(told(&format!("void\n{right}\nshot 2s")), [], "{right}");
    }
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
fn what_nobody_sees_is_refused() {
    let films = [
        ("ball 3\ncamera 200mm on ball\nshot 2s 35mm on ball", 2, "this camera is never seen: every shot has its own"),
        ("ball 3\nshot 2s\n  camera 200mm on ball\n  camera 35mm on ball", 3, "this camera is never seen: line 4 has another one"),
        ("room\nden\nball 3\nshot 2s", 1, "this place is never seen: line 2 has another one"),
        ("room\nball 3\nshot 2s\n  den\nshot 2s\n  den", 1, "this place is never seen: every shot has its own"),
        ("ball 3\ncamera\nshot 2s", 2, "camera by itself says nothing: camera low 85mm on mug"),
        ("ball 3\nshot 2s\n  look", 3, "look by itself says nothing: look faded"),
        ("ball 3\nfade\nshot 2s", 2, "fade is written: fade in 1s, fade out 2s"),
    ];
    // A shot that only tells how long it is has the camera of the film.
    for shot in ["shot 3 seconds", "shot 3s slowly"] {
        assert_eq!(told(&format!("ball 3\ncamera 200mm on ball\n{shot}")), [], "{shot}");
    }
    for (film, line, what) in films {
        let e = told(film);
        assert!(e.len() == 1 && e[0].0 == line && e[0].1 == what, "{film}: {e:?}");
    }
    // One shot goes by it.
    assert_eq!(told("title \"A\" 2s\nroom\nball 3\ncamera 200mm on ball\nshot 2s 35mm on ball\n  den\nshot 2s"), []);
    assert_eq!(told("ball 3\ncamera 200mm on ball\nshot 2s moody"), []);
}

#[test]
fn a_number_behind_a_place_may_be_a_size() {
    let films = [
        ("mug at 3 12", "is 12 a size? Then it comes first: mug 12 at 3, at 3,12 is one place"),
        ("mug turn 0 -45 0", "is -45 a size? Then it comes first: mug -45 turn 0"),
        ("cup = mug scale 2 9 blue", "is 9 a size? Then it comes first: mug 9 scale 2, scale 2,9 is one place"),
        ("mug\nlight at 0 30", "a light stands at x,y,z"),
        ("mug\nlight left 1 -2", "light takes one strength in stops; a place is x,y,z"),
    ];
    for (line, what) in films {
        let e = told(&format!("void\n{line}\nshot 2s"));
        assert!(e.len() == 1 && e[0].1 == what, "{line}: {e:?}");
    }
}

#[test]
fn numbers_a_camera_has_no_use_for_are_refused() {
    let e = told("ball 3\ncamera on ball focus 0,20");
    assert!(e.len() == 1 && e[0].1.contains("a point x,y,z or a distance"), "{e:?}");
    for word in ["up", "around", "roll", "fill"] {
        let e = told(&format!("ball 3\ncamera on ball {word} 20,3"));
        assert!(e.len() == 1 && e[0].1.contains("takes one number"), "{word}: {e:?}");
    }
    let refused = [
        ("on ball push 100%", "push by 100%: that is all the way to what the camera looks at; push 50% goes half of it"),
        ("on ball zoom out 100%", "zoom by 100%: that leaves nothing of the lens; zoom out 50% shows twice as much"),
        ("on ball zoom 9m", "there is no lens like 9000mm: they go from 3mm to 3000mm"),
        ("on ball truck left 1e30", "truck by 1e30%: 10000% are the most"),
        ("on ball rise 900km", "rise is 90000000: nothing can be farther away than 100 km"),
        ("from 1e30,9,9 to 0,0,0", "from is 1e30: nothing can be farther away than 100 km"),
        ("from 9,9,9 to 0,1e30,0", "to is 1e30: nothing can be farther away than 100 km"),
        ("on ball focus 1e30", "focus is 1e30: nothing can be farther away than 100 km"),
    ];
    for (words, why) in refused {
        assert_eq!(told(&format!("ball 3\ncamera {words}")), [(2, why.to_string())], "{words}");
    }
}

#[test]
fn what_goes_wrong_in_the_library_is_told_at_the_line_of_the_author() {
    let film = Film::compile("table\n  mug\n  nut 1 2 pitch 9\n  ringgear 20 3 mate 30").unwrap();
    let told: Vec<String> = film.proofread().into_iter().map(|e| e.to_string()).collect();
    assert!(told.len() == 2 && told[0].starts_with("3:3 nut cannot be made like this: ") && told[1].starts_with("4:3 ringgear cannot"), "{told:?}");
}

#[test]
fn there_is_one_land_and_one_sea_to_the_horizon() {
    let many = [
        ("ground grass\nball 3\nground sand", 3, "land", 2),
        ("for i 4\n  ground grass", 2, "land", 2),
        ("row 5 ground grass", 1, "land", 5),
        ("ball 3\n  cover 60 ground grass", 2, "land", 60),
        ("sea\ngrid 2x2 sea", 2, "sea", 5),
        ("ground grass\nshot 1s\n  meadow", 3, "land", 2),
    ];
    for (film, line, what, n) in many {
        let e = told(&format!("{film}\nshot 1s"));
        let why = format!("a {what} goes on to the horizon, so a shot has one: with this it has {n}");
        assert!(e.len() == 1 && e[0] == (line, e[0].1.clone()) && e[0].1 == why, "{film}: {e:?}");
    }
    // Beds in a row, water on land, and another land in another shot.
    for film in ["ground grass\nrow 3 gap 200 sow tulip every 9 to 1m", "land 9*noise(p*.01) sand\nsea at 0,-5,0", "shot 1s\n  ground sand\nshot 1s\n  ground snow"] {
        assert_eq!(told(&format!("{film}\nshot 1s")), [], "{film}");
    }
}

#[test]
fn what_is_repeated_has_to_be_there() {
    for head in ["row 5", "grid 3x3", "ring 8", "stack 5", "scatter 9", "pile 6", "pile 6 linen", "bunch 7", "cover 9", "traces 5"] {
        let word = head.split(' ').next().unwrap();
        let but = if head.ends_with("linen") { " linen is a material;" } else { "" };
        assert_eq!(told(&format!("table\n  {head}\nshot 1s")), [(2, format!("{word} of what?{but} the thing is named behind the number: {word} 9 orange"))], "{head}");
    }
    for thing in ["smoke", "sheet 5,5 none"] {
        let e = told(&format!("table\n  pile 3 {thing}\nshot 1s"));
        assert!(e.len() == 1 && e[0].0 == 2, "{thing}: {e:?}");
    }
    // A cloth that hangs falls and lies as it is.
    for film in ["void\npile 3 hang linen 5,5", "table\n  drop 3 hang linen 5,5"] {
        assert_eq!(told(&format!("{film}\nshot 1s")), [], "{film}");
    }
}

#[test]
fn a_material_is_no_thing() {
    let e = told("table\n  oak blue");
    assert!(e.len() == 1 && e[0].1.contains("oak is a material: say first what is made of it, as in: ball 3 oak"), "{e:?}");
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
        (shot("shot 5s 85 on mug"), "two lengths for one shot: 5s and 85s; a lens is written 85mm"),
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

/// A surface, the light and what is heard are what they are within bounds; what
/// lies outside of them would be cut to them in silence.
#[test]
fn an_amount_that_there_is_none_of_is_refused() {
    let all = [
        ("mug rough 40", 11, "rough is 40: it goes from 0 to 1, or to 100%"),
        ("mug rough -.2", 11, "rough is -0.2: it goes from 0 to 1, or to 100%"),
        ("mug steel worn 30", 16, "worn is 30: it goes from 0 to 1, or to 100%"),
        ("tumbler misted -5", 16, "misted is -5: it cannot be less than 0"),
        ("tumbler ior .2", 13, "ior is 0.2: it is 1 in air, 1.33 in water and 2.4 in diamond"),
        ("mug glow -4", 10, "glow is -4: it is in cd/m2, of which a screen has 300 and the sun 1.6e9"),
        ("mug\nsun 700", 5, "sun is 700: it stands so many degrees up, 90 at the most"),
        ("mug\nsun up 95 left", 5, "up is 95: it stands so many degrees up, 90 at the most"),
        ("mug\nsky 300", 5, "sky is 300: 1 is a clear day, and 5 is milky"),
        ("mug\nwind -3", 6, "wind is -3: it is in m/s, and a storm has 25"),
        ("mug\nsound rain 900", 12, "sound is 900: it is in decibels, 6 is twice as loud and 60 are the most"),
        ("mug\nsound rain 900%", 12, "sound is 9: it goes from 0 to 1, or to 100%"),
    ];
    for (line, col, said) in all {
        let e = Film::compile(&format!("{line}\nshot 1s")).map_or_else(|e| e, |f| f.proofread());
        let told: Vec<_> = e.iter().map(|e| (e.span.line, e.span.col, e.msg.as_str())).collect();
        assert_eq!(told, [(line.lines().count() as u32, col, said)], "{line}");
    }
    // What moves out of them stays at the end, and a treatment of one's own
    // takes what it takes.
    for src in ["mug rough t*2\nshot 3s", "mug rough 40% worn 100% glow 600\nsound rain -12\nsky 2\nsun -20\nshot 1s", "mod spotted k=5\n  rough = .1*k\nmug spotted 8\nshot 1s"] {
        assert!(told(src).is_empty(), "{src} {:?}", told(src));
    }
}

/// A size that nothing has is refused where it stands, whoever makes the thing.
#[test]
fn a_size_that_nothing_has_is_refused() {
    let all = [
        ("box 3,-2,1", 5, "size is -2: a length is more than 0"),
        ("cyl 3 0", 7, "height is 0: a length is more than 0"),
        ("cyl 3 2 hole -1", 9, "a hole's radius is -1: a length is more than 0"),
        ("bulb 0", 6, "radius is 0: a length is more than 0"),
        ("ball 200km", 6, "radius is 20000000: nothing can be larger than 100 km"),
        ("ball .00001mm", 6, "radius is 1e-6: nothing can be smaller than 0.0001 mm"),
        ("tube 0,0,0 0,5,0 seg 9999", 1, "seg 9999: what is round has 3 to 1024 sides"),
        ("lathe -3,0 3,4", 1, "-3,0 lies beyond the axis: a point of a lathe is how far from it, 0 or more, and how high"),
        ("tube 0,0,0,-1 0,5,0", 1, "the radius at a point is 0 or more, not -1"),
        ("gear n 20 h -8", 13, "h is -8: a length is more than 0; 0.5 is usual"),
        ("notebook h 0", 12, "h is 0: a length is more than 0; 1.5 is usual"),
        ("gear n -5", 8, "n is -5: it has to be 1 or more; 32 is usual"),
        ("gear .0001 6 .5", 6, "n is 0.0001: it has to be 1 or more; 32 is usual"),
        ("cog 20 3 1 play 900", 1, "play 900 takes more than half of each tooth: 0.471 is the most there"),
        ("croissant crumbs -8", 18, "crumbs is -8: it cannot be less than 0; 14 is usual"),
        ("drop -5 lemon", 6, "count is -5: it cannot be less than 0"),
        ("light window 60", 14, "light is 60: it is in stops, 1 is twice as bright and 20 are the most"),
        ("look ev -1e30", 6, "ev is -1e30: it is in stops, 1 is twice as bright and 20 are the most; -.5 is usual"),
        ("haze 0", 6, "haze is 0: a length is more than 0; 80m is usual"),
        ("drop 3 lemon from -5", 1, "-5 is below where it comes down: it starts at a height of 0 or more"),
        ("row 5 gap 1e30 mug", 11, "gap is 1e30: nothing can be farther away than 100 km"),
        ("drape linen -5,60", 13, "cut is -5: a length is more than 0"),
        ("look saturation -5", 6, "saturation is -5: it cannot be less than 0; .8 is usual"),
        ("title \"A\" -5%", 11, "size is -0.05: it cannot be less than 0"),
        ("sound clock every -5", 13, "every is -5: it cannot be less than 0"),
        ("mug tall -5", 10, "tall is -5: a length is more than 0"),
        ("mug scale 0", 11, "scale 0: 1 is as it is, more is larger; tilt 180 turns it over"),
        ("mug at 200km,0", 8, "at is 20000000: nothing can be farther away than 100 km"),
        ("row -3 mug", 5, "count is -3: it cannot be less than 0"),
        ("hang linen -5,20", 12, "size is -5: a length is more than 0"),
        ("leaf 8 4 teeth -3", 16, "teeth is -3: it cannot be less than 0"),
        ("gear n 1e9", 8, "n is 1e9: that is more than there can be; 32 is usual"),
        ("sea fetch -5", 11, "fetch is -5: it cannot be less than 0"),
        ("for i -3\n  ball 1", 1, "for i -3: it goes from 0 to 200000 times"),
    ];
    for (thing, column, said) in all {
        let told: Vec<String> = Film::compile(&format!("table\n{thing}\nshot 1s")).unwrap().proofread().iter().map(|e| e.to_string()).collect();
        assert_eq!(told, [format!("2:{column} {said}")], "{thing}");
    }
    // What grows begins with nothing, a thing may stand mirrored, and there may
    // be no hole.
    for thing in ["box 3,t,1", "gear h t", "gear n 8+t play 9", "mug tall t*3", "mug scale t", "jug scale -1,1,1", "gear bore 0", "row 0 mug", "grid 0 mug", "grid .5x4 mug", "def rod long=3\n  cyl .2 long\nrod long .5"] {
        assert!(told(&format!("{thing}\nshot 1s")).is_empty(), "{thing}: {:?}", told(&format!("{thing}\nshot 1s")));
    }
}

/// What comes to no number is refused where a statement takes it, with the
/// time if it is none at that moment only.
#[test]
fn a_number_without_end_is_refused() {
    let none = |what: &str| format!("{what} is no number: nothing can be divided by 0");
    let all = [
        ("mug at 4/0,0", 8, none("4/0")),
        ("mug turn 90/(2-2)", 10, none("90/(2-2)").replace("nothing", "2-2 is 0 there, and nothing").replace("divided by 0", "divided by that; max(2-2,.01) is more")),
        ("box 3,0/0,1", 5, none("0/0")),
        ("row 1/0 mug", 5, none("1/0")),
        ("for i 1/0\n  ball 1", 1, none("1/0")),
        ("x = 1/0\nball x", 1, none("1/0")),
        ("ball 10^400", 6, "10^400 is no number: it is too large".into()),
        ("ball 4/t", 6, "4/t is no number at 0 s: t is 0 there, and nothing can be divided by that; max(t,.01) is more".into()),
        ("tube 1/u,u*9,0 radius .2", 6, "1/u,u*9,0 is at no place where u is 0: what it is divided by has to be more than 0 there, like max(u,.01)".into()),
        ("height 9,9 p.x+1e9", 1, "nothing of it is within 100 km: its formula comes to no number, or to one far too large".into()),
    ];
    for (thing, column, said) in all {
        let told: Vec<String> = Film::compile(&format!("table\n{thing}\nshot 1s")).unwrap().proofread().iter().map(|e| e.to_string()).collect();
        assert_eq!(told, [format!("2:{column} {said}")], "{thing}");
    }
}

/// What is used in place of an empty definition would be missing without a word.
#[test]
fn a_definition_says_something() {
    for (line, what) in [
        ("def post", "def post says nothing: what it is made of is indented below it"),
        ("set kitchen", "what it is made of is indented below it; the place that there is stands by itself: kitchen"),
        ("fixture lamp2", "fixture lamp2 says nothing"),
    ] {
        let e = told(&format!("{line}\nmug\nshot 2s"));
        assert!(e.len() == 1 && e[0].0 == 1 && e[0].1.contains(what), "{line}: {e:?}");
    }
}

#[test]
fn a_colour_with_a_hyphen_is_not_black() {
    let e = told("mug navy-blue\nshot 2s");
    assert!(e.len() == 1 && e[0].1.contains("less than nothing"), "{e:?}");
    assert_eq!(told("mug red-.1\nshot 2s"), []);
}

#[test]
fn what_is_counted_in_steps_of_255_is_refused() {
    for (line, what) in [("ball 3 rgb(255,0,0)", "rgb takes from 0 to 1 of each colour"), ("film 4k", "film takes a size and a rate")] {
        let e = told(&format!("{line}\nmug\nshot 2s"));
        assert!(e.len() == 1 && e[0].1.contains(what), "{line}: {e:?}");
    }
}
