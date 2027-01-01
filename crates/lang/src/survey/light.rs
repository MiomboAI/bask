//! What lights a shot, in words: sun or moon and whether they get to the
//! subject, the sky or the window it comes in at, and the lamps.

use super::Picture;
use crate::air::clouds;
use crate::group::Solid;
use crate::scenery::Surroundings;
use crate::stage::side;
use em_base::{v3, Fx8, Mx8, V3x8, LANES, V3};
use em_geo::{Hit, Rays};
use em_scene::{Env, Sky};

/// Directions in which one looks for a window.
const WAYS: usize = 400;
/// Where the open sky takes up less than this share of what is around there is
/// no window, and where it takes up more than that it is not one.
const WINDOW: (f32, f32) = (0.002, 0.3);
/// Panes and leaves that light passes on its way before one gives up.
const PANES: usize = 64;

pub struct Lighting {
    pub sun: Option<Sun>,
    /// The clouds, in a word.
    pub sky: Option<&'static str>,
    /// The place around the film's own things; none out of doors.
    pub place: Option<Room>,
    /// What the film sets up, and things of its own that shine.
    pub lamps: Vec<Lamp>,
}

/// Sun or moon.
pub struct Sun {
    pub moon: bool,
    /// Degrees above the horizon, and the side it comes from.
    pub up: f32,
    pub from: &'static str,
    /// Does it get to what the shot is about?
    pub shines: bool,
}

pub struct Room {
    pub name: String,
    /// It has lamps of its own.
    pub lamps: bool,
    /// The side on which daylight comes in.
    pub window: Option<&'static str>,
    /// Its furniture has no room for the film's own things, which are on the floor.
    pub narrow: bool,
}

pub struct Lamp {
    pub name: String,
    /// Where a `light` stands, as seen from the subject.
    pub from: Option<&'static str>,
}

/// `about` are points of what the shot is about, asked for only when a sky shines.
pub(crate) fn lighting(view: &Picture, place: Option<&Surroundings>, about: impl FnOnce() -> Vec<V3>, lamps: Vec<Lamp>) -> Lighting {
    let outside = match &view.scene.env {
        Env::Backdrop(b) => &b.scene.env,
        env => env,
    };
    let sky = match outside {
        Env::Sky(s) => Some(s),
        _ => None,
    };
    let points = sky.map(|_| about());
    let about = points.as_deref().unwrap_or(&[]);
    let walls = place.map(|p| &*p.walls);
    let over = about.iter().copied().max_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or(V3::ZERO) + V3::Y;
    let room = |p: &Surroundings| Room { name: p.name.clone(), lamps: p.lamps, window: sky.and_then(|_| window(&p.walls, over)), narrow: p.narrow };
    Lighting {
        sun: sky.and_then(|s| sun(s, view, walls, about)),
        sky: sky.map(clouds),
        place: place.map(room),
        lamps,
    }
}

/// None behind an even deck of cloud.
fn sun(s: &Sky, view: &Picture, walls: Option<&Solid>, about: &[V3]) -> Option<Sun> {
    let near = |p: V3| is_free(p, s.sun, |o| view.met(o, s.sun).map(|(t, m)| (t, m.lets_light_by())));
    let far = |p: V3| walls.is_none_or(|w| sees_out(w, p, s.sun));
    // A hair off its surface, which would else be in its own way.
    let lit = about.iter().map(|p| *p + s.sun * 0.05).filter(|p| near(*p) && far(*p)).count();
    (s.overcast < 0.9).then(|| Sun {
        moon: s.moon,
        up: s.sun.y.asin().to_degrees(),
        from: side(s.sun),
        // About half of a thing looks towards the light; land lies open to it.
        shines: s.sun.y > 0.0 && (about.is_empty() || lit * 8 > about.len()),
    })
}

