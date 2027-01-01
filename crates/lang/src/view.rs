//! The camera statement: framing in a photographer's words, solved to a lens
//! position that shows the subject that way.

use crate::args::Cursor;
use crate::ast::{Arg, Cmd, Expr, Span, Unit};
use crate::build::{Builder, Named, Names, TABLE};
use crate::compose::{self, Mass};
use crate::error::{err, Error, Result};
use crate::meant::{no_such, unknown};
use crate::motion::{pushed, travel, unrest};
use crate::outlines;
use crate::sizes::{self, told, Measure};
use crate::value::{Val, S};
use crate::vista::Pose;
use em_base::{hash, v3, Aabb, Xf, V3};
use em_scene::{Camera, Cue};

/// What the camera statement asks for. What it does not say is left to the
/// operator, who decides it once the subject is there (`Hold`).
#[derive(Clone)]
pub struct View {
    focal: Option<f32>,
    fstop: Option<f32>,
    subject: Vec<String>,
    /// Share of the frame height (or width) the subject takes up.
    fill: f32,
    /// Degrees above the horizon and around to the right.
    up: Option<Angle>,
    around: Option<Angle>,
    roll: f32,
    /// Where the camera stands, if that is given, and where it goes from there.
    from: Option<V3>,
    way: Option<V3>,
    /// What it looks at, given as a point.
    at: Option<V3>,
    /// Picture offset in frame widths and heights.
    shift: Option<(f32, f32)>,
    moves: Vec<Move>,
    shake: f32,
    /// How much taller than wide the lens draws its blur.
    squeeze: f32,
    /// Its number, if it is not an ordinary one.
    lens: u32,
    follow: bool,
    focus: Vec<Focus>,
    /// Interval of a focus pull, seconds.
    pull: (f32, f32),
}

/// Where the camera stands, as a word, which leaves room for judgement, or as
/// an exact number.
#[derive(Copy, Clone)]
struct Angle {
    degrees: f32,
    exact: bool,
}

impl Angle {
    fn about(degrees: f32) -> Option<Angle> {
        Some(Angle { degrees, exact: false })
    }

    fn exactly(degrees: f32) -> Option<Angle> {
        Some(Angle { degrees, exact: true })
    }
}

#[derive(Clone)]
enum Focus {
    On(String),
    At(V3),
    /// So many cm from the lens.
    Far(f32),
}

#[derive(Clone)]
struct Move {
    way: &'static str,
    /// Degrees for a turn, else a share of the distance, the frame or the
    /// focal length; `long` makes it centimetres, or a lens to zoom to.
    by: f32,
    long: bool,
}

/// Share of the picture's height, or of its width if that is reached first.
const FRAMING: &[(&str, f32)] = &[("macro", 1.5), ("close", 0.82), ("medium", 0.5), ("wide", 0.26), ("far", 0.11)];
const HEIGHT: &[(&str, f32)] = &[("top", 84.0), ("high", 42.0), ("eye", 16.0), ("level", 4.0), ("low", -3.0)];
const SIDE: &[(&str, f32)] =
    &[("front", 0.0), ("left", -38.0), ("right", 38.0), ("side", 80.0), ("back", 180.0)];
/// Camera moves and how far they go when no amount is given.
const MOVES: &[(&str, f32)] = &[
    ("push", 0.15),
    ("pull", 0.15),
    ("orbit", 14.0),
    ("truck", 0.12),
    ("rise", 0.12),
    ("sink", 0.12),
    ("pan", 6.0),
    ("tip", 4.0),
    ("zoom", 0.15),
];
/// Moves measured as angles.
const TURNS: &[&str] = &["orbit", "pan", "tip"];
/// Moves that have a direction, the word for it, and its sign.
const WAYS: &[(&str, &str, f32)] = &[
    ("orbit", "left", -1.0),
    ("orbit", "right", 1.0),
    ("truck", "left", -1.0),
    ("truck", "right", 1.0),
    ("pan", "left", -1.0),
    ("pan", "right", 1.0),
    ("tip", "up", 1.0),
    ("tip", "down", -1.0),
    ("zoom", "in", 1.0),
    ("zoom", "out", -1.0),
];
const OTHER: &[&str] =
    &["on", "from", "to", "up", "around", "roll", "fill", "shift", "handheld", "still", "anamorphic", "lens", "follow", "focus", "rack"];
/// Lenses that differ from the ordinary one are numbered up to this.
const LENSES: f32 = 99.0;

/// All that can be said of the camera in words.
pub(crate) fn words() -> impl Iterator<Item = &'static str> {
    [FRAMING, HEIGHT, SIDE, MOVES].into_iter().flatten().map(|e| e.0).chain(OTHER.iter().copied())
}

