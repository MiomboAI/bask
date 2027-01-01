//! A wrong line is told together with the line as it should be, if there is only one that it can be:
//! as the line to write where the hand slipped, and as what it may be where it was said in another way.

use em_lang::{mend, Film};

/// What is offered for each line of a film, and what is said of it.
fn told(text: &str) -> Vec<(u32, Option<String>, String)> {
    let errors = Film::compile(text).map_or_else(|e| e, |f| f.proofread());
    mend(text, errors).into_iter().map(|e| (e.span.line, e.mended, e.msg)).collect()
}

/// The line to write in place of the one in the middle of a small film, and the only one that this may be.
fn answers(line: &str) -> (Option<String>, Option<String>) {
    let (_, write, said) = told(&format!("mug\nplate\n{line}\nshot 1s")).into_iter().find(|e| e.0 == 3).unwrap_or_else(|| panic!("nothing is wrong with {line}"));
    (write.clone(), write.or_else(|| only(&said)))
}

/// What a line may be read as, if that is one thing.
fn only(said: &str) -> Option<String> {
    said.split_once("; it may be read as: ").map(|(_, lines)| lines.to_string()).filter(|lines| !lines.contains(", or: "))
}

fn offered(line: &str) -> Option<String> {
    answers(line).1
}

/// Who takes a finished line without a thought gets one only for a slip of the hand.
#[test]
fn only_a_slip_of_the_hand_is_answered_with_the_line_to_write() {
    for (line, right) in [
        ("tabel oak", "table oak"),
        ("table mahagony", "table mahogany"),
        ("MUG Red", "mug red"),
        ("mug { color: red; }", "mug color red"),
        ("mug at 10 cm,0", "mug at 10cm,0"),
        ("box 10 x 20 x 5", "box 10x20x5"),
        ("mug at [1,2]  # so", "mug at 1,2  // so"),
        ("title Hello World", "title \"Hello World\""),
    ] {
        assert_eq!(answers(line).0.as_deref(), Some(right), "{line}");
    }
    for line in ["a red mug", "cup of tea", "sphere(r=5)", "rain", "night", "5 apples on plate", "on plate mug", "ball d=4", "shot 2s on mug bokeh"] {
        let (write, may) = answers(line);
        assert!(write.is_none() && may.is_some(), "{line}: {write:?}, {may:?}");
    }
}