/// The side on which one sees out of a room from `eye`.
fn window(walls: &Solid, eye: V3) -> Option<&'static str> {
    let ways: Vec<V3> = (0..WAYS)
        .map(|k| {
            // Spread evenly over all but the lowest directions.
            let (y, a) = (0.95 - 1.25 * (k as f32 + 0.5) / WAYS as f32, k as f32 * 2.399_963);
            let r = (1.0 - y * y).sqrt();
            v3(r * a.cos(), y, r * a.sin())
        })
        .collect();
    let pass: Vec<bool> = walls.group.solids().map(|(p, _)| p.mats.iter().all(|m| m.mat.lets_light_by())).collect();
    let mut open = vec![];
    for chunk in ways.chunks(LANES) {
        let d = V3x8::from_lanes(|l| chunk[l.min(chunk.len() - 1)]);
        let mut o = [eye; LANES];
        let mut active = Mx8::first(chunk.len());
        for _ in 0..PANES {
            if !active.any() {
                break;
            }
            let rays = Rays { o: V3x8::from_lanes(|l| o[l]), d, tmin: Fx8::zero(), tmax: Fx8::splat(f32::INFINITY) }.only(active);
            let hits = walls.hits_together(rays);
            let mut more = 0u32;
            for l in active.each() {
                let h = hits[l];
                if h.item == Hit::NONE {
                    open.push(chunk[l]);
                } else if pass.get(h.item as usize).copied().unwrap_or(false) {
                    o[l] = o[l] + chunk[l] * (h.t + 1e-2);
                    more |= 1 << l;
                }
            }
            active = Mx8::from_bits(more);
        }
    }
    let share = open.len() as f32 / WAYS as f32;
    (WINDOW.0..WINDOW.1).contains(&share).then(|| side(open.iter().fold(V3::ZERO, |s, d| s + *d)))
}

fn sees_out(walls: &Solid, o: V3, d: V3) -> bool {
    is_free(o, d, |o| walls.met(o, d).map(|(t, p)| (t, p.mats.iter().all(|m| m.mat.lets_light_by()))))
}

/// Is there nothing but panes on the way from `o` along `d`? `first` tells how
/// far it is to the first thing from a point on that way, and whether that is
/// one.
fn is_free(o: V3, d: V3, first: impl Fn(V3) -> Option<(f32, bool)>) -> bool {
    let mut at = o;
    for _ in 0..PANES {
        match first(at) {
            None => return true,
            Some((t, true)) => at = at + d * (t + 1e-2),
            Some((_, false)) => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};

    fn lighting(src: &str) -> super::Lighting {
        let film = Film::compile(src).unwrap();
        film.stage(0, Cache::default()).unwrap().survey().unwrap().lighting
    }

    #[test]
    fn the_sun_out_of_doors_is_told_with_height_and_side() {
        let l = lighting("ball 5\nsheet 900,900\nsun 9 back left\nsky clear");
        let sun = l.sun.unwrap();
        assert!((sun.up - 9.0).abs() < 0.1 && sun.from == "back left" && sun.shines && !sun.moon);
        assert!(l.sky == Some("clear") && l.place.is_none() && l.lamps.is_empty());
        // Behind a wall there is none.
        let l = lighting("ball 5\nbox 300,300,5 at 0,0,-60\nsun 9 back\nmug at 30,0\ncamera on ball");
        assert!(!l.sun.unwrap().shines);
        assert!(lighting("ball 5\nsky overcast").sun.is_none());
        // On land without a thing on it, nothing is in its way.
        assert!(lighting("ground grass hills\nsun 20\nshot 2s").sun.unwrap().shines);
    }

    #[test]
    fn a_room_tells_its_window_and_what_does_not_come_in_there() {
        let l = lighting("ball 5");
        let room = l.place.unwrap();
        assert!(room.name == "room" && room.window == Some("left"), "{} {:?}", room.name, room.window);
        assert!(!l.sun.unwrap().shines);
        let l = lighting("kitchen\nsun 20 right\nball 5");
        assert!(l.place.unwrap().window == Some("left") && !l.sun.unwrap().shines);
    }

    #[test]
    fn lamps_are_named_and_those_set_up_have_a_side() {
        let l = lighting("ball 5\nvoid\ncandle at 20,0\nlight left high\nlight candles back");
        let told: Vec<_> = l.lamps.iter().map(|l| (l.name.as_str(), l.from)).collect();
        assert_eq!(told, [("softlight", Some("left")), ("candles", Some("back")), ("candle", None)]);
    }
}