fn table(t: &[(&'static str, f32)], w: &str) -> Option<(&'static str, f32)> {
    t.iter().copied().find(|e| e.0 == w)
}

impl Builder<'_> {
    pub(crate) fn view(&mut self, c: &Cmd, names: &Names) -> Result<View> {
        let mut v = View {
            focal: None,
            fstop: None,
            subject: vec![],
            fill: 0.5,
            up: None,
            around: None,
            roll: 0.0,
            from: None,
            way: None,
            at: None,
            shift: None,
            moves: vec![],
            // A camera on a tripod that is not quite still.
            shake: 0.3,
            squeeze: 1.0,
            lens: 0,
            follow: false,
            focus: vec![],
            pull: (0.0, 0.0),
        };
        let mut args = Cursor::new(&c.args);
        // The first word that says where the camera stands relative to its
        // subject.
        let mut stance: Option<(&str, Span)> = None;
        while let Some(Arg { e, span }) = args.next() {
            let at = *span;
            let Expr::Name(w) = e else {
                let x = self.env.value(e, at)?;
                match (x.unit(), x.num()) {
                    (Unit::Length, Some(cm)) => LENS.take(&mut v.focal, cm * 10.0),
                    (Unit::FStop, Some(f)) => STOP.take(&mut v.fstop, f),
                    _ => Err("camera takes a lens like 50mm and a stop like f2.8 here".into()),
                }
                .map_err(|msg| Error::new(at, msg))?;
                continue;
            };
            if [FRAMING, HEIGHT, SIDE].iter().any(|t| table(t, w).is_some()) || ["up", "around", "fill"].contains(&w.as_str()) {
                stance = stance.or(Some((w, at)));
            }
            if let Some((_, f)) = table(FRAMING, w) {
                v.fill = f;
            } else if let Some((_, h)) = table(HEIGHT, w) {
                v.up = Angle::about(h);
            } else if let Some((_, s)) = table(SIDE, w) {
                // "back left" is behind and to the left.
                v.around = Angle::about(match (v.around.map_or(0.0, |a| a.degrees), s == 180.0) {
                    (0.0, _) => s,
                    (a, true) => 180.0 - a,
                    (a, _) => a - s,
                });
            } else if let Some((m, usual)) = table(MOVES, w) {
                v.moves.push(self.movement(m, usual, &mut args, at)?);
            } else {
                self.view_setting(w, at, &mut args, names, &mut v)?;
            }
        }
        if let (10.., None, Some(Arg { span, .. })) = (v.lens, v.focal, c.args.iter().find(|a| matches!(&a.e, Expr::Name(w) if w == "lens"))) {
            return err(*span, format!("lens {0}: is that its length? Say {0}mm, or lens {0} 50mm for the make with this number", v.lens));
        }
        match (stance, v.from) {
            (Some((w, at)), Some(_)) => return err(at, format!("from x,y,z says where the camera stands; leave out '{w}'")),
            // `from A to B on C` travels, `from A to B` looks at B.
            (_, Some(_)) if v.at.is_some() || !v.subject.is_empty() => {}
            (_, _) => v.at = v.at.or(v.way.take()),
        }
        Ok(v)
    }

    /// `push`, `push 20%`, `push 40cm`, `truck left 10`, `pan 8 right`.
    fn movement(&mut self, way: &'static str, usual: f32, args: &mut Cursor, at: Span) -> Result<Move> {
        let side = |args: &mut Cursor| args.word(|w| WAYS.iter().find(|k| k.0 == way && k.1 == w).map(|k| k.2));
        let before = side(args);
        let given = matches!(args.peek(), Some(Expr::Num(..) | Expr::Neg(_) | Expr::Bin(..) | Expr::Call(..)));
        let v = if given { args.value(self, way, at)? } else { Val::Num(S::K(usual), Unit::Percent) };
        let sign = before.or_else(|| side(args)).unwrap_or(1.0);
        let Some(by) = v.num() else { return err(at, format!("{way} takes an amount: {way} 20%")) };
        let long = v.unit() == Unit::Length;
        if long && TURNS.contains(&way) {
            return err(at, format!("{way} takes an angle in degrees"));
        }
        if TURNS.contains(&way) && by.abs() > MOST_TURNED {
            return err(at, format!("{way} {by}: that is {:.0} times around in one shot; {MOST_TURNED} degrees are the most", (by / 360.0).abs()));
        }
        // `push 20` and `push 20%` mean the same.
        let bare = !long && !TURNS.contains(&way) && by.abs() > 1.0;
        let by = sign * if bare { by * 0.01 } else { by };
        let refuse = |why: &str| err(at, format!("{way} by {}%: {why}", told(by.abs() * 100.0)));
        match way {
            "zoom" if long => LENS.take(&mut None, by * 10.0).map_err(|msg| Error::new(at, msg))?,
            _ if long => sizes::check(way, &[by], Measure::Place, None, at, false)?,
            "push" if by >= 1.0 => return refuse("that is all the way to what the camera looks at; push 50% goes half of it"),
            "zoom" if by <= -1.0 => return refuse("that leaves nothing of the lens; zoom out 50% shows twice as much"),
            w if !TURNS.contains(&w) && by.abs() > MOST_MOVED => return refuse(&format!("{:.0}% are the most", MOST_MOVED * 100.0)),
            _ => {}
        }
        Ok(Move { way, by, long })
    }

    /// The numbers behind `from`, `to`, `on` and `focus` are places.
    fn places(&mut self, w: &str, args: &mut Cursor, at: Span) -> Result<Vec<f32>> {
        let n = args.numbers(self, w, at)?;
        sizes::check(w, &n, Measure::Place, None, at, false)?;
        Ok(n)
    }

    fn view_setting(&mut self, w: &str, at: Span, args: &mut Cursor, names: &Names, v: &mut View) -> Result<()> {
        match w {
            "on" => {
                while let Some(n) = args.peek().and_then(spoken) {
                    if !names.contains_key(&n) {
                        if v.subject.is_empty() {
                            return err(at, no_such("object", &n, names.keys()));
                        }
                        break;
                    }
                    v.subject.push(n);
                    args.next();
                }
                if v.subject.is_empty() {
                    v.at = Some(point(&self.places(w, args, at)?));
                }
            }
            "from" => v.from = Some(point(&self.places(w, args, at)?)),
            "to" => v.way = Some(point(&self.places(w, args, at)?)),
            "up" => v.up = Angle::exactly(args.number(self, w, at)?),
            "around" => v.around = Angle::exactly(args.number(self, w, at)?),
            "roll" => v.roll = args.number(self, w, at)?,
            "fill" => {
                let n = args.number(self, w, at)?;
                v.fill = if n > 4.0 { n * 0.01 } else { n };
                if !(0.0..=MOST_FILLED).contains(&v.fill) || v.fill == 0.0 {
                    return err(at, format!("fill {:.0}%: 100% is as high or wide as the picture, {:.0}% the most; for a part of it say on a.b or from x,y,z", v.fill * 100.0, MOST_FILLED * 100.0));
                }
            }
            "shift" => {
                let n = args.numbers(self, w, at)?;
                v.shift = Some((n[0], n.get(1).copied().unwrap_or(0.0)));
            }
            "handheld" => v.shake = 1.0,
            "still" => v.shake = 0.0,
            "anamorphic" => v.squeeze = 1.8,
            // `85mm lens` and `lens 85mm` say how long it is, `lens 7` which one.
            "lens" => {
                if let Some(Expr::Num(n, Unit::None)) = args.peek() {
                    if n.fract() != 0.0 || !(1.0..=LENSES).contains(n) {
                        return err(at, format!("lens {n}: its length is written 50mm, and lens 1 to {LENSES} are of different makes"));
                    }
                    v.lens = *n as u32;
                    args.next();
                }
            }
            "follow" => v.follow = true,
            "focus" | "rack" => {
                for _ in 0..if w == "rack" { 2 } else { 1 } {
                    v.focus.push(match args.peek().and_then(spoken) {
                        Some(n) if names.contains_key(&n) => {
                            args.next();
                            Focus::On(n)
                        }
                        Some(n) => return err(at, no_such("object", &n, names.keys())),
                        _ => match self.places(w, args, at)?[..] {
                            [far] => Focus::Far(far),
                            [x, y, z] => Focus::At(v3(x, y, z)),
                            _ => return err(at, format!("{w} takes a thing, a point x,y,z or a distance in cm")),
                        },
                    });
                }
                let d = self.env.clock.dur;
                v.pull = (d * 0.35, d * 0.65);
                if let Some(Expr::Range(a, b)) = args.peek() {
                    args.next();
                    let (a, b) = (self.env.value(a, at)?.num(), self.env.value(b, at)?.num());
                    v.pull = (a.unwrap_or(0.0), b.unwrap_or(d));
                }
            }
            _ => {
                return err(at, unknown("camera", w, words(), names.keys()));
            }
        }
        Ok(())
    }
}

/// What a shot has one of: how it is called and written, and between which
/// values there are any.
struct One {
    name: &'static str,
    two: &'static str,
    told: fn(f32) -> String,
    least: f32,
    most: f32,
}
const LENS: One = One { name: "lens", two: "two lenses", told: |v| format!("{}mm", (v * 100.0).round() / 100.0), least: 3.0, most: 3000.0 };
const STOP: One = One { name: "stop", two: "two stops", told: |v| format!("f{v}"), least: 0.7, most: 128.0 };

impl One {
    fn take(&self, is: &mut Option<f32>, v: f32) -> std::result::Result<(), String> {
        let told = self.told;
        if let Some(other) = is {
            return Err(format!("{} for one shot: {} and {}", self.two, told(*other), told(v)));
        }
        if !(self.least * 0.999..=self.most * 1.001).contains(&v) {
            return Err(format!("there is no {} like {}: they go from {} to {}", self.name, told(v), told(self.least), told(self.most)));
        }
        *is = Some(v);
        Ok(())
    }
}

/// The most a camera turns in one shot, degrees.
const MOST_TURNED: f32 = 1080.0;
/// The farthest it goes: so many times as far as it is away, or as the picture
/// is wide.
const MOST_MOVED: f32 = 100.0;
/// The largest share of the picture that a subject is asked to fill. Closer up
/// the lens would be inside of it.
const MOST_FILLED: f32 = 2.5;

/// How high the eye of somebody is who stands there, crouches, or has climbed up.
const STANDING: f32 = 170.0;
const LOW: f32 = 40.0;
const HIGH: f32 = 1000.0;

impl View {
    /// Where nothing is there but the open country, somebody stands on it and looks out
    /// to the horizon, and not at the ground before their feet: it takes no coordinates
    /// to show a lake.
    fn outward(mut self, names: &Names) -> View {
        let up = self.up.map_or(0.0, |a| a.degrees);
        if self.from.is_some() || self.at.is_some() || !self.subject.is_empty() || up > 60.0 {
            return self;
        }
        let back = direction(0.0, self.around.map_or(0.0, |a| a.degrees));
        let mut eye = back * 300.0;
        let ground = names.values().filter_map(|n| n.solid.group.ground(eye.x, eye.z)).reduce(f32::max);
        let (over, down) = match up {
            ..0.0 => (LOW, 0.0),
            ..30.0 => (STANDING, 0.0),
            _ => (HIGH, 100.0),
        };
        eye.y = ground.unwrap_or(0.0) + over;
        self.from = Some(eye);
        self.at = Some(eye - back * 1300.0 - V3::Y * down);
        self.focal.get_or_insert(35.0);
        self.fstop.get_or_insert(8.0);
        self
    }
}

/// The object or the part of one an argument speaks of: `mug`, `mug.handle`.
pub(crate) fn spoken(e: &Expr) -> Option<String> {
    match e {
        Expr::Name(n) => Some(n.clone()),
        Expr::Member(of, part) => Some(format!("{}.{part}", spoken(of)?)),
        _ => None,
    }
}

/// A point from up to three coordinates.
fn point(n: &[f32]) -> V3 {
    let g = |i: usize| n.get(i).copied().unwrap_or(0.0);
    v3(g(0), g(1), g(2))
}

/// What a camera is set up among.
pub struct Site<'a> {
    pub names: &'a Names,
    /// Extent of everything the film brings.
    pub things: Aabb,
    /// The space between the walls of the set.
    pub room: Aabb,
}

