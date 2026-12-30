//! What the statements that set something going have in common: settings by
//! name, the thing they are about, and a place over it.

use super::bodies::{begins, Free};
use crate::args::{Got, Want};
use crate::ast::{Arg, Span};
use crate::build::{Builder, Names, LAST};
use crate::error::{err, Result};
use crate::group::Solid;
use crate::limits;
use crate::place::Place;
use crate::sizes::told;
use em_base::{v3, Aabb, V3};
use std::rc::Rc;

/// Word for where something comes from: a height, a place, or what holds it.
const FROM: &str = "from";

/// What the setting `word` of such a statement takes.
fn kind(word: &str) -> Want {
    match word {
        FROM => Want::Thing,
        "push" | "spin" | "draft" | "cut" | "held" => Want::Value,
        "dropped" => Want::Switch,
        _ => Want::Number,
    }
}

/// What such a statement can use.
pub(super) struct Uses {
    pub settings: &'static [&'static str],
    /// Words about how a thing stands.
    pub posture: &'static [&'static str],
    /// It can go next to something.
    pub beside: bool,
    /// It can be done at a height: `at x,y,z`.
    pub high: bool,
}

/// Does the word say that it goes next to something, and not on it?
fn is_aside(relation: &str) -> bool {
    !matches!(relation, "on" | "in" | "above")
}

pub(super) struct Asked {
    pub got: Got,
    /// What it is done to.
    pub base: Option<Rc<Solid>>,
    /// Off the middle of that, on the level.
    pub shift: V3,
    /// How high over it, if its place says so.
    pub high: Option<f32>,
    /// The floor there, if it is done to nothing.
    floor: f32,
    pub at: Span,
}

impl Builder<'_> {
    /// `args` are those of the statement `head` at `at`, which `uses` some of
    /// what they can say. The rest is refused.
    pub(super) fn asked(
        &mut self,
        head: &str,
        uses: &Uses,
        args: &[Arg],
        at: Span,
        support: Option<&Rc<Solid>>,
        names: &Names,
    ) -> Result<Asked> {
        let want: Vec<_> = uses.settings.iter().map(|n| (n.to_string(), kind(n))).collect();
        let mut got = self.arguments(head, &want, false, args, names)?;
        if let Some(t) = got.vals.get("after").and_then(|v| v.num()) {
            begins(t, at)?;
        }
        if let Some(w) = got.place.posture().find(|w| !uses.posture.contains(w)) {
            return err(at, format!("{head} has no use for {w}; it takes {}", [uses.settings, uses.posture].concat().join(" ")));
        }
        let base = match &got.place.relation {
            Some((w, _)) if w == "under" || !uses.beside && is_aside(w) => {
                return err(at, format!("{head} goes on something or in it, not {w} it"));
            }
            Some((w, target)) if !is_aside(w) => match names.get(target.as_deref().unwrap_or(LAST)) {
                Some(n) => Some(n.solid.clone()),
                None => return err(at, format!("{w} what?")),
            },
            _ => match &got.place.upon {
                Some(t) => Some(names[t].solid.clone()),
                None if support.is_some() => support.cloned(),
                None => self.table_under(V3::ZERO, &mut got.place, names),
            },
        };
        let base = base.map(|b| b.top());
        let high = got.place.at.as_ref().filter(|p| p.len() > 2).map(|p| p[1]).filter(|y| *y != 0.0);
        if high.is_some() && !uses.high {
            return err(at, format!("{head} comes down from above: at takes x,z"));
        }
        let (x, z) = got.place.spot();
        Ok(Asked { got, base, shift: v3(x, 0.0, z), high, floor: 0.0, at })
    }
}

impl Asked {
    /// Where it goes as seen from `base`: on that, or next to something there.
    pub fn place(&self) -> Place {
        let said = &self.got.place;
        let relation = said.relation.clone().filter(|r| is_aside(&r.0));
        Place { relation, at: said.at.clone(), gap: said.gap, free: Some(Free::default()), ..Place::default() }
    }

    /// Have it done where `obj`, which stands around the origin, is when it is
    /// moved by `by`.
    pub fn move_to(&mut self, obj: &Aabb, by: V3) {
        let middle = self.base.as_ref().map_or(V3::ZERO, |b| b.middle());
        self.shift = v3(by.x - middle.x, 0.0, by.z - middle.z);
        self.floor = if self.base.is_some() { 0.0 } else { by.y + obj.lo.y };
    }

