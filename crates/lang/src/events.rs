//! What happens in a shot: what falls and where it comes to rest, what is
//! poured onto what, and what moves because the film says so.

use crate::group::Solid;
use crate::listed::{gathered, Listed};
use crate::sims::{Act, Way};
use em_base::{v3, Xf, V3};
use std::cmp::Reverse;
use std::collections::HashSet;

/// Something that happens in a shot.
#[derive(Clone, Debug)]
pub struct Event {
    /// What it happens to, by the name it has among the sights.
    pub name: String,
    /// What that is, whatever it is called: of what is poured, the liquid.
    pub kind: String,
    /// The shot itself speaks of it.
    pub own: bool,
    pub what: What,
    /// When it begins and is over, in seconds of the shot. What comes to rest
    /// has done so by then.
    pub from: f32,
    pub until: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// The first of them lands at that second. By the end of the shot all lie
    /// `still` or not, and each of them on something. What is `dropped` is not
    /// there before; other things only lose their hold.
    Falls { dropped: bool, lands: f32, still: bool, on: Vec<Rest> },
    /// What the liquid comes down on, if on anything.
    Pours { onto: Option<String> },
    /// Steam or smoke.
    Rises,
    /// The middle of its foot goes from here to there.
    Moves { from: V3, to: V3 },
    Turns,
    /// It stays, but not every part of it does, or not as it was: cloth in the
    /// air, the hands of a clock.
    Stirs,
    /// It goes along with what it is part of or stands on.
    Follows,
}

/// Where things lie that have fallen.
#[derive(Clone, Debug, PartialEq)]
pub struct Rest {
    /// None for the ground.
    pub on: Option<String>,
    pub count: usize,
    /// The last of them, from the middle of what it lies on, as in `at x,z`.
    pub at: (f32, f32),
}

/// A shot from beginning to end.
pub(crate) struct Story<'a> {
    pub acts: &'a [Act],
    /// What there is to be looked at when it begins, halfway and in the end,
    /// every object by itself.
    pub things: [&'a [Listed]; 3],
    /// The names of those that the shot itself speaks of.
    pub own: &'a HashSet<String>,
    /// Scene time at which it begins, and how many seconds it takes.
    pub start: f32,
    pub dur: f32,
}