/// How the camera is held: as the statement says, and where it says nothing as
/// the operator judges. That is decided when the shot begins.
#[derive(Copy, Clone)]
struct Hold {
    focal: f32,
    fstop: f32,
    up: f32,
    around: f32,
    shift: (f32, f32),
}

/// Lens position solved for the start of the shot, moved from there on.
#[derive(Clone)]
pub struct Rig {
    view: View,
    hold: Hold,
    room: Aabb,
    aspect: f32,
    dur: f32,
    aim: V3,
    distance: f32,
    /// The distance the framing asks for, if the room is too small for it.
    wanted: Option<f32>,
    /// Direction from the subject in which the framing was solved.
    front: V3,
    /// Depth of each focus target from the lens, relative to the aim point.
    focus: Vec<f32>,
    /// What is left to chance, the hand and the side taken: it hangs on what
    /// is filmed, so that other shots in the film change nothing here.
    seed: u32,
}

/// `points` as seen looking at `aim` from `dist` away in the direction `back`:
/// least and greatest tangent to the side and upwards.
fn extent(points: &[V3], aim: V3, back: V3, dist: f32) -> [(f32, f32); 2] {
    let m = Xf::look_at(aim + back, aim, V3::Y);
    [m.x, m.y].map(|axis| {
        points.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| {
            let d = *p - aim;
            let v = d.dot(axis) / (dist - d.dot(m.z)).max(1e-3);
            (lo.min(v), hi.max(v))
        })
    })
}

