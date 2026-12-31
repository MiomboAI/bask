//! Boxes around boxes: what is near a place among many things.

pub type Place = [f64; 3];

/// A box from its lowest to its highest corner.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Reach(pub [Place; 2]);

/// Places are known but for rounding, which is far less than this part of a step.
const NEAR: f64 = 1e-3;

impl Reach {
    pub const NONE: Reach = Reach([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]]);

    pub fn grow(&mut self, p: Place) {
        for k in 0..3 {
            self.0[0][k] = self.0[0][k].min(p[k]);
            self.0[1][k] = self.0[1][k].max(p[k]);
        }
    }

    pub fn of(places: impl IntoIterator<Item = Place>) -> Reach {
        places.into_iter().fold(Reach::NONE, |mut r, p| {
            r.grow(p);
            r
        })
    }

    /// Its length, width and height together.
    pub fn size(&self) -> f64 {
        (0..3).map(|k| self.0[1][k] - self.0[0][k]).sum()
    }

    /// Do they meet, if only in a point?
    pub fn meets(&self, o: &Reach) -> bool {
        (0..3).all(|k| self.0[0][k] <= o.0[1][k] + NEAR && o.0[0][k] <= self.0[1][k] + NEAR)
    }

    /// Does a ray from `from` along `way`, none of whose numbers is 0, come through it?
    fn is_met(&self, from: Place, way: Place) -> bool {
        let (mut near, mut far) = (0.0f64, f64::INFINITY);
        for k in 0..3 {
            let [a, b] = [self.0[0][k] - 1.0 - from[k], self.0[1][k] + 1.0 - from[k]].map(|d| d / way[k]);
            (near, far) = (near.max(a.min(b)), far.min(a.max(b)));
        }
        near <= far
    }
}

/// So many things may stand in a box before it is divided.
const FEW: usize = 4;

pub const NONE: u32 = u32::MAX;

struct Node {
    reach: Reach,
    /// The mark of all that is in it, or `NONE` if there are several.
    mark: u32,
    /// The things in it, by their places in `order`, or the first of its two halves.
    first: u32,
    count: u32,
}

pub struct Tree {
    /// Each thing's box and its mark.
    of: Vec<(Reach, u32)>,
    order: Vec<u32>,
    nodes: Vec<Node>,
}

impl Tree {
    pub fn new(of: impl Iterator<Item = (Reach, u32)>) -> Tree {
        let of: Vec<(Reach, u32)> = of.collect();
        let count = of.len();
        let mut tree = Tree { of, order: (0..count as u32).collect(), nodes: vec![Node { reach: Reach::NONE, mark: NONE, first: 0, count: 0 }] };
        tree.divide(0, 0, count);
        tree
    }

    fn divide(&mut self, node: usize, from: usize, to: usize) {
        let own = &mut self.order[from..to];
        let reach = Reach::of(own.iter().flat_map(|i| self.of[*i as usize].0 .0));
        let first = own.first().map_or(NONE, |i| self.of[*i as usize].1);
        let mark = if own.iter().all(|i| self.of[*i as usize].1 == first) { first } else { NONE };
        if own.len() <= FEW {
            self.nodes[node] = Node { reach, mark, first: from as u32, count: (to - from) as u32 };
            return;
        }
        let [lo, hi] = reach.0;
        let k = (0..3).max_by(|a, b| (hi[*a] - lo[*a]).total_cmp(&(hi[*b] - lo[*b]))).expect("there are three");
        let half = own.len() / 2;
        let middle = |i: &u32| self.of[*i as usize].0 .0.iter().map(|p| p[k]).sum::<f64>();
        own.select_nth_unstable_by(half, |a, b| middle(a).total_cmp(&middle(b)).then(a.cmp(b)));
        let first = self.nodes.len();
        self.nodes[node] = Node { reach, mark, first: first as u32, count: 0 };
        self.nodes.extend([0, 1].map(|_| Node { reach: Reach::NONE, mark: NONE, first: 0, count: 0 }));
        self.divide(first, from, from + half);
        self.divide(first + 1, from + half, to);
    }

    /// Those whose boxes meet something, but for all that have this mark, unless it is `NONE`.
    fn all(&self, but: u32, meets: impl Fn(&Reach) -> bool, mut found: impl FnMut(u32)) {
        let mut open = if self.of.is_empty() { vec![] } else { vec![0] };
        while let Some(node) = open.pop().map(|i: u32| &self.nodes[i as usize]) {
            if but != NONE && node.mark == but || !meets(&node.reach) {
                continue;
            }
            if node.count == 0 {
                open.extend([node.first + 1, node.first]);
                continue;
            }
            let own = &self.order[node.first as usize..(node.first + node.count) as usize];
            let is = |(reach, mark): &(Reach, u32)| (but == NONE || *mark != but) && meets(reach);
            own.iter().filter(|i| is(&self.of[**i as usize])).for_each(|i| found(*i));
        }
    }

    /// Those whose boxes meet this one, but for all that have this mark, unless it is `NONE`.
    pub fn near(&self, reach: &Reach, but: u32, found: impl FnMut(u32)) {
        self.all(but, |r| r.meets(reach), found);
    }

    /// Those that a ray may meet.
    pub fn along(&self, from: Place, way: Place, found: impl FnMut(u32)) {
        self.all(NONE, |r| r.is_met(from, way), found);
    }
}
