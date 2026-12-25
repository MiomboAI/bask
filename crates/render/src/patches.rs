//! Small things spread over space, found by the places they cover.

use em_base::{Aabb, V3};
use em_geo::Bvh8;

/// Groups of up to eight things, each group packed into a `T`.
pub struct Patches<T> {
    list: Vec<T>,
    trees: Vec<Bvh8>,
}

impl<T> Default for Patches<T> {
    fn default() -> Self {
        Patches { list: vec![], trees: vec![] }
    }
}

impl<T> Patches<T> {
    /// Things of similar size share a tree: a wide one among small ones would
    /// make all of their boxes wide.
    pub fn new<S>(mut all: Vec<S>, bounds: impl Fn(&S) -> Aabb, pack: impl Fn(&[&S]) -> T) -> Patches<T> {
        let class = |s: &S| (bounds(s).size().max_comp().log2() * 0.7).floor() as i32;
        all.sort_by_cached_key(class);
        let mut list = Vec::with_capacity(all.len() / 5);
        let trees = all
            .chunk_by(|a, b| class(a) == class(b))
            .map(|all| {
                let boxes: Vec<Aabb> = all.iter().map(&bounds).collect();
                Bvh8::build(&boxes, 8, |ids| {
                    list.push(pack(&ids.iter().map(|&k| &all[k as usize]).collect::<Vec<_>>()));
                    list.len() as u32 - 1
                })
            })
            .collect();
        Patches { list, trees }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Visit all groups with something that comes within `reach` of `p`, and
    /// perhaps others.
    #[inline(always)]
    pub fn near(&self, p: V3, reach: f32, mut visit: impl FnMut(&T)) {
        self.trees.iter().for_each(|t| t.near(p, reach, |k| visit(&self.list[k as usize])));
    }
}