/// Distance at which `points` take up the share `fill` of the picture, whose
/// half width and height are given as tangents.
fn fitting(points: &[V3], aim: V3, back: V3, tan: (f32, f32), fill: f32) -> f32 {
    let share = |dist: f32| {
        let [x, y] = extent(points, aim, back, dist);
        ((x.1 - x.0) / (2.0 * tan.0)).max((y.1 - y.0) / (2.0 * tan.1))
    };
    // The lens stays outside of what it films.
    let deep = points.iter().map(|p| (*p - aim).dot(back)).fold(0.0, f32::max);
    let (mut near, mut far) = (deep * 1.25 + 1.0, deep * 1.25 + 1.0);
    while share(far) > fill && far < 1e8 {
        near = far;
        far *= 2.0;
    }
    for _ in 0..24 {
        let mid = (near + far) * 0.5;
        if share(mid) > fill { near = mid } else { far = mid }
    }
    far
}

/// Point to look at so that the picture of `points` is in the middle.
fn centred(points: &[V3], aim: V3, back: V3, dist: f32) -> V3 {
    let m = Xf::look_at(aim + back, aim, V3::Y);
    let [x, y] = extent(points, aim, back, dist);
    aim + m.x * ((x.0 + x.1) * 0.5 * dist) + m.y * ((y.0 + y.1) * 0.5 * dist)
}

/// Side of `room` through which a look from `o` along `d` gets in, by axis;
/// none if it starts inside, and an axis there is not if it misses the room.
fn entrance(room: &Aabb, o: V3, d: V3) -> Option<usize> {
    let ways: [(f32, f32); 3] = std::array::from_fn(|k| {
        let (a, b) = ((room.lo[k] - o[k]) / d[k], (room.hi[k] - o[k]) / d[k]);
        (a.min(b), a.max(b))
    });
    let last = (0..3).max_by(|&i, &j| ways[i].0.total_cmp(&ways[j].0))?;
    let (near, far) = (ways[last].0, ways.iter().map(|w| w.1).fold(f32::INFINITY, f32::min));
    if near > far || far < 0.0 { Some(3) } else { (near > 0.0).then_some(last) }
}

fn direction(up: f32, around: f32) -> V3 {
    let (u, a) = (up.to_radians(), around.to_radians());
    v3(a.sin() * u.cos(), u.sin(), a.cos() * u.cos())
}

/// Unrest of a camera held by hand, as an angle in radians through a 50 mm
/// lens and as a distance in cm when the subject is far away.
const HAND_ANGLE: f32 = 0.0034;
const HAND_WAY: f32 = 0.9;
/// How much a lens magnifies as it focuses closer, relative to an ideal one.
const BREATHING: f32 = 0.25;

/// What the camera is aimed at: its extent, and points enough to tell how large
/// it appears from any side.
struct Target {
    size: Aabb,
    outline: Vec<V3>,
}

impl Target {
    /// The subject, or without one everything there is.
    fn of(view: &View, site: &Site) -> Target {
        let names = site.names;
        let b = view.subject.iter().fold(Aabb::EMPTY, |b, s| b.union(&names[s].bounds()));
        let b = if b.is_empty() { site.things } else { b };
        let size = if b.is_empty() { Aabb::new(V3::splat(-10.0), V3::splat(10.0)) } else { b };
        let mut outline: Vec<V3> = view.subject.iter().flat_map(|s| names[s].whole.outline()).copied().collect();
        if outline.is_empty() {
            let side = |k: usize, a: usize| if k >> a & 1 == 0 { size.lo[a] } else { size.hi[a] };
            outline.extend((0..8).map(|k| V3::new(side(k, 0), side(k, 1), side(k, 2))));
        }
        Target { size, outline }
    }

