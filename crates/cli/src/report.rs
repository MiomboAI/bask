//! What a survey of a shot has found, in lines for a reader who pays for
//! every word: what lights it, what is in the picture, what happens in it, and
//! what is probably not meant.

use crate::phrase::{few, short, size, whole};
use em_base::V3;
use em_lang::{Adrift, Clash, Event, Lighting, Missed, Off, Rest, Sight, Survey, What};

/// `softlight left, candle; kitchen: window left, clear sky, sun 20 up left`
pub fn light(l: &Lighting) -> String {
    let lamps = l.lamps.iter().map(|l| match l.from {
        Some(side) => format!("{} {side}", l.name),
        None => l.name.clone(),
    });
    let sun = l.sun.as_ref().map(|s| {
        let (name, up, from) = (if s.moon { "moon" } else { "sun" }, s.up, s.from);
        match (up < 0.0, s.shines) {
            (true, _) => format!("{name} {:.0} below the horizon {from}", -up),
            (_, true) => format!("{name} {up:.0} up {from}"),
            (_, false) => format!("{name} {up:.0} up {from}, not on the subject"),
        }
    });
    let sky = l.sky.map(|s| format!("{s} sky"));
    let far: Vec<String> = match &l.place {
        None => sun.into_iter().chain(sky).collect(),
        Some(p) => {
            let lamps = p.lamps.then(|| "lamps".to_string());
            let window = p.window.map(|w| format!("window {w}"));
            let mut all: Vec<String> = window.into_iter().chain(sky).chain(sun).chain(lamps).collect();
            if all.is_empty() {
                all.push("an even glow".into());
            }
            all[0] = format!("{}: {}", p.name, all[0]);
            all
        }
    };
    let near: Vec<String> = lamps.collect();
    [few(&near), far.join(", ")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("; ")
}

/// `mug, white glaze, 9x10x11cm centre 62%h sharp, at the end left 74%h`
pub fn sight(o: &Sight, end: Option<&Sight>) -> String {
    let stuff = if o.stuff.is_empty() { String::new() } else { format!(", {}", o.stuff) };
    let mut s = format!("{}{stuff}, {} {}", o.name, size(o.size), framing(o));
    match end {
        None => s += ", leaves the frame",
        Some(e) if (e.height() / o.height() - 1.0).abs() > 0.08 || e.place() != o.place() => {
            s += &format!(", at the end {} {:.0}%h", e.place(), e.height() * 100.0)
        }
        _ => {}
    }
    s
}

/// Where in the picture, how large, how sharp and how much of it.
fn framing(o: &Sight) -> String {
    let mut s = format!("{} {:.0}%h", o.place(), o.height() * 100.0);
    if !o.shows() {
        return s + " hidden";
    }
    // A point blurred over less than a pixel or two still looks sharp.
    s += &if o.blur < 1.2 { " sharp".into() } else { format!(" blur {:.0}", o.blur) };
    if o.hidden > 0.15 {
        s += &format!(" {:.0}% hidden", o.hidden * 100.0);
    }
    let cut = o.cut();
    if !cut.is_empty() && cut.len() < 4 {
        s += &format!(" cut {}", cut.join(" "));
    }
    s
}

/// `drop of apple falls at 0 s, lands at 0.3 s, lies still from 0.8 s at 9,-6 on table: red peel, right 20%h sharp`,
/// with how it looks in the end if it is in the picture then. What only goes
/// along with something else is not worth a line.
pub fn event(e: &Event, seen: Option<&Sight>) -> Option<String> {
    let name = &e.name;
    let span = || format!("{}-{} s", short(e.from.max(0.0)), short(e.until));
    Some(match &e.what {
        What::Falls { dropped, lands, still, on } => {
            let shows = match seen {
                // What was there before has been told with what it is made of.
                Some(s) if s.shows() && *dropped && !s.stuff.is_empty() => format!("{}, {}", s.stuff, framing(s)),
                Some(s) if s.shows() => framing(s),
                Some(_) => "hidden".into(),
                None => "not in the picture".into(),
            };
            // What has landed before the shot begins is not seen to fall.
            let falls = (*lands > 0.0).then(|| {
                let begins = if e.from < 0.0 { String::new() } else { format!(" at {} s", short(e.from)) };
                format!("falls{begins}, lands at {} s", short(*lands))
            });
            let rests = if *still { format!("lies still from {} s", short(e.until)) } else { "still moves in the end".into() };
            let all: Vec<String> = falls.into_iter().chain([rests]).collect();
            format!("{name} {}{}: {shows}", all.join(", "), resting(on))
        }
        What::Pours { onto } => format!("{} pours onto {} {}", e.kind, named(onto), span()),
        What::Rises => format!("{name} rises {}", span()),
        What::Moves { from, to } => {
            let at = |p: &V3| [p.x, p.y, p.z].map(whole).join(",");
            format!("{name} moves from {} to {}", at(from), at(to))
        }
        What::Turns => format!("{name} turns"),
        What::Stirs => format!("parts of {name} move"),
        What::Follows => return None,
    })
}

/// ` at 9,-6 on table`, or for several `, 9 on bowl, 3 on table`
fn resting(on: &[Rest]) -> String {
    match on {
        [Rest { on, count: 1, at }] => format!(" at {},{} on {}", whole(at.0), whole(at.1), named(on)),
        _ => format!(", {}", few(&on.iter().map(|r| format!("{} on {}", r.count, named(&r.on))).collect::<Vec<_>>())),
    }
}

/// What something is on, as far as that has a name.
fn named(on: &Option<String>) -> &str {
    on.as_deref().unwrap_or("the ground")
}

/// `outlines touch: mug + jug; move one or the camera`: no mistake, but it
/// makes a picture look flat.
pub fn hint(v: &Survey) -> Option<String> {
    let touching: Vec<_> = v.touching.iter().map(|(a, b)| format!("{a} + {b}")).collect();
    (!touching.is_empty()).then(|| format!("outlines touch: {}; move one or the camera", few(&touching)))
}

/// `ball is 25 cm above the floor`, `box is 20 of 40 cm deep in the floor`,
/// and what puts it right.
fn footing(a: &Adrift) -> String {
    let cure = |drawn: &str| if a.drawn { drawn.to_string() } else { "without a height it stands there".into() };
    match &a.off {
        Off::Above(None) => format!("{} hangs in the air, there is nothing under it", a.name),
        Off::Above(Some((by, on))) => format!("{} hangs {} cm above {on}: {}", a.name, short(tenth(*by)), cure("it is drawn that high above its own y 0")),
        Off::In(by, tall, on) => {
            format!("{} is {} of {} cm deep in {on}: {}", a.name, short(tenth(*by)), short(tenth(*tall)), cure("it is drawn below its own y 0"))
        }
    }
}

/// To a tenth of a centimetre, and what is small to a hundredth.
fn tenth(v: f32) -> f32 {
    if v < 1.0 { v } else { (v * 10.0).round() / 10.0 }
}

/// What is probably not meant.
pub fn complaints(v: &Survey) -> Vec<String> {
    let footing: Vec<String> = v.adrift.iter().map(footing).collect();
    // What is in the floor has been told.
    let told = |c: &&Clash| v.adrift.iter().any(|a| matches!(&a.off, Off::In(_, _, on) if [&c.a, &c.b].contains(&&a.name) && [&c.a, &c.b].contains(&on)));
    let cuts = match &v.collisions.iter().filter(|c| !told(c)).collect::<Vec<_>>()[..] {
        [] => None,
        [c] => Some(format!("{} and {} cut through each other, {} cm along {}", c.a, c.b, short(tenth(c.deep)), c.along)),
        all => {
            let pairs: Vec<_> = all.iter().map(|c| format!("{} + {}", c.a, c.b)).collect();
            Some(format!("cut through each other: {}", few(&pairs)))
        }
    };
    // An empty room is shown as far as it goes.
    let cramped = v.cramped.filter(|_| v.things).map(|f| format!("no room to step back so far: a {f:.0}mm lens would show as much"));
    let under = v.buried_in.iter().map(|o| format!("the camera is in or under {o}"));
    // Lamps far out of focus are a picture in themselves.
    let glows = |o: &Sight| v.lighting.lamps.iter().any(|l| l.name == o.name);
    let blurred = !v.sights.is_empty() && v.sights.iter().all(|o| o.blur > SOFT && !glows(o));
    let unseen = v.things && !v.sights.iter().chain(&v.later).any(Sight::shows);
    // What never shows at all is told among what is missing.
    let gone = |e: &Event| !v.seen(e).is_some_and(Sight::shows) && v.missed.iter().all(|m| m.name != e.name);
    let lost = v.events.iter().filter(|e| e.own && gone(e)).filter_map(|e| match &e.what {
        What::Falls { on, .. } => Some(format!("{} ends up where it is not seen{}", e.name, resting(on))),
        _ => None,
    });
    let picture = match (unseen, blurred) {
        (true, _) => Some("nothing you made is in the picture".into()),
        (_, true) => Some(focus(v)),
        _ => None,
    };
    // From within a thing that is all one sees.
    let missed: Vec<Missed> = v.missed.iter().filter(|m| m.by.as_ref().is_none_or(|by| !v.buried_in.contains(by))).cloned().collect();
    let missed = if unseen { vec![] } else { missing(&missed) };
    footing.into_iter().chain(cuts).chain(cramped).chain(under).chain(missed).chain(halved(v)).chain(lost).chain(picture).chain(exposed(v)).collect()
}

/// From a blur of so many thousandths of the picture's width a thing is out of
/// focus.
const SOFT: f32 = 3.0;
/// More than this share of a thing beyond the edge of the picture is more than
/// one lets it take off.
const HALVED: f32 = 0.33;

/// `cut off by the edge of the picture: ring (45% of it)`. Where the camera
/// looks at a point, nobody has seen to it that things are in the frame. Where
/// most of them run out of it, the shot is a close one and meant so.
fn halved(v: &Survey) -> Option<String> {
    let stays = |o: &Sight| v.later.iter().any(|l| l.name == o.name && l.outside > HALVED);
    let there = v.sights.iter().filter(|o| o.count == 1 && o.shows() && o.blur < SOFT);
    let (cut, whole): (Vec<&Sight>, Vec<&Sight>) = there.partition(|o| o.outside > HALVED && stays(o));
    let all: Vec<String> = cut.iter().map(|o| format!("{} ({:.0}% of it)", o.name, 100.0 * o.outside)).collect();
    let cure = "if that is meant, aim on what the shot is about by its name";
    (v.aimed && !cut.is_empty() && cut.len() < whole.len()).then(|| format!("cut off by the edge of the picture: {}; {cure}", few(&all)))
}

/// `nothing you made is in focus: that is at 30 cm, mug at 153 cm`
fn focus(v: &Survey) -> String {
    let (c, first) = (&v.scene.camera, &v.sights[0]);
    let away = -(first.at - c.xf[0].o).dot(c.xf[0].z);
    format!("nothing you made is in focus: that is at {:.0} cm, {} at {away:.0} cm", c.focus[0], first.name)
}

/// The meter sets every picture to be as bright as it should be; so far from
/// that there is little left to see.
const STOPS: f32 = 3.0;

fn exposed(v: &Survey) -> Option<String> {
    let ev = v.scene.look.ev;
    let what = if ev < 0.0 { "dark" } else { "bright" };
    (ev.abs() >= STOPS).then(|| format!("ev {}: the picture is {} times as {what} as the light asks for", short(ev), whole(2f32.powf(ev.abs()))))
}

/// `not in the picture: fork, napkin` and `hidden: pea behind mug`, of what the
/// shot itself speaks of.
fn missing(all: &[Missed]) -> Vec<String> {
    let own = || all.iter().filter(|m| m.own);
    let out: Vec<String> = own().filter(|m| !m.hidden).map(|m| m.name.clone()).collect();
    let behind = |m: &Missed| format!("{} behind {}", m.name, m.by.as_deref().unwrap_or("something"));
    let hidden: Vec<String> = own().filter(|m| m.hidden).map(behind).collect();
    [("not in the picture", out), ("hidden", hidden)].into_iter().filter(|l| !l.1.is_empty()).map(|(what, names)| format!("{what}: {}", few(&names))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_lang::{Cache, Film};

    fn survey(src: &str) -> Survey {
        Film::compile(src).unwrap().stage(0, Cache::default()).unwrap().survey().unwrap()
    }

    #[test]
    fn light_is_told_in_one_line() {
        let told = |src: &str| light(&survey(src).lighting);
        assert_eq!(told("ball 5\nsheet 900,900\nsun 9 back left\nsky clear"), "sun 9 up back left, clear sky");
        assert_eq!(told("ball 5\nvoid"), "void: an even glow");
        assert_eq!(told("ball 5\nvoid\nlight left\ncandle at 30,0"), "softlight left, candle; void: an even glow");
        let room = told("ball 5");
        assert!(room.starts_with("room: window left, clear sky, sun 13 up front left, not on the subject"), "{room}");
        assert!(told("ball 5\nlight left").contains("; den: window left"), "{}", told("ball 5\nlight left"));
    }

    #[test]
    fn what_happens_is_told_with_times_and_places() {
        let told = |src: &str| {
            let v = survey(src);
            v.events.iter().filter_map(|e| event(e, v.seen(e))).collect::<Vec<_>>()
        };
        let fallen = told("a = box 30,4,30\ndrop ball 2 on a from 20 after .5s\nshot 4s\n  camera on a far");
        assert!(fallen[0].starts_with("drop of ball falls at 0.5 s, lands at 0.6") && fallen[0].contains(" s, lies still from "), "{fallen:?}");
        assert!(fallen[0].contains(" on a: silver_gray matte, "), "{fallen:?}");
        // This one has landed before the shot begins, but still bounces.
        let landed = told("a = box 90,4,90\ndrop ball 2 rubber on a from 9 bounce .8 after -.4\nshot 3s 35mm on a");
        assert!(landed[0].starts_with("drop of ball lies still from 0.4") && landed[0].contains(" on a: charcoal rubber, "), "{landed:?}");
        let beside = told("a = box 5 at 0,0\ndrop ball 2 from 90,20,0\nshot 4s\n  camera on a close");
        assert!(beside[0].contains(" on the ground: not in the picture"), "{beside:?}");
        let moves = told("a = box 20,3,20\npour honey on a after 1 for 2\nball 3 at -30+t*10,20\nc = cyl 2 9 turn t*40 at 30,0\nshot 4s");
        assert_eq!(moves, ["ball moves from -30,0,20 to 10,0,20", "c turns", "honey pours onto a 1-3 s"]);
    }

    /// One slip in an otherwise faultless film, and what is said about it.
    #[test]
    fn slips_are_found_and_nothing_else_is() {
        const SHOT: &str = "shot 1s 50mm on a";
        let film = |b: &str, shot: &str| format!("studio\na = box 40 red at 0,0\n{b}\n{shot}");
        let ball = "b = ball 20 blue at 60,0";
        let slips = [
            (film("b = ball 20 blue at 60,25,0", SHOT), "b hangs 25 cm above the floor: without a height it stands there"),
            (film("b = box 30 blue at 60,-15,0", SHOT), "b is 15 of 30 cm deep in the floor: without a height it stands there"),
            (film("b = tube 60,9,-20 60,9,20 radius 9\nc = tube -60,0,-20 -60,0,20 radius 9", SHOT), "c is 9.1 of 18 cm deep in the table: it is drawn below its own y 0"),
            (film("b = ball 20 blue at 400,0", SHOT), "not in the picture: b"),
            (film("b = ball 8 blue at 0,-40", "shot 1s 50mm level front on a"), "hidden: b behind a"),
            (film("b = ball 20 blue at 25,0", SHOT), "a and b cut through each other, 14"),
            (film(ball, "shot 1s 50mm on a ev -5"), "ev -5: the picture is 32 times as dark as the light asks for"),
            (film(ball, "shot 1s 50mm on a ev 5"), "ev 5: the picture is 32 times as bright as the light asks for"),
            (film(ball, "shot 1s 50mm from 0,20,0 on b"), "the camera is in or under a"),
            (film(ball, "shot 1s 85mm f1.4 on a focus 30"), "nothing you made is in focus: that is at 29 cm, a at "),
            // A lamp that only lights the picture is not what it shows.
            (film(&format!("{ball}\npanel 90,90 nits 3000 hidden at 0,60,-90"), "shot 1s 85mm f1.4 on a focus 30"), "nothing you made is in focus: that is at 29 cm, a at "),
            (film(ball, "shot 1s 50mm from 0,90,300 to 0,90,900"), "nothing you made is in the picture"),
            (film(&format!("{ball}\nc = box 20 green at -60,0"), "shot 1s 50mm from -50,60,300 to -50,20,0"), "cut off by the edge of the picture: b ("),
            ("table\nmug at 0,90,0\nshot 1s 35mm on table".into(), "mug hangs 16 cm above table: without a height it stands there"),
            ("sheet 900,900\na = box 40 at 0,0\nb = box 40 red at 60,-20,0\nsun 40 left\nshot 1s on a".into(), "b is 20 of 40 cm deep in sheet: without a height it stands there"),
        ];
        for (src, said) in slips {
            let all = complaints(&survey(&src));
            assert!(all.len() == 1 && all[0].starts_with(said), "{src}\n{all:?}\nand not {said}");
        }
        let faultless = [
            film(ball, SHOT),
            film("ring 6 radius 60 ball 6", SHOT),
            film("ball 5 at 0,40,0", SHOT),
            film("cyl 1 60 at 40,0\nbox 30,2,20 at 48,60,0", SHOT),
            film("tube 40,1,0 40,60,0 60,60,0 radius 1\nball 4 at 60,51,0", SHOT),
            film("r = tube 14*cos(u*2*pi),0,14*sin(u*2*pi) radius 4.5 steel at 60,0 tilt 28", SHOT),
            film("for i 30\n  ball 1 at -60+4*i,20+3*i,-30", SHOT),
            "void\nball 5 at 0,20,0\nball 5 at 30,-9,0\nshot 1s".into(),
            film("b = box 60,3,60 oak at 70,40,0\nc = cyl 2 40 steel at 70,0,0", "shot 1s 35mm on a b"),
            film("bulb 3 lumens 400 at 0,190,90\nbulb 3 lumens 400 at 60,30,0", SHOT),
            film(&format!("{ball}\npanel 90,90 nits 3000 hidden at -90,60,-90"), "shot 1s 50mm from 0,60,300 to 0,20,0"),
            // What the shot is about is named; or most runs out of the frame.
            film(&format!("{ball}\nc = box 20 green at -60,0"), "shot 1s 50mm from -50,60,300 on c"),
            film(&format!("{ball}\nc = box 30 green at -60,0"), "shot 1s 50mm f16 from 0,60,170 to 0,10,0"),
            "table\n  mug with coffee\n    spoon in mug\n  plate\n    pile 5 apple\n  candle\nshot 1s".into(),
            "wall = box 300,240,10 at 0,-3,-60\nbox 60,40,3 oak at 0,120,-53.4\nsheet 900,900 at 0,0,0\nsun 40 left\nshot 1s 28mm on wall".into(),
        ];
        for src in faultless {
            assert_eq!(complaints(&survey(&src)), [""; 0], "{src}");
        }
    }

    #[test]
    fn the_films_on_the_card_are_faultless() {
        for e in include_str!("../../../docs/LANGUAGE.md").split("```").skip(1).step_by(2) {
            let film = Film::compile(e).unwrap();
            for s in 0..film.shots.len() {
                assert_eq!(complaints(&film.stage(s, Cache::default()).unwrap().survey().unwrap()), [""; 0], "shot {} of\n{e}", s + 1);
            }
        }
    }

    #[test]
    fn what_is_named_and_not_seen_is_complained_about() {
        let told = |src: &str| complaints(&survey(src));
        let all = told("a = box 10\nb = box 4 at 90,0\nc = box 4 at 0,-20\nshot 2s 85mm level front close on a");
        assert_eq!(all, ["not in the picture: b", "hidden: c behind a"]);
        // What is never in the picture need not be told twice.
        assert_eq!(told("a = box 5 at 0,0\ndrop ball 2 from 90,20,0\nshot 2s 50mm close on a"), ["not in the picture: drop of ball"]);
        let all = told("a = box 20,8,20\nball 2 loose push 90,0,0 at 4,0 on a\nshot 3s 85mm close on a");
        assert!(all.len() == 1 && all[0].starts_with("ball ends up where it is not seen at ") && all[0].ends_with(" on the ground"), "{all:?}");
    }
}