#[test]
fn what_other_languages_write_is_written_as_here() {
    let lines = [
        // brackets, calls and keys
        ("sphere(r=5)", "ball r 5"),
        // Elsewhere its middle is there, here its foot.
        ("Sphere(radius=3).at(1,3,2)", "ball radius 3 at 1,2"),
        ("cube size=4 position=(0,2,0)", "box size 4 at 0,0"),
        ("cylinder(r=2, h=6).translate(8,3,0)", "cyl r 2 h 6 at 8,0"),
        ("cube([10,20,20], center=true)", "box 10,20,20"),
        ("box([10,20,30])", "box 10,20,30"),
        ("cube width=10 height=20 depth=30", "box 10,20,30"),
        ("table oak 1.6m x 0.9m", "table oak 1.6x0.9m"),
        ("box 2 m x 1 m x 1 m", "box 2x1x1m"),
        ("translate([0,0,2]) cube(4, center=true)", "box 4 at 0,0"),
        ("cube(size=4, location=(3,1,2))", "box size 4 at 3,-1"),
        ("camera.position = (0,10,50)", "camera from 0,10,50"),
        ("translate([10,0,0]) sphere(r=5)", "ball r 5 at 10,0,0"),
        ("translate([10,0,5]) sphere(r=5)", "ball r 5 at 10,0"),
        ("box width=10 height=20 depth=5", "box 10,20,5"),
        ("mug position=(5,0,3) scale=2", "mug at 5,0,3 scale 2"),
        ("mug position=\"5 0 3\" rotation=180", "mug at 5,0,3 turn 180"),
        ("color(\"red\") sphere(5);", "ball 5 color red"),
        ("mug with coffee[55% at 25,0,7 turn 35", "mug with coffee 55% at 25,0,7 turn 35"),
        ("mug at [1,2]  # up to here", "mug at 1,2  // up to here"),
        ("play(\"rain\")", "sound rain"),
        ("mug x: 5, z: 3", "mug at 5,3"),
        ("mug at 5,3, turn 45", "mug at 5,3 turn 45"),
        ("mug { color: red; }", "mug color red"),
        ("<mug color=\"red\"/>", "mug color red"),
        ("let cup2 = mug red;", "cup2 = mug red"),
        ("mug name=\"hero\"", "hero = mug"),
        ("cone radius=3 height=10", "cyl radius 3 height 10 top 0"),
        ("cylinder(h=3, d=4, $fn=64)", "cyl h 3 r 2 seg 64"),
        ("box 3 color walnut", "box 3 walnut"),
        ("ball 3 color=\"skyblue\"", "ball 3 color #87ceeb"),
        ("sphere(r=2, color=\"tomato\")", "ball r 2 color #ff6347"),
        ("text bottom-left \"Lisbon\" small .5s-3s", "title bottom left \"Lisbon\" small .5s..3s"),
        ("play music \"slow piano\" volume 0.5", "music slow piano 50%"),
        ("sound thunder at 3s", "sound thunder 3s"),
        ("title \"A\" from 1s to 3s", "title \"A\" 1s..3s"),
        ("title \"A\" fade-in 1s", "title \"A\" fade 1s"),
        ("box 3 material=brushed_steel", "box 3 steel brushed"),
        // half of what goes across
        ("ball d=4", "ball r 2"),
        ("ball 3 diameter", "ball r 1.5"),
        ("ball 7cm in diameter", "ball r 3.5cm"),
        // colours
        ("ball 3 \"red\"", "ball 3 red"),
        ("ball 3 material=gold", "ball 3 gold"),
        ("ball 3 rgb(255,128,0)", "ball 3 #ff8000"),
        ("ball 3 0xff0000", "ball 3 #ff0000"),
        ("ball 3 light blue", "ball 3 #add8e6"),
        // units
        ("mug at 10 cm,0", "mug at 10cm,0"),
        ("mug rotated 45 degrees", "mug turn 45deg"),
        ("mug 12cm tall", "mug tall 12cm"),
        ("mug with coffee 50 %", "mug with coffee 50%"),
        ("box 10 x 20 x 5", "box 10x20x5"),
        ("film 1080p", "film 1920x1080"),
        ("film fps=24 size=1920x1080", "film 24fps 1920x1080"),
        ("sun at 6pm", "sun at 18:00"),
        // signs and capitals
        ("MUG Red", "mug red"),
        ("- mug 2", "mug 2"),
        ("title 'HELLO'", "title \"HELLO\""),
        ("# a mug", "// a mug"),
        ("mug at [1,2]  # so", "mug at 1,2  // so"),
    ];
    for (line, right) in lines {
        assert_eq!(offered(line).as_deref(), Some(right), "{line}");
    }
}