    /// Other things beside it: neither what it stands on nor what is in it.
    fn rest<'a>(&'a self, names: &'a Names) -> impl Iterator<Item = &'a Named> {
        let (b, high) = (self.size, self.size.size().y);
        let covers = |a: &Aabb, p: V3| (a.lo.x..=a.hi.x).contains(&p.x) && (a.lo.z..=a.hi.z).contains(&p.z);
        names.values().filter(move |n| {
            let o = n.bounds();
            let apart = !covers(&o, b.center()) && !covers(&b, o.center());
            apart && !n.solid.group.set && !n.blends && !o.is_empty() && o.hi.y > b.lo.y + 0.3 + 0.02 * high
        })
    }

    /// How far something sticks out of it to the right (or left, below 0):
    /// most of its outline is on the other side of its middle.
    fn faces(&self) -> f32 {
        let (c, half) = (self.size.center().x, 0.5 * self.size.size().x);
        let mean = self.outline.iter().map(|p| p.x - c).sum::<f32>() / self.outline.len() as f32;
        -mean / half.max(1e-3)
    }
}

impl Rig {
    pub fn new(view: View, aspect: f32, dur: f32, site: &Site) -> Rig {
        let view = if site.things.is_empty() { view.outward(site.names) } else { view };
        let target = Target::of(&view, site);
        let seed = view.subject.iter().fold(0, |h, name| hash::combine(h, hash::bytes64(name.as_bytes()) as u32));
        let c = target.size.center();
        let reach = target.size.size().max_comp().max(1.0);
        let beside = |n: &Named| {
            let (o, s) = (n.bounds(), n.bounds().size());
            let at = (o.center().x - c.x) / (2.0 * reach);
            Mass { from: at, to: at, weight: (s.max_comp() / reach).clamp(0.1, 1.0) }
        };
        let beside: Vec<Mass> = target.rest(site.names).map(beside).collect();
        let side = compose::side(&beside, target.faces(), seed);
        let hold = Hold {
            focal: view.focal.unwrap_or(compose::lens(view.fill)),
            fstop: view.fstop.unwrap_or(0.0),
            up: view.up.map_or(compose::height(target.size.size()), |a| a.degrees),
            around: view.around.map_or(compose::around(side, seed), |a| a.degrees),
            shift: view.shift.unwrap_or_default(),
        };
        let free = view.from.is_none() && view.at.is_none();
        let (stop, shift) = (view.fstop, view.shift.or((!free || view.subject.is_empty()).then_some((0.0, 0.0))));
        let framed = |up: f32, around: f32| {
            let hold = Hold { up: hold.up + up, around: hold.around + around, ..hold };
            let front = direction(hold.up.clamp(-89.0, 89.0), hold.around);
            let mut r = Rig::framed(view.clone(), hold, front, aspect, dur, seed, site);
            r.hold.fstop = stop.unwrap_or_else(|| r.stopped(&target));
            r
        };
        let judged = |a: Option<Angle>| free && a.is_none_or(|a| !a.exact);
        let (mut r, mut up) = (framed(0.0, 0.0), 0.0);
        // A strip of what is beyond the table looks like a mistake: the camera
        // goes up until it is gone, or down until there is something to see.
        if judged(view.up) && r.strip(site.names) {
            let mut other = (2..16).map(|k| if k % 2 == 0 { k as f32 } else { 1.0 - k as f32 }).map(|up| (framed(up, 0.0), up));
            (r, up) = other.find(|(r, _)| !r.strip(site.names)).unwrap_or((r, up));
        }
        // Outlines that run along each other part when it steps aside; if they
        // do not, it stays.
        if judged(view.around) && r.touches(site.names) {
            r = compose::ASIDE.iter().map(|k| framed(up, *k)).find(|r| !r.touches(site.names)).unwrap_or(r);
        }
        if shift.is_none() {
            r.hold.shift.0 = 0.5 * r.balanced(&target, side, site.names);
            r.stay_inside();
        }
        if stop.is_none() {
            r.hold.fstop = r.stopped(&target);
        }
        r
    }

    /// The same shot with other settings, as they are at another time. The
    /// framing stays that of the start: a camera that goes around something
    /// keeps its distance.
    pub fn with(&self, view: View, names: &Names, things: Aabb) -> Rig {
        let view = if things.is_empty() { view.outward(names) } else { view };
        let first = self.hold;
        // Words mean what was made of them when the shot began.
        let now = |a: Option<Angle>| a.filter(|a| a.exact).map(|a| a.degrees);
        let hold = Hold {
            focal: view.focal.unwrap_or(first.focal),
            fstop: view.fstop.unwrap_or(first.fstop),
            up: now(view.up).unwrap_or(first.up),
            around: now(view.around).unwrap_or(first.around),
            shift: view.shift.unwrap_or(first.shift),
        };
        Rig::framed(view, hold, self.front, self.aspect, self.dur, self.seed, &Site { names, things, room: self.room })
    }

