//! What happens in a shot: what falls and when it lands, what is poured onto
//! what, and what moves.

use crate::group::Solid;
use crate::sims::{Act, Way};
use crate::survey::Listed;
use em_base::V3;

/// Something that happens in a shot.
#[derive(Clone, Debug)]
pub struct Event {
    /// What it happens to, by the names it has among the sights.
    pub name: String,
    pub kind: String,
    pub what: What,
    /// When it begins and is over, in seconds of the shot. What falls has come
    /// to rest by then.
    pub from: f32,
    pub until: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// The first of them lands at that second.
    Falls { lands: f32 },
    /// What the liquid comes down on, if on anything.
    Pours { onto: Option<String> },
    Moves,
}

/// An act among the `things` there are, in a shot that begins at scene time
/// `start`.
pub(crate) fn done(a: &Act, start: f32, things: &[Listed]) -> Event {
    let what = match a.way {
        Way::Falls { lands } => What::Falls { lands: lands - start },
        Way::Pours { foot } => What::Pours { onto: below(things, foot).map(|l| l.name.clone()) },
    };
    Event { name: a.name.clone(), kind: a.kind.to_string(), what, from: a.from - start, until: a.until - start }
}

/// The first thing below a point.
fn below(things: &[Listed], p: V3) -> Option<&Listed> {
    // What it lands on may be a little higher than it was meant for.
    let from = p + V3::Y;
    let all = things.iter().filter_map(|l| Some((l.solid.cast(from, -V3::Y)?, l)));
    all.min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}

/// What is somewhere else `later` in a shot of length `dur`, or turned.
pub(crate) fn moves(first: &[Listed], later: [&[Listed]; 2], dur: f32) -> Vec<Event> {
    let same = |l: &Listed, all: &[Listed]| all.iter().find(|o| o.name == l.name).is_none_or(|o| !moved(&l.solid, &o.solid));
    let moving = first.iter().filter(|l| later.iter().any(|all| !same(l, all)));
    moving.map(|l| Event { name: l.name.clone(), kind: l.kind.to_string(), what: What::Moves, from: 0.0, until: dur }).collect()
}

/// Would anybody notice that a thing is not where it was?
fn moved(a: &Solid, b: &Solid) -> bool {
    // A hundredth of its size, or half a degree.
    let little = 0.01 * a.bounds.size().max_comp();
    let turned = |x: V3, y: V3| (x - y).len() > 0.01 * x.len();
    let mut pieces = a.group.solids().map(|p| p.1).zip(b.group.solids().map(|p| p.1));
    (b.bounds.center() - a.bounds.center()).len() > little
        || pieces.any(|(x, y)| (y.o - x.o).len() > little || turned(x.x, y.x) || turned(x.y, y.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cache, Film, Glimpse, Sight, Stage};

    fn on_stage<T>(src: &str, ask: impl Fn(&mut Stage) -> T) -> T {
        let film = Film::compile(src).unwrap();
        let mut stage = film.stage(0, Cache::default()).unwrap();
        ask(&mut stage)
    }

    fn of<'g>(g: &'g Glimpse, name: &str) -> &'g Sight {
        g.sights.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("{name} in {:?}", g.sights))
    }

    #[test]
    fn what_falls_can_be_seen_on_its_way_and_where_it_lies_in_the_end() {
        let src = "table oak\n  fruit = drop 3 ball 2 on table from 20 after .5 over 1\nshot 3s\n  camera 50mm still on 0,78,0 from 0,100,80";
        on_stage(src, |stage| {
            let all = stage.events().unwrap();
            let [Event { name, kind, what: What::Falls { lands }, from, until }] = &all[..] else { panic!("{all:?}") };
            assert_eq!((name.as_str(), kind.as_str(), *from), ("fruit", "ball", 0.5));
            // 20 cm take a fifth of a second.
            assert!((0.66..0.74).contains(lands) && (1.2..2.95).contains(until), "{all:?}");
            assert!(stage.glimpse(0.4).unwrap().sights.iter().all(|s| s.name != "fruit"));
            let (falls, lies) = (stage.glimpse(lands - 0.02).unwrap(), stage.glimpse(3.0).unwrap());
            let (falls, lies) = (of(&falls, "fruit"), of(&lies, "fruit"));
            assert_eq!((falls.count, lies.count), (1, 3));
            // At 2 m/s it is 4 cm up, or 7 if it lands just after a tick.
            assert!((77.0..83.5).contains(&falls.at.y) && (lies.at.y - 76.0).abs() < 0.2, "{falls:?} {lies:?}");
        });
    }

    #[test]
    fn what_is_poured_comes_down_on_something() {
        let all = on_stage("table oak\n  mug\n  pour coffee into mug after .5\nshot 2s 50mm on mug", |s| s.events().unwrap());
        let [Event { kind, what: What::Pours { onto }, from, until, .. }] = &all[..] else { panic!("{all:?}") };
        assert_eq!((kind.as_str(), onto.as_deref(), *from), ("coffee", Some("mug"), 0.5));
        assert!(until > from, "{all:?}");
    }

    #[test]
    fn what_moves_or_turns_is_told_from_what_stands() {
        let src = "box 4 at 0,0\na = ball 3 at -20+t*10,0\nb = box 3 at 12,0 turn t*20\nshot 2s 35mm still on box";
        let all = on_stage(src, |s| s.events().unwrap());
        assert_eq!(all.iter().map(|e| (e.name.as_str(), &e.what)).collect::<Vec<_>>(), [("a", &What::Moves), ("b", &What::Moves)]);
    }

    #[test]
    fn things_are_known_by_what_they_are_and_counted() {
        let src = "table oak\n  fruit = row 3 apple gap 2\n  g = group at 0,20\n    lemon\n    lemon at 9,0\nshot 2s 35mm on table high";
        let now = on_stage(src, |s| s.glimpse(0.0).unwrap());
        let of = |kind: &str| now.sights.iter().filter(|s| s.kind == kind).map(|s| (s.name.as_str(), s.count)).collect::<Vec<_>>();
        assert_eq!((of("apple"), of("lemon").len()), (vec![("fruit", 3)], 2));
        assert!(now.daylight && !now.outdoors && now.eye.y > 75.0);
    }
}