#[test]
fn plain_english_is_written_as_here() {
    let lines = [
        ("a red mug", "mug red"),
        ("there is a mug on the plate", "mug on the plate"),
        ("oak table", "table oak"),
        ("table made of oak", "table oak"),
        ("cup of tea", "cup with tea"),
        ("glass of water", "tumbler with water"),
        ("three red mugs", "row 3 mug red"),
        ("5 apples on plate", "row 5 apple on plate"),
        ("row of 5 apples", "row 5 apple"),
        ("row=5 apple", "row 5 apple"),
        ("3 books", "row 3 book"),
        ("12 birch trees", "row 12 tree birch"),
        ("mug x3", "row 3 mug"),
        ("4 plates in a circle", "ring 4 plate"),
        ("2x3 grid of plates", "grid 2x3 plate"),
        ("ring 9 radius pi*9 mug of steel", "ring 9 radius pi*9 mug steel"),
        ("on plate mug", "mug on plate"),
        ("mug in the middle", "mug at 0,0"),
        ("scene kitchen", "kitchen"),
        ("beach", "ground sand beach"),
        ("night", "sky night"),
        ("sunset", "sun sunset"),
        ("rain", "rainfall"),
        ("rain sound", "sound rain"),
        ("mood: warm", "look warm"),
        ("time 18:00", "sun 18:00"),
        ("steam rising from mug", "steam on mug"),
        ("mug tilted 20 degrees", "mug tilt 20deg"),
        ("mug navy blue", "mug #000080"),
        ("sad piano music", "music sad piano"),
        ("music 72 bpm", "music tempo 72"),
        ("warm light from the left", "light warm from the left"),
        ("caption HELLO", "title low \"HELLO\""),
        ("title Hello World", "title \"Hello World\""),
        ("3s shot of mug", "shot 3s on mug"),
        ("shot 2s 85 mm f/2.8 on mug", "shot 2s 85mm f2.8 on mug"),
        ("shot duration=3 lens=85 aperture=2 mug", "shot 3s 85mm f2 on mug"),
        ("shot 2s on mug bokeh", "shot 2s on mug shallow"),
        ("tabel oak", "table oak"),
        ("table mahagony", "table mahogany"),
    ];
    for (line, right) in lines {
        assert_eq!(offered(line).as_deref(), Some(right), "{line}");
    }
}

/// Nothing is better than something wrong.
#[test]
fn what_cannot_be_known_is_not_offered() {
    // Which of them is meant, or how many, or what it is at all.
    let lines = [
        "desk oak", "person", "fire", "mugs", "apples", "mug ceramic", "snow", "piano", "brush", "steak", "sauce", "peppers", "mug of steel and glass",
        "mug at left,2", "box 10,4,2,9,9", "ball size=3", "heavy rain", "coffee table", "mug with handle", "translate([1,2,3]) cube(4)",
        "cylinder(10,3)", "coffee mug", "mug x 3", "3 glasses", "shot 1 3s on mug", "120x60 table", "some apples", "hold 3s",
        // A line that was cut off, or has lost a sign in its middle.
        "mug turn 20*", "mug turn (", "mug at 1,2,=", "mug at .5,= turn 15", "mug turn 5) red", "box 1 2[3", "shot 3..1s on mug", "shot 1s 1,2,3mm", "film 1280x720 fps", "sun 5.5 \"", "box 3,4,, round 0", "box 3 up=.at 1,2",
        "mug red #aethea10 tall 9", "mug at [,5]", "mug made of", "behind the plate", "mug at 2,( turn 8", "mug at 2,8 x 6", "sky f 2", "46 at 28,122", "3 gardens", "3 stars", "city 2", "sound rain volume 80", "mug at 30,2 mm", "box 60 a 1.6", "has 5 plate radius 3", "\"MUG 27\" low", "to 1,2,3 2s", "beach at 9,-1", "tree 560 s 2,0", "at broken sun sunset back", "shot 2s 35mm of 15", "mug at 2, turn 80", "7s 85mm f1.4 sun up 34 back", "4s 50mm sky clear", "table oak 1.6 x 0.8", "table 160cm x 0.9m", "box 2m x 1m x 50cm", "mug.color = \"red\"", "plate.scale(2)", "mug = Mug(height=0.1)", "mug(height=.1)", "table(width=1.6, depth=.9)", "shot 1s from 0,3, to 0,0,-9 on mug", "shot 1s on mug around0-14", "mug at 1,2,[ tall 9", "from 0,90,70 on 0,80,0",
    ];
    for line in lines {
        assert_eq!(offered(line), None, "{line}");
    }
    // Both are named.
    for (line, ways) in [
        ("translate([1,2,3]) cube(4)", "it may be read as: box 4 at 1,2,3, or: box 4 at 1,3,-2, or: box 4 at 3,3,-4"),
        ("translate([20,0,0]) cube([1,1,3], center=true)", "it may be read as: box 1,1,3 at 20,0,0, or: box 1,3,1 at 20,0,0"),
        ("cube([1,2,3])", "it may be read as: box 1,2,3, or: box 1,3,2"),
        ("mug position=(3,1,0)", "it may be read as: mug at 3,0,-1, or: mug at 3,1,0"),
        ("cylinder(10,3)", "it may be read as: cyl 10,3, or: cyl 3,10"),
        ("mug x 3", "it may be read as: mug at 3,0, or: row 3 mug"),
        ("mug rotation=(0,45,0)", "it may be read as: mug turn -45, or: mug turn 45"),
        ("mug rotation=45", "it may be read as: mug turn -45, or: mug turn 45"),
        ("box 10 20 5 pos 0 2.5 0", "it may be read as: box 10 20 5 at 0,-7.5,0, or: box 10 20 5 at 0,0,-2.5, or: box 10 20 5 at 0,2.5,0"),
        ("mug rotate y 45", "it may be read as: mug turn -45, or: mug turn 45"),
        ("ball 3 color gold", "it may be read as: ball 3 color #ffd700, or: ball 3 gold"),
        ("translate([0,0,1]) cylinder(h=20, r1=5, r2=3)", "it may be read as: cyl h 20 radius 5 top 3 at 0,0,1, or: cyl h 20 radius 5 top 3 at 0,1,0"),
        ("sphere(r=1, pos=[0,3,-3])", "it may be read as: ball r 1 at 0,2,-3, or: ball r 1 at 0,3,-3"),
        ("shot 1s on plate # up 8", "it may be read as: shot 1s on plate  // up 8, or: shot 1s on plate up 8"),
        ("coffee mug", "it may be read as: mug, or: mug with coffee"),
        ("mug turn sin(t*40", "it may be read as: mug turn sin(t)*40, or: mug turn sin(t*40)"),
    ] {
        let all = told(&format!("plate\nplate\n{line}\nshot 1s"));
        assert!(all.iter().any(|e| e.0 == 3 && e.2.ends_with(ways)), "{line}: {all:?}");
    }
}