    fn framed(view: View, hold: Hold, front: V3, aspect: f32, dur: f32, seed: u32, site: &Site) -> Rig {
        let names = site.names;
        let Target { size, outline } = Target::of(&view, site);
        let mut aim = view.at.unwrap_or(size.center());
        let tan_w = 18.0 / hold.focal;
        let tan_h = tan_w / aspect;
        let distance = match view.from {
            Some(p) => (p - aim).len().max(1.0),
            None => {
                let fit = |aim: V3| fitting(&outline, aim, front, (tan_w, tan_h), view.fill);
                let mut far = fit(aim);
                // What is closer looks larger: centre the picture of it.
                for _ in 0..if view.at.is_none() { 3 } else { 0 } {
                    aim = centred(&outline, aim, front, far);
                    far = fit(aim);
                }
                far
            }
        };
        // Half the height that is in the picture at the subject.
        let tall = tan_h * distance * view.fill.min(1.0);
        let mut r = Rig { room: site.room, aspect, dur, aim, distance, wanted: None, front, focus: vec![], view, hold, seed };
        if r.view.from.is_none() {
            r.stay_inside();
            if r.view.up.is_none_or(|a| !a.exact) {
                r.stay_above(names, size.lo.y);
            }
        }
        let eye = r.eye(0.0).0;
        r.focus = if r.view.focus.is_empty() {
            let to = (aim - eye).len();
            let nearest = |t: &mut dyn Iterator<Item = f32>| t.min_by(f32::total_cmp).map(|t| t - to);
            let toward = |n: &Named, p: V3| n.solid.cast(eye, (p - eye).norm());
            // On the subject's near side: of what a few looks around its middle
            // meet, the nearer part, as things may lie scattered or be seen
            // through; on a given point; else on whatever is in the middle.
            let near = |s: &String| {
                let m = Xf::look_at(eye, aim, V3::Y);
                let around = (0..25).map(|k| v3((k % 5) as f32 - 2.0, (k / 5) as f32 - 2.0, 0.0) * (0.12 * tall));
                let mut met: Vec<f32> = around.filter_map(|p| toward(&names[s], aim + m.vector(p))).collect();
                met.sort_by(f32::total_cmp);
                met.get(met.len() / 4).copied()
            };
            let subject = nearest(&mut r.view.subject.iter().filter_map(near));
            let middle = || nearest(&mut names.values().filter_map(|n| toward(n, aim)));
            let given = r.view.at.is_some() || !r.view.subject.is_empty();
            vec![subject.or(given.then_some(0.0)).or_else(middle).unwrap_or(0.0)]
        } else {
            let fwd = (aim - eye).norm();
            let to = (aim - eye).len();
            let depth = |f: &Focus| match f {
                Focus::Far(d) => *d - to,
                Focus::At(p) => (*p - eye).dot(fwd) - to,
                Focus::On(n) => {
                    let c = names[n].bounds().center();
                    let d = names[n].solid.cast(eye, (c - eye).norm()).unwrap_or((c - eye).len());
                    (c - eye).norm().dot(fwd) * d - to
                }
            };
            r.view.focus.iter().map(depth).collect()
        };
        r
    }

    /// Is there no more than a strip to be seen of what is beyond the table?
    fn strip(&self, names: &Names) -> bool {
        const NARROW: f32 = 0.12;
        let Some(table) = names.get(TABLE).map(|n| n.bounds()) else { return false };
        [0.0, self.dur].iter().any(|t| {
            let (eye, aim, focal) = self.eye(*t);
            let edge = v3(aim.x, table.hi.y, table.lo.z);
            let far = (eye - aim).len();
            let up = extent(&[edge], aim, (eye - aim).norm(), far)[1].0 * focal * self.aspect / 18.0;
            aim.z > table.lo.z && (1.0 - 2.0 * NARROW..1.0).contains(&up)
        })
    }

    /// Do outlines run along each other when the shot begins or when it ends?
    fn touches(&self, names: &Names) -> bool {
        let first = self.camera(0.0, self, 0.0, [V3::ZERO; 2]);
        if outlines::any_touching(names, &first, self.aspect) {
            return true;
        }
        let end = self.camera(self.dur, self, self.dur, [V3::ZERO; 2]);
        end != first && outlines::any_touching(names, &end, self.aspect)
    }

    /// Where the subject goes, in half widths from the middle, so that the
    /// picture is in balance with the rest at both ends of the shot.
    fn balanced(&self, target: &Target, side: f32, names: &Names) -> f32 {
        let ends = [0.0, self.dur].map(|t| {
            let (eye, aim, focal) = self.eye(t);
            (aim, (eye - aim).norm(), (eye - aim).len(), 18.0 / focal)
        });
        let seen = |points: &[V3], (aim, back, far, tan): (V3, V3, f32, f32)| {
            let [x, y] = extent(points, aim, back, far);
            (x.0 / tan, x.1 / tan, (x.1 - x.0) * (y.1 - y.0) / (tan * tan))
        };
        let mut subject = Mass { from: f32::INFINITY, to: f32::NEG_INFINITY, weight: 1.0 };
        let mut rest = vec![];
        for end in ends {
            let (from, to, area) = seen(&target.outline, end);
            (subject.from, subject.to) = (subject.from.min(from), subject.to.max(to));
            for n in target.rest(names) {
                let (aim, back, far, _) = end;
                let before = (n.bounds().center() - aim).dot(back);
                if before > 0.9 * far {
                    continue;
                }
                let (from, to, own) = seen(n.whole.outline(), end);
                // What is close to the lens frames the picture; it may be cut.
                let near = if before > 0.35 * far { 0.4 } else { 1.0 };
                rest.push(Mass { from, to, weight: 0.5 * near * (own / area.max(1e-6)).sqrt().clamp(0.15, 1.0) });
            }
        }
        compose::offset(subject, &rest, side)
    }