    pub fn num(&self, name: &str) -> Result<Option<f32>> {
        match self.got.vals.get(name) {
            None => Ok(None),
            Some(v) => v.num().map_or_else(|| err(self.at, format!("{name} takes a number")), |v| Ok(Some(v))),
        }
    }

    pub fn vector(&self, name: &str) -> Result<V3> {
        match self.got.vals.get(name) {
            None => Ok(V3::ZERO),
            Some(v) => v.v3().map_or_else(|| err(self.at, format!("{name} takes x,y,z")), Ok),
        }
    }

    /// How far one can go from there without falling off, whichever way.
    pub fn room(&self) -> f32 {
        let Some(base) = &self.base else { return f32::INFINITY };
        let half = base.bounds.size() * 0.5;
        (half.x - self.shift.x.abs()).min(half.z - self.shift.z.abs()).max(0.0)
    }

    pub fn bounds(&self) -> Aabb {
        self.base.as_ref().map_or(Aabb::new(V3::ZERO, V3::ZERO), |b| b.bounds)
    }

    /// Is the place said that it comes from, `from x,y,z`?
    pub fn is_from_a_place(&self) -> bool {
        self.got.vals.get(FROM).and_then(|v| v.nums()).is_some_and(|v| v.len() == 3)
    }

    /// `from bottle`: the kind of thing it comes out of.
    pub fn source(&self) -> Option<&str> {
        self.got.things.get(FROM).map(|n| n.as_str())
    }

    /// `from 8` is that high over `place`, as is the height in `at x,y,z`;
    /// `from x,y,z` is a place over the middle of the thing's top.
    pub fn from(&self, place: V3) -> Result<Option<V3>> {
        let (far, most) = (|v: V3| v.len() > limits::FLIGHT, told(limits::FLIGHT / 1e5));
        let off = |base: V3, v: V3| match far(v) {
            true => err(self.at, format!("it starts {} km away, and what falls is followed for {most}", told(v.len() / 1e5))),
            false => Ok(Some(base + v)),
        };
        let over = |y: f32| match y < 0.0 {
            true => err(self.at, format!("{} is below where it comes down: it starts at a height of 0 or more", told(y))),
            false => off(place, V3::Y * y),
        };
        match self.got.vals.get(FROM).map(|v| v.nums()) {
            None => match self.source() {
                None => self.high.map_or(Ok(None), over),
                Some(n) => err(self.at, format!("from takes a height or x,y,z here, not {n}")),
            },
            Some(_) if self.high.is_some() => err(self.at, "at x,y,z and from both say how high: at takes x,z here"),
            Some(Some(v)) if v.len() == 1 => over(v[0]),
            Some(Some(v)) if v.len() == 3 => off(self.over(0.0), v3(v[0], v[1], v[2])),
            _ => err(self.at, "from takes a height or x,y,z"),
        }
    }

    /// Where a hand would pour, at the height of the thing's top: over something
    /// high near the middle and not into a gap, a little towards the viewer.
    pub fn crest(&self) -> V3 {
        const TRIES: usize = 32;
        let Some(base) = &self.base else { return self.over(0.0) };
        let size = base.bounds.size();
        let place = self.over(0.0) + v3((0.05 * size.x).min(1.0), 0.0, (0.15 * size.z).min(3.0));
        let reach = (0.3 * size.x.min(size.z)).min(4.0);
        // From there out in a spiral. A steep way up is worth it.
        let spot = |k: usize| {
            let (a, r) = (2.4 * k as f32, reach * (k as f32 / TRIES as f32).sqrt());
            (place + v3(a.cos(), 0.0, a.sin()) * r, r)
        };
        let worth = |k: usize| {
            let (p, r) = spot(k);
            base.top_at(p.x, p.z).map_or(f32::NEG_INFINITY, |y| y - 0.5 * r)
        };
        let best = (1..TRIES).fold((0, worth(0)), |best, k| if worth(k) > best.1 { (k, worth(k)) } else { best });
        spot(best.0).0
    }

    /// The place `up` cm over the middle of the thing's top. The middle of a
    /// mug is that of the vessel, whatever sticks out of it.
    pub fn over(&self, up: f32) -> V3 {
        let middle = self.base.as_ref().map_or(V3::ZERO, |b| b.middle());
        v3(middle.x, self.bounds().hi.y + self.floor + up, middle.z) + self.shift
    }
}