/// Where no line can be offered, at least what is said leads on.
#[test]
fn what_is_said_of_a_line_is_about_the_line() {
    for (line, say) in [
        ("cut to closeup of mug", "the shots follow one another in cuts"),
        ("pan left to right slowly", "the camera turns on the line of its shot"),
        ("focal length 50mm f/1.8 wide", "stand on the line of a shot"),
        ("a round wooden table with four chairs", "the rest stands behind it: table"),
        ("add a cat sleeping on the plate", "'cat' is no thing that there is: there are no animals"),
        ("mountain lake at dawn", "the ground has them"),
        ("for i in range(10): box(at=(i,0,0))", "for i 10, and what is repeated stands below it"),
        ("mug.position.y = 2", "mug at 5,0 turn 45"),
        ("floor: checkerboard black", "a wall by itself is a box"),
        ("text \"THE END\" center white dripping", "title \"A\""),
        ("a red bicycle leaning on the plate", "there is only a car"),
        ("two cups on the plate, 20 cm apart", "row 2 cup"),
        ("INT. KITCHEN - MORNING", "a place stands on a line by itself: kitchen"),
        ("plates scattered around", "row 3 plate"),
        ("three birches behind the plate", "row 5 tree pine"),
        ("mug(height=.1)", "a number by itself is in cm"),
        ("mug at night", "it belongs elsewhere: sky night"),
        ("light sun up 30", "sun up 30"),
        ("light 45deg left", "light around 45"),
        ("sun low in the west", "it takes low high"),
        ("mug red x3 glossy foo", "how many stands in front: row 3 mug"),
        ("fog density 0.03", "haze 80m"),
    ] {
        let all = told(&format!("mug\nplate\n{line}\nshot 1s"));
        assert!(all.iter().any(|e| e.0 == 3 && e.1.is_none() && e.2.contains(say)), "{line}: {all:?}");
    }
}