    /// The stop that keeps the near half of the subject sharp.
    fn stopped(&self, target: &Target) -> f32 {
        let (eye, aim, focal) = self.eye(0.0);
        let ahead = (aim - eye).norm();
        let far = (self.distance + self.focus[0]).max(1.0);
        let depth = target.outline.iter().map(|p| (*p - eye).dot(ahead));
        let (near, last) = depth.fold((f32::INFINITY, 0.0f32), |(a, b), d| (a.min(d), b.max(d)));
        compose::stop(focal, far, 0.5 * (last - near).max(0.0))
    }

    /// A wall may be taken out for the camera, but nothing outside of the room
    /// may show: the camera comes closer until that is so.
    fn stay_inside(&mut self) {
        let wanted = self.wanted.unwrap_or(self.distance);
        let mut steps = 0..60;
        while !self.sees_only_the_room() {
            if steps.next().is_none() {
                self.distance = wanted;
                return;
            }
            self.distance *= 0.95;
        }
        self.wanted = (self.distance < wanted).then_some(wanted);
    }

    /// Do all looks get into the room through the same wall?
    fn sees_only_the_room(&self) -> bool {
        [0.0, 0.5, 1.0].iter().all(|k| {
            let (eye, aim, focal) = self.eye(k * self.dur);
            let (yaw, pitch) = self.aside(focal);
            let m = Xf::look_at(eye, aim, V3::Y) * Xf::rotate(V3::Y, yaw) * Xf::rotate(V3::X, pitch);
            let (w, h) = (18.0 / focal, 18.0 / focal / self.aspect);
            let door = |x: f32, y: f32| entrance(&self.room, eye, m.vector(v3(x * w, y * h, -1.0)));
            let middle = door(0.0, 0.0);
            middle.is_none() || [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].iter().all(|&(x, y)| door(x, y) == middle)
        })
    }

    /// Whether it looks at a point rather than at a thing.
    pub fn aimed(&self) -> bool {
        self.view.at.is_some()
    }

    /// The lens, in mm, that would frame the subject as asked from where the
    /// room holds the camera.
    pub fn cramped(&self) -> Option<f32> {
        self.wanted.map(|d| self.hold.focal * self.distance / d)
    }

    /// `low` is as low as the ground allows: a lens lies on the table or the
    /// grass, not under it, and does not look at the table from beyond and
    /// below its edge.
    fn stay_above(&mut self, names: &Names, foot: f32) {
        for t in [0.0, self.dur] {
            let (eye, aim, _) = self.eye(t);
            let from = v3(eye.x, eye.y.max(aim.y) + 1.0, eye.z);
            let below = names.values().filter_map(|n| n.solid.cast(from, -V3::Y)).min_by(f32::total_cmp);
            let away = (eye - aim).len();
            // Half as thick as a camera is, but no higher than looks low.
            let body = (0.12 * away).min(4.0).max(0.03 * away).min(40.0);
            let least = below.map_or(foot, |t| foot.max(from.y - t)) + body;
            if eye.y < least {
                self.hold.up = ((least - aim.y) / away).clamp(-1.0, 1.0).asin().to_degrees();
            }
        }
    }

    /// Share of the camera's moves that is done at time `t`.
    fn gone(&self, t: f32) -> f32 {
        if self.view.shake > 0.0 { pushed(self.seed, t, self.dur) } else { travel(t, self.dur) }
    }

    /// Lens position, aim point and focal length at time `t`.
    fn eye(&self, t: f32) -> (V3, V3, f32) {
        let k = self.gone(t);
        let (v, hold) = (&self.view, &self.hold);
        let mut aim = self.aim;
        let mut eye = match v.from {
            Some(p) => p + (v.way.unwrap_or(p) - p) * k,
            None => aim + direction(hold.up.clamp(-89.0, 89.0), hold.around) * self.distance,
        };
        let far = (eye - aim).len();
        let (mut around, mut dist, mut focal) = (0.0, far, hold.focal);
        // Way to the side and up: as a share of the picture's width, and in cm.
        let mut slide = [(0.0, 0.0); 2];
        for m in &v.moves {
            let d = if m.long && m.way != "zoom" { m.by / far.max(1e-3) } else { m.by };
            match m.way {
                "push" => dist *= 1.0 - d * k,
                "pull" => dist *= 1.0 + d * k,
                "orbit" => around += d * (k - 0.5),
                "truck" => slide[m.long as usize].0 += m.by * (k - 0.5),
                "rise" => slide[m.long as usize].1 += m.by * (k - 0.5),
                "sink" => slide[m.long as usize].1 -= m.by * (k - 0.5),
                "zoom" if m.long => focal += (m.by * 10.0 - hold.focal) * k,
                "zoom" => focal *= 1.0 + d * k,
                _ => {}
            }
        }
        eye = aim + Xf::rotate(V3::Y, f32::to_radians(around)).vector(eye - aim) * (dist / far.max(1e-3));
        let m = Xf::look_at(eye, aim, V3::Y);
        let w = (eye - aim).len() * 36.0 / focal;
        let s = m.x * (slide[0].0 * w + slide[1].0) + m.y * (slide[0].1 * w + slide[1].1);
        eye += s;
        aim += s;
        (eye, aim, focal)
    }

