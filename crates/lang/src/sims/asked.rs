//! What the statements that set something going have in common: settings by
//! name, the thing they are about, and a place over it.

use crate::args::{Got, Want};
use crate::ast::{Arg, Span};
use crate::build::{Builder, Names};
use crate::error::{err, Result};
use crate::group::Solid;
use em_base::{v3, Aabb, V3};
use std::rc::Rc;

pub(super) struct Asked {
    pub got: Got,
    /// What it is done to.
    pub base: Option<Rc<Solid>>,
    /// Off the middle of that, on the level.
    pub shift: V3,
    at: Span,
}

impl Builder<'_> {
    /// `args` are those of the statement `head` at `at`, which knows `words`.
    pub(super) fn asked(
        &mut self,
        head: &str,
        words: &[&str],
        args: &[Arg],
        at: Span,
        support: Option<&Rc<Solid>>,
        names: &Names,
    ) -> Result<Asked> {
        let want: Vec<_> = words.iter().map(|n| (n.to_string(), Want::Value)).collect();
        let mut got = self.arguments(head, &want, false, args, names)?;
        let base = match &got.place.relation {
            Some((_, Some(t))) => Some(names[t].solid.clone()),
            _ if support.is_some() => support.cloned(),
            _ => self.table_under(V3::ZERO, &mut got.place, names),
        };
        let base = base.map(|b| b.top());
        let shift = got.place.at.clone().unwrap_or_default();
        let shift = v3(shift.first().copied().unwrap_or(0.0), 0.0, shift.last().copied().unwrap_or(0.0));
        Ok(Asked { got, base, shift, at })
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

    /// `from 8` or `from x,y,z`: a place over the middle of the thing's top.
    pub fn from(&self) -> Result<Option<V3>> {
        let up = match self.got.vals.get("from").map(|v| v.nums()) {
            None => return Ok(None),
            Some(Some(v)) if v.len() == 1 => v3(0.0, v[0], 0.0),
            Some(Some(v)) if v.len() == 3 => v3(v[0], v[1], v[2]),
            _ => return err(self.at, "from takes a height or x,y,z"),
        };
        Ok(Some(self.over(0.0) + up))
    }

    /// The place `up` cm over the middle of the thing's top. The middle of a
    /// mug is that of the vessel, whatever sticks out of it.
    pub fn over(&self, up: f32) -> V3 {
        let middle = self.base.as_ref().map_or(V3::ZERO, |b| b.middle());
        v3(middle.x, self.bounds().hi.y + up, middle.z) + self.shift
    }
}
