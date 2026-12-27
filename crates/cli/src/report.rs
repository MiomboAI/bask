//! What a survey of a shot has found, in lines for a reader who pays for
//! every word: what lights it, what is in the picture, what happens in it, and
//! what is probably not meant.

use crate::phrase::{few, short, size, whole};
use em_base::V3;
use em_lang::{Event, Lighting, Missed, Rest, Sight, Survey, What};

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

/// What is probably not meant.
pub fn complaints(v: &Survey) -> Vec<String> {
    let cuts = match &v.collisions[..] {
        [] => None,
        [(a, b)] => Some(format!("{a} and {b} cut through each other")),
        all => {
            let pairs: Vec<_> = all.iter().map(|(a, b)| format!("{a} + {b}")).collect();
            Some(format!("cut through each other: {}", few(&pairs)))
        }
    };
    let touching: Vec<_> = v.touching.iter().map(|(a, b)| format!("{a} + {b}")).collect();
    let touching = (!touching.is_empty()).then(|| format!("outlines touch in the picture: {}; move one or the camera", few(&touching)));
    let cramped = v.cramped.map(|f| format!("no room to step back so far: a {f:.0}mm lens would show as much"));
    let under = v.buried_in.iter().map(|o| format!("the camera is in or under {o}"));
    let blurred = !v.sights.is_empty() && v.sights.iter().all(|o| o.blur > 3.0);
    let unseen = v.things && !v.sights.iter().chain(&v.later).any(Sight::shows);
    // What never shows at all is told among what is missing.
    let gone = |e: &Event| !v.seen(e).is_some_and(Sight::shows) && v.missed.iter().all(|m| m.name != e.name);
    let lost = v.events.iter().filter(|e| e.own && gone(e)).filter_map(|e| match &e.what {
        What::Falls { on, .. } => Some(format!("{} ends up where it is not seen{}", e.name, resting(on))),
        _ => None,
    });
    let picture = match (unseen, blurred) {
        (true, _) => Some("nothing you made is in the picture"),
        (_, true) => Some("nothing you made is in focus"),
        _ => None,
    };
    let missed = if unseen { None } else { missing(&v.missed) };
    cuts.into_iter().chain(touching).chain(cramped).chain(under).chain(missed).chain(lost).chain(picture.map(String::from)).collect()
}

/// `not in the picture: fork, napkin; behind other things: pea`, of what the
/// shot itself speaks of.
fn missing(all: &[Missed]) -> Option<String> {
    let named = |hidden: bool| all.iter().filter(|m| m.own && m.hidden == hidden).map(|m| m.name.clone()).collect::<Vec<_>>();
    let told = |what: &str, names: &[String]| (!names.is_empty()).then(|| format!("{what}: {}", few(names)));
    let both = [told("not in the picture", &named(false)), told("hidden behind other things", &named(true))];
    let both: Vec<String> = both.into_iter().flatten().collect();
    (!both.is_empty()).then(|| both.join("; "))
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

    #[test]
    fn what_is_named_and_not_seen_is_complained_about() {
        let told = |src: &str| complaints(&survey(src));
        let all = told("a = box 10\nb = box 4 at 90,0\nc = box 4 at 0,-20\nshot 2s 85mm level front close on a");
        assert_eq!(all, ["not in the picture: b; hidden behind other things: c"]);
        // What is never in the picture need not be told twice.
        assert_eq!(told("a = box 5 at 0,0\ndrop ball 2 from 90,20,0\nshot 2s 50mm close on a"), ["not in the picture: drop of ball"]);
        let all = told("a = box 20,8,20\nball 2 loose push 90,0,0 at 4,0 on a\nshot 3s 85mm close on a");
        assert!(all.len() == 1 && all[0].starts_with("ball ends up where it is not seen at ") && all[0].ends_with(" on the ground"), "{all:?}");
    }
}