    /// Angles by which the lens looks past its aim, to the right and up: these
    /// put the subject off centre.
    fn aside(&self, focal: f32) -> (f32, f32) {
        let (x, y) = self.hold.shift;
        let tan_w = 18.0 / focal;
        ((x * 2.0 * tan_w).atan(), (y * -2.0 * tan_w / self.aspect).atan())
    }

    /// Pose, focal length and focus distance at `t`; `drift` is how far the
    /// followed subject has moved since the start.
    fn at(&self, t: f32, drift: V3) -> (Xf, f32, f32) {
        let (eye, aim, focal) = self.eye(t);
        let (mut eye, aim) = (eye + drift, aim + drift);
        let v = &self.view;
        let k = self.gone(t);
        let turn = |name: &str| v.moves.iter().filter(|m| m.way == name).map(|m| m.by).sum::<f32>() * (k - 0.5);
        let aside = self.aside(focal);
        let hand = |axis: u32| v.shake * unrest(hash::combine(self.seed, axis), t);
        // The body sways while the hand keeps the subject in place, so what
        // is behind it shifts; what the hand misses moves the whole picture.
        // Longer lenses are held with more care.
        let m = Xf::look_at(eye, aim, V3::Y);
        let far = (eye - aim).len();
        eye += (m.x * hand(4) + m.y * (0.5 * hand(5))) * (HAND_WAY * far / (far + 80.0));
        let angle = HAND_ANGLE * (50.0 / focal).sqrt();
        let yaw = -turn("pan").to_radians() + aside.0 + angle * hand(1);
        let pitch = turn("tip").to_radians() + aside.1 + angle * hand(2);
        let roll = v.roll.to_radians() + angle * 0.4 * hand(3);
        let m = Xf::look_at(eye, aim, V3::Y)
            * Xf::rotate(V3::Y, yaw)
            * Xf::rotate(V3::X, pitch)
            * Xf::rotate(V3::Z, roll);
        // Sharp is a plane across the lens, not a sphere around it.
        let to = (eye - aim).len() * aside.0.cos() * aside.1.cos();
        let f = match self.focus[..] {
            [a, b] => {
                let (t0, t1) = v.pull;
                let k = ((t - t0) / (t1 - t0).max(1e-3)).clamp(0.0, 1.0);
                a + (b - a) * k * k * (3.0 - 2.0 * k)
            }
            _ => self.focus[0],
        };
        let focus = (to + f).max(1.0);
        (m, focal * self.breathing(focal, focus), focus)
    }

    /// Change of the focal length as focus moves away from where the framing
    /// was solved: the picture swells when the focus comes closer.
    fn breathing(&self, focal: f32, focus: f32) -> f32 {
        let closeness = |cm: f32| focal * 0.1 / (cm - focal * 0.1).max(focal * 0.1);
        let first = (self.distance + self.focus[0]).max(1.0);
        (1.0 + BREATHING * closeness(focus)) / (1.0 + BREATHING * closeness(first))
    }

    /// The camera while the shutter is open: this one at `open`, `then` at
    /// `close`.
    pub fn camera(&self, open: f32, then: &Rig, close: f32, drift: [V3; 2]) -> Camera {
        let (a, b) = (self.at(open, drift[0]), then.at(close, drift[1]));
        Camera {
            xf: [a.0, b.0],
            focal: (a.1 + b.1) * 0.5,
            fstop: self.hold.fstop,
            focus: [a.2, b.2],
            squeeze: self.view.squeeze,
            // Wide lenses bow straight lines outwards.
            distortion: -0.012 * (35.0 / a.1).powi(2),
            ..Camera::default()
        }
        .with_lens(self.view.lens)
    }

    /// Where the camera is at time `t`, and what it is set to.
    pub fn pose(&self, t: f32) -> Pose {
        let (m, focal, focus) = self.at(t, V3::ZERO);
        Pose { eye: m.o, dir: -m.z, focal, fstop: self.hold.fstop, focus }
    }

    /// The objects that the camera statement speaks of.
    pub fn speaks_of<'n>(&self, names: &'n Names) -> Vec<&'n Named> {
        let focused = self.view.focus.iter().filter_map(|f| match f {
            Focus::On(n) => Some(n),
            Focus::At(_) | Focus::Far(_) => None,
        });
        self.view.subject.iter().chain(focused).filter_map(|n| names.get(n)).collect()
    }

    /// Where lights and sets should gather: the aim point and a length scale.
    pub fn interest(&self, names: &Names) -> (V3, f32) {
        let r = self.view.subject.iter().map(|s| names[s].bounds().size().len() * 0.5).fold(0.0, f32::max);
        (self.aim, r.max(self.distance * 0.18))
    }

    /// A sound as heard from the camera's first position.
    pub fn hear(&self, c: &Cue) -> Cue {
        let mut c = c.clone();
        if let Some(p) = c.at {
            let v = self.at(0.0, V3::ZERO).0.inverse().point(p);
            // Within reach of the picture's subject a sound is close.
            let away = (v.len() / self.distance.max(150.0) - 1.0).max(0.0);
            c.far = c.far.max(1.0 - 1.0 / (1.0 + 0.35 * away));
            c.pan = (v.x / v.len().max(1.0)).clamp(-1.0, 1.0);
        }
        c
    }

    /// Movement of the subject since the start, when the camera follows it.
    pub fn drift(&self, names: &Names, first: &Names) -> V3 {
        match self.view.subject.first() {
            Some(s) if self.view.follow => names[s].bounds().center() - first[s].bounds().center(),
            _ => V3::ZERO,
        }
    }
}