impl Story<'_> {
    /// Everything that happens, in the order in which it begins.
    pub fn events(&self) -> Vec<Event> {
        let [first, half, last] = self.things.map(gathered);
        let falls: Vec<Event> = last.iter().filter_map(|l| self.fall(l, &last)).collect();
        let others = first.iter().filter(|l| falls.iter().all(|f| f.name != l.name));
        let moves: Vec<Event> = others.filter_map(|l| self.movement(l, [&half, &last])).collect();
        let pours = self.begun().filter_map(|a| self.pour(a, &half));
        let mut all: Vec<Event> = falls.into_iter().chain(pours).chain(self.airs()).chain(moves).collect();
        all.sort_by(|a, b| a.from.max(0.0).total_cmp(&b.from.max(0.0)));
        all
    }

    /// What goes on in the shot, and not only before it.
    fn begun(&self) -> impl Iterator<Item = &Act> {
        self.acts.iter().filter(|a| a.from < self.start + self.dur && a.until > self.start)
    }

    fn acts(&self, l: &Listed, is: fn(&Way) -> bool) -> Vec<&Act> {
        self.begun().filter(|a| is(&a.way) && l.all.contains(&a.thing.name)).collect()
    }

    /// Something that happens to `l` while the `acts` go on, or all the time
    /// if there are none.
    fn event(&self, l: &Listed, acts: &[&Act], what: What) -> Event {
        let times = acts.iter().map(|a| (a.from - self.start, a.until - self.start));
        let (from, until) = times.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))).unwrap_or((0.0, self.dur));
        let own = l.all.iter().any(|name| self.own.contains(name));
        Event { name: l.name.clone(), kind: l.it.kind.to_string(), own, what, from, until }
    }

    /// How `l` falls, if it does, and where it is among `all` in the end. Of a
    /// row of dominoes that includes those that only lean on others.
    fn fall(&self, l: &Listed, all: &[Listed]) -> Option<Event> {
        let acts = self.acts(l, |w| matches!(w, Way::Goes { .. }));
        let (mut first, mut rests, mut on): (Option<f32>, _, Vec<Rest>) = (None, true, vec![]);
        for a in &acts {
            let Way::Goes { lands, still, last } = &a.way else { continue };
            first = first.into_iter().chain(*lands).reduce(f32::min);
            rests &= still;
            for p in last {
                let under = below(self.things[2], *p, &a.thing.name);
                let middle = under.map_or(V3::ZERO, |u| u.it.solid.middle());
                // One of a heap is as good as another.
                let named = |u: &Listed| if entry(all, u).is_heap() { u.it.name.to_string() } else { u.name.clone() };
                let (under, at) = (under.map(named), (p.x - middle.x, p.z - middle.z));
                match on.iter_mut().find(|r| r.on == under) {
                    Some(r) => (r.count, r.at) = (r.count + 1, at),
                    None => on.push(Rest { on: under, count: 1, at }),
                }
            }
        }
        on.sort_by_key(|r| Reverse(r.count));
        let dropped = acts.iter().all(|a| a.thing.it.solid.group.set);
        Some(self.event(l, &acts, What::Falls { dropped, lands: first? - self.start, still: rests, on }))
    }

    fn pour(&self, a: &Act, half: &[Listed]) -> Option<Event> {
        let Way::Pours { liquid, foot } = &a.way else { return None };
        // What it lands on may be a little higher than it was meant for.
        let under = below(self.things[1], *foot + V3::Y, &a.thing.name);
        let onto = under.map(|u| entry(half, u).name.clone());
        Some(Event { kind: liquid.to_string(), ..self.event(&a.thing, &[a], What::Pours { onto }) })
    }

    /// Steam, smoke and cloth: of many of one name it is told once.
    fn airs(&self) -> Vec<Event> {
        let all = |is: fn(&Way) -> bool, what: What| {
            let things: Vec<Listed> = self.begun().filter(|a| is(&a.way)).map(|a| a.thing.clone()).collect();
            gathered(&things).into_iter().map(move |l| self.event(&l, &self.acts(&l, is), what.clone()))
        };
        all(|w| matches!(w, Way::Rises), What::Rises).chain(all(|w| matches!(w, Way::Stirs), What::Stirs)).collect()
    }

    /// Where `l` gets to without falling, by what is there `later`.
    fn movement(&self, l: &Listed, later: [&[Listed]; 2]) -> Option<Event> {
        let changes = later.iter().filter_map(|all| change(&l.it.solid, &all.iter().find(|o| o.name == l.name)?.it.solid));
        // What comes back has been somewhere halfway.
        let far = |w: &What| if let What::Moves { from, to } = w { (*to - *from).len() } else { 0.0 };
        let what = changes.max_by(|a, b| far(a).total_cmp(&far(b)))?;
        if l.it.blends && what == What::Stirs {
            // The parts of a group have names of their own.
            return None;
        }
        let slides = self.acts(l, |w| matches!(w, Way::Goes { .. }));
        let what = if l.it.timed || !slides.is_empty() { what } else { What::Follows };
        Some(self.event(l, &slides, what))
    }
}

/// The one under which `l` is told.
fn entry<'l>(all: &'l [Listed], l: &'l Listed) -> &'l Listed {
    all.iter().find(|e| e.all.contains(&l.name)).unwrap_or(l)
}

/// The first thing below a point, `but` for one.
fn below<'l>(things: &'l [Listed], p: V3, but: &str) -> Option<&'l Listed> {
    let all = things.iter().filter(|l| !l.it.blends && l.name != but);
    let met = all.filter_map(|l| Some((l.it.solid.cast(p, -V3::Y)?, l)));
    met.min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}