#[test]
fn a_line_is_seen_where_it_stands() {
    let told = |text: &str| told(text).into_iter().map(|(line, write, said)| (line, write.or_else(|| only(&said)), said)).collect::<Vec<_>>();
    // What others say of it holds.
    let ball = told("sphere 5 red\nmug on sphere\nshot 1s on sphere");
    assert_eq!(ball[0].1.as_deref(), Some("sphere = ball 5 red"));
    // A word that the film has a use for is none of ours.
    let own = told("def sunset\n  ball 3\nsunsett\nsunset\nshot 1s");
    assert_eq!(own[0].1.as_deref(), Some("sunset"));
    // What it stands on, and for the line to write how far it is indented.
    let inner = told("table\n  red mug at 3,0\nshot 2s");
    assert_eq!((inner[0].0, inner[0].1.as_deref()), (2, Some("mug red at 3,0")));
    let slip = told("table\n  mgu red at 3,0\nshot 2s");
    assert_eq!((slip[0].0, slip[0].1.as_deref()), (2, Some("  mug red at 3,0")));
    // Values, and definitions that are used further down.
    let def = told("def post h=5\n  cylinder radius=1 height=h\npost 9\nshot 1s");
    assert_eq!(def[0].1.as_deref(), Some("cyl radius 1 height h"), "{def:?}");
    // What is cut, and what cuts it.
    let cut = told("difference steel\n  box 8,1,5\n  cyl 1 1\nshot 1s");
    assert_eq!(cut[0].1.as_deref(), Some("cut steel"), "{cut:?}");
    // Nobody makes one where the camera looks at it, and there it would pass.
    let seen = told("def dish c=#fff\n  disc 3\ndef pair\n  dish c=red dwn=1\nshot 1s on pair\n  pair");
    assert_eq!(seen[0].1, None, "{seen:?}");
    // A shot that is wrong itself is still the one that this line belongs to.
    let other = told("def post up=1\n  box up\ndef pair\n  post\nshot 1s on pai\n  box 1+up,2,3 2,1\n  pair");
    assert!(other.iter().all(|e| e.0 != 6 || e.1.is_none()), "{other:?}");
    // Nobody looks at what is indented there.
    let deaf = told("mug\nfilm 640x360\n  red mug\nshot 1s");
    assert!(deaf.iter().all(|e| e.1.is_none()), "{deaf:?}");
    // One mistake may hide another, and they can only go together.
    let both = told("Shot 1s 50mm on Mug medium\n  Mug;\n");
    let lines: Vec<_> = both.iter().map(|e| (e.0, e.1.as_deref())).collect();
    assert_eq!(lines, [(1, Some("shot 1s 50mm on mug medium")), (2, Some("  mug"))]);
}

#[test]
fn the_right_line_is_shown_below_the_mistake() {
    let said = |text: &str| mend(text, Film::compile(text).map_or_else(|e| e, |f| f.proofread()))[0].to_string();
    assert_eq!(said("table\n  red mug\nshot 1s"), "2:3 red is a colour: say first what has it, as in: ball 3 red; it may be read as: mug red");
    let slip = said("tabel oak\nshot 1s");
    assert!(slip.ends_with("\n  write: table oak"), "{slip}");
}

/// Whatever somebody writes is looked into and told, and nothing breaks off or goes round for ever.
#[test]
fn no_heap_of_words_is_too_much() {
    let pieces = [
        "mug", "on", "at", "left", "turn", "3", "1,2", ",", "=", ":", "(", ")", "[", "]", "{", "}", ";", "x", "x3", "*", "-", ".", "..", "of", "a", "in", "row", "glasses",
        "\"A\"", "'", "#", "#f0", "<", ">", "/", "pm", "12", "fps", "film", "shot", "title", "sphere", "set", "def", "let", "diameter", "red", "sunset", "position", "é", "f", "s",
    ];
    let mut n = 1u32;
    let mut next = |below: usize| {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (n >> 8) as usize % below
    };
    for _ in 0..150 {
        let lines: Vec<String> = (0..4).map(|_| (0..1 + next(5)).map(|_| pieces[next(pieces.len())]).collect::<Vec<_>>().join(["", " "][(next(4) > 0) as usize])).collect();
        let text = lines.join("\n");
        if let Err(errors) = Film::compile(&text) {
            let n = errors.len();
            assert!(mend(&text, errors).len() >= n, "{text}");
        }
    }
}
