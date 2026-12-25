//! The camera statement: framing in a photographer's words, solved to a lens
//! position that shows the subject that way.

use crate::args::Cursor;
use crate::ast::{Arg, Cmd, Expr, Span, Unit};
use crate::build::{Builder, Named, Names};
use crate::error::{err, nearest, Result};
use crate::motion::{travel, unrest};
use crate::vista::Viewpoint;
use em_base::{hash, v3, Aabb, Xf, V3};
use em_scene::{Camera, Cue};
use std::collections::HashMap;

/// What the camera statement asks for.
#[derive(Clone)]
pub struct View {
    focal: f32,
    fstop: f32,
    subject: Vec<String>,
    /// Share of the frame height (or width) the subject takes up.
    fill: f32,
    /// Degrees above the horizon and around to the right.
    up: f32,
    /// Was the height given as a word, which leaves room for judgement?
    loose: bool,
    around: f32,
    roll: f32,
    from: Option<V3>,
    to: Option<V3>,
    /// Picture offset in frame widths and heights.
    shift: (f32, f32),
    moves: Vec<(&'static str, f32)>,
    shake: f32,
    /// How much taller than wide the lens draws its blur.
    squeeze: f32,
    follow: bool,
    focus: Vec<Focus>,
    /// Interval of a focus pull, seconds.
    pull: (f32, f32),
}

#[derive(Clone)]
enum Focus {
    On(String),
    At(f32),
}

const FRAMING: &[(&str, f32)] = &[("macro", 1.7), ("close", 0.95), ("medium", 0.6), ("wide", 0.3), ("far", 0.13)];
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
const OTHER: &[&str] =
    &["on", "from", "to", "up", "around", "roll", "fill", "shift", "handheld", "still", "anamorphic", "follow", "focus", "rack"];

fn table(t: &[(&'static str, f32)], w: &str) -> Option<(&'static str, f32)> {
    t.iter().copied().find(|e| e.0 == w)
}

impl Builder<'_> {
    pub(crate) fn view(&mut self, c: &Cmd, names: &Names) -> Result<View> {
        let mut v = View {
            focal: 50.0,
            fstop: 2.8,
            subject: vec![],
            fill: 0.6,
            up: 16.0,
            loose: true,
            around: 0.0,
            roll: 0.0,
            from: None,
            to: None,
            shift: (0.0, 0.0),
            moves: vec![],
            // A camera on a tripod that is not quite still.
            shake: 0.3,
            squeeze: 1.0,
            follow: false,
            focus: vec![],
            pull: (0.0, 0.0),
        };
        let mut args = Cursor::new(&c.args);
        while let Some(Arg { e, span }) = args.next() {
            let at = *span;
            let Expr::Name(w) = e else {
                let x = self.env.value(e, at)?;
                match (x.unit(), x.num()) {
                    (Unit::Length, Some(mm)) => v.focal = mm * 10.0,
                    (Unit::FStop, Some(f)) => v.fstop = f,
                    _ => return err(at, "camera takes a lens like 50mm and a stop like f2.8 here"),
                }
                continue;
            };
            if let Some((_, f)) = table(FRAMING, w) {
                v.fill = f;
            } else if let Some((_, h)) = table(HEIGHT, w) {
                v.up = h;
            } else if let Some((_, s)) = table(SIDE, w) {
                // "back left" is behind and to the left.
                v.around = match (v.around == 0.0, s == 180.0) {
                    (true, _) => s,
                    (_, true) => 180.0 - v.around,
                    _ => v.around - s,
                };
            } else if let Some((m, usual)) = table(MOVES, w) {
                let amount = match args.peek() {
                    Some(Expr::Num(..) | Expr::Neg(_) | Expr::Bin(..)) => {
                        let n = args.numbers(self, w, at)?[0];
                        // `push 20` and `push 20%` mean the same.
                        let share = !matches!(m, "orbit" | "pan" | "tip") && n.abs() > 1.0;
                        if share { n * 0.01 } else { n }
                    }
                    _ => usual,
                };
                v.moves.push((m, amount));
            } else {
                self.view_setting(w, at, &mut args, names, &mut v)?;
            }
        }
        if v.subject.iter().any(|s| names[s].timed) && v.follow {
            self.env.timed = true;
        }
        Ok(v)
    }

    fn view_setting(&mut self, w: &str, at: Span, args: &mut Cursor, names: &Names, v: &mut View) -> Result<()> {
        match w {
            "on" => {
                while let Some(Expr::Name(n)) = args.peek() {
                    if !names.contains_key(n) {
                        if v.subject.is_empty() {
                            return err(at, self.no_such(n, "object", names.keys()));
                        }
                        break;
                    }
                    v.subject.push(n.clone());
                    args.next();
                }
                if v.subject.is_empty() {
                    v.to = Some(point(&args.numbers(self, "on", at)?));
                }
            }
            "from" => v.from = Some(point(&args.numbers(self, w, at)?)),
            "to" => v.to = Some(point(&args.numbers(self, w, at)?)),
            "up" => (v.up, v.loose) = (args.numbers(self, w, at)?[0], false),
            "around" => v.around = args.numbers(self, w, at)?[0],
            "roll" => v.roll = args.numbers(self, w, at)?[0],
            "fill" => {
                let n = args.numbers(self, w, at)?[0];
                v.fill = if n > 4.0 { n * 0.01 } else { n };
            }
            "shift" => {
                let n = args.numbers(self, w, at)?;
                v.shift = (n[0], n.get(1).copied().unwrap_or(0.0));
            }
            "handheld" => v.shake = 1.0,
            "still" => v.shake = 0.0,
            "anamorphic" => v.squeeze = 1.8,
            "follow" => v.follow = true,
            "focus" | "rack" => {
                for _ in 0..if w == "rack" { 2 } else { 1 } {
                    v.focus.push(match args.peek() {
                        Some(Expr::Name(n)) if names.contains_key(n) => {
                            args.next();
                            Focus::On(n.clone())
                        }
                        Some(Expr::Name(n)) => return err(at, self.no_such(n, "object", names.keys())),
                        _ => Focus::At(args.numbers(self, w, at)?[0]),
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
                let all = [FRAMING, HEIGHT, SIDE, MOVES].concat();
                let all = all.iter().map(|e| e.0).chain(OTHER.iter().copied());
                return err(at, match nearest(w, all.chain(names.keys().map(|s| s.as_str()))) {
                    Some(n) => format!("camera does not know '{w}' (did you mean {n}?)"),
                    None => format!("camera does not know '{w}'"),
                });
            }
        }
        Ok(())
    }
}

/// A point from up to three coordinates.
fn point(n: &[f32]) -> V3 {
    let g = |i: usize| n.get(i).copied().unwrap_or(0.0);
    v3(g(0), g(1), g(2))
}

/// Lens position solved for the start of the shot, moved from there on.
pub struct Rig {
    view: View,
    aspect: f32,
    dur: f32,
    aim: V3,
    distance: f32,
    /// Depth of each focus target from the lens, relative to the aim point.
    focus: Vec<f32>,
    fixed: Option<V3>,
    /// Makes the hand of this shot its own.
    seed: u32,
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

impl Rig {
    pub fn new(view: View, aspect: f32, dur: f32, seed: u32, names: &Names, all: &Aabb) -> Rig {
        let b = view.subject.iter().fold(Aabb::EMPTY, |b, s| b.union(&names[s].bounds));
        let b = if b.is_empty() { *all } else { b };
        let b = if b.is_empty() { Aabb::new(V3::splat(-10.0), V3::splat(10.0)) } else { b };
        let aim = view.to.unwrap_or(b.center());
        let half = b.size() * 0.5;
        let (u, a) = (view.up.to_radians(), view.around.to_radians());
        // Half extents of the box as seen from the camera.
        let across = half.x * a.cos().abs() + half.z * a.sin().abs();
        let along = half.x * a.sin().abs() + half.z * a.cos().abs();
        let tall = half.y * u.cos().abs() + along * u.sin().abs();
        let deep = along * u.cos().abs() + half.y * u.sin().abs();
        let tan_w = 18.0 / view.focal;
        let tan_h = tan_w / aspect;
        let fit = (tall / (view.fill * tan_h)).max(across / (view.fill * tan_w));
        let distance = (fit + deep).max(deep * 1.25 + 1.0);
        let mut r = Rig { aspect, dur, aim, distance, focus: vec![], fixed: view.from, view, seed };
        if r.view.loose && r.fixed.is_none() {
            r.stay_above(names);
        }
        let eye = r.eye(0.0).0;
        r.focus = if r.view.focus.is_empty() {
            let to = (aim - eye).len();
            let nearest = |t: &mut dyn Iterator<Item = f32>| t.min_by(f32::total_cmp).map(|t| t - to);
            let toward = |n: &Named, p: V3| n.solid.cast(eye, (p - eye).norm());
            // On the subject's near side, looking around the middle if one can
            // see through it there; on a given point; else on whatever is in
            // the middle of the picture.
            let near = |s: &String| {
                let around = (0..25).map(|k| v3((k % 5) as f32 - 2.0, (k / 5) as f32 - 2.0, 0.0) * 0.12);
                let m = Xf::look_at(eye, aim, V3::Y);
                toward(&names[s], aim).or_else(|| around.filter_map(|p| toward(&names[s], aim + m.vector(p * tall))).min_by(f32::total_cmp))
            };
            let subject = nearest(&mut r.view.subject.iter().filter_map(near));
            let middle = || nearest(&mut names.values().filter_map(|n| toward(n, aim)));
            let given = r.view.to.is_some() || !r.view.subject.is_empty();
            vec![subject.or(given.then_some(0.0)).or_else(middle).unwrap_or(0.0)]
        } else {
            let fwd = (aim - eye).norm();
            let to = (aim - eye).len();
            let depth = |f: &Focus| match f {
                Focus::At(d) => *d - to,
                Focus::On(n) => {
                    let c = names[n].bounds.center();
                    let d = names[n].solid.cast(eye, (c - eye).norm()).unwrap_or((c - eye).len());
                    (c - eye).norm().dot(fwd) * d - to
                }
            };
            r.view.focus.iter().map(depth).collect()
        };
        r
    }

    /// `low` is as low as the ground allows: a lens lies on the table or the
    /// grass, not under it.
    fn stay_above(&mut self, names: &Names) {
        for t in [0.0, self.dur] {
            let (eye, aim, _) = self.eye(t);
            let from = v3(eye.x, eye.y.max(aim.y) + 1.0, eye.z);
            let below = names.values().filter_map(|n| n.solid.cast(from, -V3::Y)).min_by(f32::total_cmp);
            let away = (eye - aim).len();
            let least = below.map_or(f32::NEG_INFINITY, |t| from.y - t) + (0.03 * away).clamp(1.5, 40.0);
            if eye.y < least {
                self.view.up = ((least - aim.y) / away).clamp(-1.0, 1.0).asin().to_degrees();
            }
        }
    }

    /// Lens position, aim point and focal length at time `t`.
    fn eye(&self, t: f32) -> (V3, V3, f32) {
        let k = travel(t, self.dur);
        let v = &self.view;
        let (mut up, mut around, mut dist, mut focal) = (v.up, v.around, self.distance, v.focal);
        let mut slide = (0.0, 0.0);
        for &(m, d) in &v.moves {
            match m {
                "push" => dist *= 1.0 - d * k,
                "pull" => dist *= 1.0 + d * k,
                "orbit" => around += d * (k - 0.5),
                "truck" => slide.0 += d * (k - 0.5),
                "rise" => slide.1 += d * (k - 0.5),
                "sink" => slide.1 -= d * (k - 0.5),
                "zoom" => focal *= 1.0 + d * k,
                _ => {}
            }
        }
        up = up.clamp(-89.0, 89.0);
        let mut aim = self.aim;
        let mut eye = match self.fixed {
            Some(p) => {
                let d = p - aim;
                aim + d * (dist / self.distance)
            }
            None => aim + direction(up, around) * dist,
        };
        let m = Xf::look_at(eye, aim, V3::Y);
        let w = (eye - aim).len() * 36.0 / focal;
        let s = m.x * (slide.0 * w) + m.y * (slide.1 * w);
        eye += s;
        aim += s;
        (eye, aim, focal)
    }

    /// Pose, focal length and focus distance at `t`; `drift` is how far the
    /// followed subject has moved since the start.
    fn at(&self, t: f32, drift: V3) -> (Xf, f32, f32) {
        let (eye, aim, focal) = self.eye(t);
        let (mut eye, aim) = (eye + drift, aim + drift);
        let v = &self.view;
        let k = travel(t, self.dur);
        let turn = |name: &str| v.moves.iter().filter(|m| m.0 == name).map(|m| m.1).sum::<f32>() * (k - 0.5);
        let tan_w = 18.0 / focal;
        let hand = |axis: u32| v.shake * unrest(hash::combine(self.seed, axis), t);
        // The body sways while the hand keeps the subject in place, so what
        // is behind it shifts; what the hand misses moves the whole picture.
        // Longer lenses are held with more care.
        let m = Xf::look_at(eye, aim, V3::Y);
        let far = (eye - aim).len();
        eye += (m.x * hand(4) + m.y * (0.5 * hand(5))) * (HAND_WAY * far / (far + 80.0));
        let angle = HAND_ANGLE * (50.0 / focal).sqrt();
        let yaw = -turn("pan").to_radians() + (v.shift.0 * 2.0 * tan_w).atan() + angle * hand(1);
        let pitch = turn("tip").to_radians() + (v.shift.1 * -2.0 * tan_w / self.aspect).atan() + angle * hand(2);
        let roll = v.roll.to_radians() + angle * 0.4 * hand(3);
        let m = Xf::look_at(eye, aim, V3::Y)
            * Xf::rotate(V3::Y, yaw)
            * Xf::rotate(V3::X, pitch)
            * Xf::rotate(V3::Z, roll);
        let to = (eye - aim).len();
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

    pub fn camera(&self, open: f32, close: f32, drift: [V3; 2]) -> Camera {
        let (a, b) = (self.at(open, drift[0]), self.at(close, drift[1]));
        Camera {
            xf: [a.0, b.0],
            focal: (a.1 + b.1) * 0.5,
            fstop: self.view.fstop,
            focus: [a.2, b.2],
            squeeze: self.view.squeeze,
            // Wide lenses bow straight lines outwards.
            distortion: -0.012 * (35.0 / a.1).powi(2),
            ..Camera::default()
        }
    }

    /// What the lens will be close to and point at during the shot.
    pub fn viewpoint(&self) -> Viewpoint {
        let pose = |k: usize| {
            let (m, focal, _) = self.at(self.dur * k as f32 / 8.0, V3::ZERO);
            (m.o, -m.z, focal)
        };
        Viewpoint::new((0..=8).map(pose), self.aspect)
    }

    /// Where lights and sets should gather: the aim point and a length scale.
    pub fn interest(&self, names: &Names) -> (V3, f32) {
        let r = self.view.subject.iter().map(|s| names[s].bounds.size().len() * 0.5).fold(0.0, f32::max);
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
    pub fn drift(&self, names: &Names, first: &HashMap<String, Aabb>) -> V3 {
        match self.view.subject.first() {
            Some(s) if self.view.follow => names[s].bounds.center() - first[s].center(),
            _ => V3::ZERO,
        }
    }
}
