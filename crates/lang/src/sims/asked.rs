//! What the statements that set something going have in common: settings by
//! name, the thing they are about, and a place over it.

use crate::args::{Got, Want};
use crate::ast::{Arg, Span};
use crate::build::{Builder, Names, LAST};
use crate::error::{err, Result};
use crate::group::Solid;
use em_base::{v3, Aabb, V3};
use std::rc::Rc;

/// Word for where something comes from: a height, a place, or what holds it.
const FROM: &str = "from";

/// What the setting `word` of such a statement takes.
fn kind(word: &str) -> Want {
    match word {
        FROM => Want::Thing,
        "push" | "spin" | "draft" | "cut" => Want::Value,
        _ => Want::Number,
    }
}

/// What such a statement can use.
pub(super) struct Uses {
    pub settings: &'static [&'static str],
    /// Words about how a thing stands.
    pub posture: &'static [&'static str],
    /// It can be done at a height: `at x,y,z`.
    pub high: bool,
}

pub(super) struct Asked {
    pub got: Got,
    /// What it is done to.
    pub base: Option<Rc<Solid>>,
    /// Off the middle of that, on the level.
    pub shift: V3,
    /// How high over it, if its place says so.
    pub high: Option<f32>,
    at: Span,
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
        if let Some(w) = got.place.posture().find(|w| !uses.posture.contains(w)) {
            return err(at, format!("{head} has no use for {w}; it takes {}", [uses.settings, uses.posture].concat().join(" ")));
        }
        let base = match &got.place.relation {
            Some((w, _)) if !matches!(w.as_str(), "on" | "in" | "above") => {
                return err(at, format!("{head} goes on something or in it, not {w} it"));
            }
            Some((w, target)) => match names.get(target.as_deref().unwrap_or(LAST)) {
                Some(n) => Some(n.solid.clone()),
                None => return err(at, format!("{w} what?")),
            },
            None => match &got.place.upon {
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
        Ok(Asked { got, base, shift: v3(x, 0.0, z), high, at })
    }
}

impl Asked {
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

    pub fn bounds(&self) -> Aabb {
        self.base.as_ref().map_or(Aabb::new(V3::ZERO, V3::ZERO), |b| b.bounds)
    }

    /// `from bottle`: the kind of thing it comes out of.
    pub fn source(&self) -> Option<&str> {
        self.got.things.get(FROM).map(|n| n.as_str())
    }

    /// `from 8` is that high over `place`, as is the height in `at x,y,z`;
    /// `from x,y,z` is a place over the middle of the thing's top.
    pub fn from(&self, place: V3) -> Result<Option<V3>> {
        match self.got.vals.get(FROM).map(|v| v.nums()) {
            None => match self.source() {
                None => Ok(self.high.map(|y| place + V3::Y * y)),
                Some(n) => err(self.at, format!("from takes a height or x,y,z here, not {n}")),
            },
            Some(_) if self.high.is_some() => err(self.at, "at x,y,z and from both say how high: at takes x,z here"),
            Some(Some(v)) if v.len() == 1 => Ok(Some(place + V3::Y * v[0])),
            Some(Some(v)) if v.len() == 3 => Ok(Some(self.over(0.0) + v3(v[0], v[1], v[2]))),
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
        v3(middle.x, self.bounds().hi.y + up, middle.z) + self.shift
    }
}
