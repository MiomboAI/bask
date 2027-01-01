//! Places on surfaces that are lit once, for all paths that come there.
//!
//! Some paths go ahead as scouts and find out which places will be asked for.
//! Each of these is lit by a few paths of its own, which start where scouts
//! have been. What the paths of the picture ask for is up to `Bounced` and
//! `Blurred`.

use crate::bodies::Inside;
use crate::cells::Cell;
use crate::frame::Settings;
use crate::path::{self, Errand};
use crate::prepare::Prepared;
use em_base::{par, LANES, V3};
use std::ops::Range;

/// Scouts handed to a thread at a time.
const LOAD: usize = 1024;

/// A path has come to the point `p` of a surface with normal `n`, in direction
/// `d` and at shutter time `s`. It tells apart there what is `foot` away from
/// each other.
#[derive(Clone)]
pub struct Asked {
    pub cell: Cell,
    pub p: V3,
    pub n: V3,
    pub d: V3,
    pub s: f32,
    pub foot: f32,
    pub inside: Inside,
}

/// What a place sends on of the light that it gets, its body and its interface
/// apart, relative to what they would send on if it were one from everywhere.
#[derive(Copy, Clone)]
pub struct Received {
    pub light: [V3; 2],
    /// Paths that have found it, what the brightest of them has brought of it,
    /// and how much they differ: the mean square, in brightness.
    pub paths: f32,
    pub peak: [V3; 2],
    pub var: [f32; 2],
    /// Brightness of the body under such light.
    pub body: f32,
}

/// What `count` scouts sent out by `load` have asked for, place by place.
pub fn scouted(count: usize, load: impl Fn(Range<usize>) -> Vec<Asked> + Sync) -> Vec<Asked> {
    let mut asked = par::map(count.div_ceil(LOAD), |k| load(k * LOAD..count.min((k + 1) * LOAD))).concat();
    asked.sort_by_cached_key(|a| a.cell.key());
    asked
}

/// Light `places`, each by so many paths as `count` tells.
pub fn light(r: &Prepared, set: &Settings, errand: Errand, places: &[&[Asked]], count: impl Fn(&[Asked]) -> usize + Sync) -> Vec<Received> {
    // Groups whose paths fill eight lanes, whoever takes them.
    let group = |k: usize| {
        let group = &places[k * LANES..places.len().min((k + 1) * LANES)];
        path::received(r, set, errand, &group.iter().map(|a| (*a, count(a))).collect::<Vec<_>>())
    };
    par::map(places.len().div_ceil(LANES), group).concat()
}