/// What has become of a thing, as far as anybody would notice.
fn change(a: &Solid, b: &Solid) -> Option<What> {
    // A hundredth of its size, or half a degree.
    let little = 0.01 * a.bounds.size().max_comp();
    let turned = |x: &Xf, y: &Xf| [(x.x, y.x), (x.y, y.y)].iter().any(|(p, q)| (*q - *p).len() > 0.01 * p.len());
    let pieces: Vec<(Xf, Xf)> = a.group.solids().map(|p| p.1).zip(b.group.solids().map(|p| p.1)).collect();
    let moved = pieces.iter().filter(|(x, y)| (y.o - x.o).len() > little || turned(x, y)).count();
    let whole = moved == pieces.len() && pieces.first().is_some_and(|(x, y)| (y.mean_scale() / x.mean_scale() - 1.0).abs() < 0.01);
    if moved == 0 && (b.bounds.center() - a.bounds.center()).len() <= little {
        return None;
    }
    if !whole {
        return Some(What::Stirs);
    }
    let (x, y) = &pieces[0];
    let axis = a.middle();
    let [from, heart] = [a.bounds.lo.y, a.bounds.center().y].map(|h| v3(axis.x, h, axis.z));
    let way = (*y * x.inverse()).point(heart) - heart;
    // What tilts or sways also gets a little to the side.
    let stays = if turned(x, y) { 0.25 * a.bounds.size().max_comp() } else { little };
    Some(if way.len() > stays { What::Moves { from, to: from + way } } else { What::Turns })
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

    fn events(src: &str) -> Vec<Event> {
        on_stage(src, |s| s.events().unwrap())
    }

    fn of<'g>(g: &'g Glimpse, name: &str) -> &'g Sight {
        g.sights.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("{name} in {:?}", g.sights))
    }

    #[test]
    fn what_falls_can_be_seen_on_its_way_and_where_it_lies_in_the_end() {
        let src = "table oak\n  fruit = drop 3 ball 2 on table from 20 after .5 over 1\nshot 3s\n  camera 50mm still on 0,78,0 from 0,100,80";
        on_stage(src, |stage| {
            let all = stage.events().unwrap();
            let [Event { name, kind, what: What::Falls { dropped: true, lands, still, on }, from, until, .. }] = &all[..] else { panic!("{all:?}") };
            assert_eq!((name.as_str(), kind.as_str(), *from), ("fruit", "ball", 0.5));
            // 20 cm take a fifth of a second.
            assert!((0.66..0.74).contains(lands) && (1.2..2.95).contains(until) && *still, "{all:?}");
            assert!(on.len() == 1 && on[0].count == 3 && on[0].on.as_deref() == Some("table"), "{on:?}");
            assert!(stage.glimpse(0.4).unwrap().sights.iter().all(|s| s.name != "fruit"));
            let (falls, lies) = (stage.glimpse(lands - 0.02).unwrap(), stage.glimpse(3.0).unwrap());
            let (falls, lies) = (of(&falls, "fruit"), of(&lies, "fruit"));
            assert_eq!((falls.count, lies.count), (1, 3));
            // At 2 m/s it is 4 cm up, or 7 if it lands just after a tick.
            assert!((77.0..83.5).contains(&falls.at.y) && (lies.at.y - 76.0).abs() < 0.2, "{falls:?} {lies:?}");
        });
    }

    #[test]
    fn heaps_are_told_by_what_they_lie_on() {
        let all = events("a = box 12,4,12\ndrop 9 ball 1 on a from 10 radius 9\nshot 5s");
        let [Event { what: What::Falls { on, .. }, .. }] = &all[..] else { panic!("{all:?}") };
        assert_eq!(on.iter().map(|r| r.count).sum::<usize>(), 9);
        assert!(on.iter().all(|r| [Some("a"), None].contains(&r.on.as_deref())), "{on:?}");
    }

    #[test]
    fn many_of_a_kind_fall_as_one_and_others_that_stand_loose_do_not() {
        let src = "a = box 60,4,20\nfor i 5\n  ball 1 loose at i*6-12,12,0\nbox 3 loose at 5,0 on a\nshot 3s 35mm on a";
        on_stage(src, |stage| {
            let all = stage.events().unwrap();
            let [Event { name, what: What::Falls { dropped: false, lands, on, .. }, .. }] = &all[..] else { panic!("{all:?}") };
            assert_eq!((name.as_str(), on.iter().map(|r| r.count).sum::<usize>()), ("ball x5", 5));
            assert!((0.1..0.2).contains(lands), "{lands}");
            assert!(of(&stage.glimpse(3.0).unwrap(), "ball x5").shows());
        });
    }

    #[test]
    fn a_heap_has_its_name_before_all_of_it_is_there() {
        let src = "a = box 60,4,20\nfor i 5\n  drop ball 1 from i*6-12,9,0 after i*.5\nshot 4s 35mm on a";
        on_stage(src, |stage| {
            let all = stage.events().unwrap();
            let [Event { name, .. }] = &all[..] else { panic!("{all:?}") };
            assert_eq!(name, "drop of ball x5");
            let count = [0.1, 1.1, 4.0].map(|t| of(&stage.glimpse(t).unwrap(), name).count);
            assert_eq!(count, [1, 3, 5]);
        });
    }

    #[test]
    fn a_tower_that_is_pushed_lands_when_it_is_down() {
        let all = events("a = box 60,4,60\nt = stack 4 box 5 loose push 60,0,0 on a\nshot 3s 35mm on a");
        let [Event { name, what: What::Falls { lands, on, .. }, until, .. }] = &all[..] else { panic!("{all:?}") };
        assert!(name == "t" && (0.05..0.5).contains(lands) && lands < until, "{all:?}");
        assert_eq!(on.iter().map(|r| r.count).sum::<usize>(), 4);
    }

    #[test]
    fn dominoes_that_lean_on_others_have_fallen_too() {
        let all = events("a = box 60,4,60\nfor i 6\n  box .8,4.8,2.4 loose push 40*(i==0),0,0 at i*2.6-8,0 on a\nshot 3s 35mm on a");
        let [Event { name, what: What::Falls { on, .. }, .. }] = &all[..] else { panic!("{all:?}") };
        assert_eq!((name.as_str(), on.iter().map(|r| r.count).sum::<usize>()), ("box x6", 6), "{on:?}");
    }

    #[test]
    fn what_is_dropped_in_a_group_falls_once_and_not_onto_itself() {
        let all = events("table oak\n  g = group\n    mug\n    drop lemon from 14,10,0\nshot 3s 35mm on table");
        let [Event { name, what: What::Falls { on, .. }, .. }] = &all[..] else { panic!("{all:?}") };
        assert_eq!((name.as_str(), on[0].on.as_deref()), ("drop of lemon", Some("table")));
    }

    #[test]
    fn what_slides_does_not_fall() {
        let all = events("a = box 60,4,20\nb = box 3 loose push 30,0,0 at -10,0 on a\nshot 2s 35mm on a");
        let [Event { name, what: What::Moves { from, to }, until, .. }] = &all[..] else { panic!("{all:?}") };
        assert!(name == "b" && (0.5..12.0).contains(&(to.x - from.x)) && *until < 1.9, "{all:?}");
    }

    #[test]
    fn what_is_poured_comes_down_on_something() {
        let pour = |src: &str| {
            let all = events(src);
            let [Event { kind, what: What::Pours { onto }, from, until, .. }] = &all[..] else { return None };
            Some((kind.clone(), onto.clone().unwrap_or_default(), *from, *until))
        };
        let told = |kind: &str, onto: &str, from: f32, until: f32| Some((kind.into(), onto.into(), from, until));
        assert_eq!(pour("table oak\n  mug\n  pour coffee into mug after .5\nshot 2s 50mm on mug"), told("coffee", "mug", 0.5, 2.0));
        assert_eq!(pour("m = mug\npour coffee in m from bottle\nshot 3s"), told("coffee", "m", 0.0, 3.0));
        assert_eq!(pour("m = mug with coffee 60%\npour coffee in m after -1 for 6\nshot 3s"), told("coffee", "m", -1.0, 3.0));
        assert_eq!(pour("a = box 20,3,20\npour honey on a after 1 for 2\nshot 4s"), told("honey", "a", 1.0, 3.0));
        // It was over before.
        assert_eq!(pour("a = box 20,3,20\npour honey on a after -3 for 2\nshot 3s"), None);
    }

    #[test]
    fn what_moves_or_turns_is_told_from_what_stands() {
        let src = "box 4 at 0,0\na = ball 3 at -20+t*10,0\nb = box 3 at 12,0 turn t*20\nshot 2s 35mm still on box";
        let all = events(src);
        let [Event { name: a, what: What::Moves { from, to }, .. }, Event { name: b, what: What::Turns, .. }] = &all[..] else { panic!("{all:?}") };
        assert_eq!((a.as_str(), b.as_str()), ("a", "b"));
        assert!((*from - v3(-20.0, 0.0, 0.0)).len() < 0.01 && (*to - v3(0.0, 0.0, 0.0)).len() < 0.01, "{from:?} {to:?}");
        // A mug turns about its axis, whatever its handle does, and what rolls
        // gets on.
        let what = |thing: &str| events(&format!("{thing}\nshot 1s 35mm still on 0,5,0"))[0].what.clone();
        assert_eq!(what("mug turn t*70"), What::Turns);
        assert_eq!(what("box 4,9,4 tilt t*20"), What::Turns);
        assert_eq!(what("box 4 scale 1+t"), What::Stirs);
        let What::Moves { from, to } = what("ball 3 tilt t*180 at t*9,0") else { panic!("it does not move") };
        assert!((to - from - v3(9.0, 0.0, 0.0)).len() < 0.1, "{from:?} {to:?}");
    }

    #[test]
    fn a_group_that_moves_takes_its_parts_along() {
        let told = |src: &str| events(src).into_iter().map(|e| (e.name, e.what)).collect::<Vec<_>>();
        let whole = told("g = group at t*5,0\n  box 4\n  ball 2 at 8,0\nshot 2s 35mm still on 0,0,0");
        assert_eq!(whole[..2], [("box".into(), What::Follows), ("ball".into(), What::Follows)]);
        assert!(whole.len() == 3 && whole[2].0 == "g" && matches!(whole[2].1, What::Moves { .. }), "{whole:?}");
        let part = told("g = group\n  box 4\n  ball 2 at 8+t*5,0\nshot 2s 35mm still on 0,0,0");
        assert!(part.len() == 1 && part[0].0 == "ball" && matches!(part[0].1, What::Moves { .. }), "{part:?}");
    }

    #[test]
    fn steam_is_told_once_however_many_mouths_it_has() {
        let all = events("table oak\n  mug with coffee\n    steam\n  drape linen on mug at 90,0\nshot 2s 50mm on mug");
        assert_eq!(all.iter().map(|e| (e.name.as_str(), &e.what)).collect::<Vec<_>>(), [("steam", &What::Rises)]);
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
