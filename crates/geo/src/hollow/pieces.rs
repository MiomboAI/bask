//! Pieces of a surface: how far a place is from them, and which way.

use crate::bvh::Bvh8;
use em_base::{Aabb, Fx8, Mx8, V3x8, LANES, V3};
use std::array::from_fn;

/// What a side of a facet is for one who looks for the nearest place.
#[derive(Copy, Clone)]
pub(super) struct Side {
    /// Which way the surface looks on it: half way between the faces.
    pub n: V3,
    /// It may be on this side for one who is within the body: the surface breaks
    /// inwards here, or the piece ends.
    pub within: bool,
    /// For one who is outside: it breaks outwards, or the piece ends.
    pub outside: bool,
    /// The piece ends here.
    pub end: bool,
    /// By how much the plane half way between this face and the next leans over this
    /// one, for every length that one goes down into the body.
    pub lean: f32,
}

/// A triangle of the surface, whose corners turn to the left as seen from outside.
#[derive(Copy, Clone)]
pub(super) struct Facet {
    pub p: [V3; 3],
    /// Which way it faces.
    pub n: V3,
    /// Those across from its corners.
    pub sides: [Side; 3],
    /// Which way the surface looks at its corners.
    pub looks: [V3; 3],
    /// How far the faces around its corners face another way than it does, at most.
    pub bend: f32,
    /// How many times as far as it is what it stands for: it may cut across something
    /// round.
    pub low: f32,
}

impl Facet {
    /// One that has nothing beside it.
    pub fn new(p: [V3; 3], n: V3) -> Facet {
        Facet { p, n, sides: [Side { n, within: false, outside: false, end: false, lean: 0.0 }; 3], looks: [n; 3], bend: 0.0, low: 1.0 }
    }

    /// Which way the surface looks at a place on it, up to `slack`. Whether one is
    /// within the body or outside hangs on that and not on the faces around: at a corner
    /// some of them may look away from where one is [Baerentzen and Aanaes 2005].
    fn look(&self, at: V3, slack: f32) -> V3 {
        let near = |v: V3| v.len2() <= slack * slack;
        let corner = (0..3).find(|&k| near(at - self.p[k])).map(|k| self.looks[k]);
        let side = |&k: &usize| {
            let (a, b) = (self.p[(k + 1) % 3], self.p[(k + 2) % 3]);
            near((at - a).cross(b - a) * (1.0 / (b - a).len()))
        };
        corner.or_else(|| (0..3).find(side).map(|k| self.sides[k].n)).unwrap_or(self.n)
    }
}

/// The nearest place of a piece.
#[derive(Copy, Clone)]
pub(super) struct Near {
    /// How far it is, and the way from there.
    pub far: f32,
    pub way: V3,
    /// How high one is over the face there.
    pub over: f32,
    /// Which facet it is on.
    pub of: u32,
}

impl Near {
    /// Whether it gives way to another one, which is nearer. Over an edge two faces are as
    /// near as each other, but for `slack`: then it is the one that looks at the place less
    /// askew.
    pub fn yields(&self, o: &Near, slack: f32) -> bool {
        if (self.far - o.far).abs() <= slack { o.over.abs() > self.over.abs() } else { o.far < self.far }
    }
}

/// Least and most of a direction along each axis.
#[derive(Copy, Clone)]
pub(super) struct Span(pub V3, pub V3);

impl Span {
    pub const NONE: Span = Span(V3::splat(f32::INFINITY), V3::splat(f32::NEG_INFINITY));
    pub const ALL: Span = Span(V3::splat(-1.0), V3::splat(1.0));

    pub fn or(self, o: Span) -> Span {
        Span(self.0.min(o.0), self.1.max(o.1))
    }
}

/// A box by its middle and half its size.
#[derive(Copy, Clone)]
pub(super) struct Room {
    pub c: V3,
    pub half: V3,
}

/// Up to eight facets; the last one is there again for those that are missing.
struct Pack {
    ids: [u32; LANES],
    p: [V3x8; 3],
    n: V3x8,
    /// Across the facet away from each side.
    into: [V3x8; 3],
    lean: [Fx8; 3],
    bend: Fx8,
    low: Fx8,
    within: [u32; 3],
    outside: [u32; 3],
    end: [u32; 3],
}

impl Pack {
    fn new(all: &[Facet], ids: &[u32]) -> Pack {
        let ids = from_fn(|l| ids[l.min(ids.len() - 1)]);
        let of = |l: usize| &all[ids[l] as usize];
        let set = |f: &dyn Fn(&Facet) -> bool| (0..LANES).fold(0, |m, l| m | (f(of(l)) as u32) << l);
        let into = |f: &Facet, k: usize| f.n.cross(f.p[(k + 2) % 3] - f.p[(k + 1) % 3]).norm();
        Pack {
            ids,
            p: from_fn(|k| V3x8::from_lanes(|l| of(l).p[k])),
            n: V3x8::from_lanes(|l| of(l).n),
            into: from_fn(|k| V3x8::from_lanes(|l| into(of(l), k))),
            lean: from_fn(|k| Fx8::from_array(from_fn(|l| of(l).sides[k].lean))),
            bend: Fx8::from_array(from_fn(|l| of(l).bend)),
            low: Fx8::from_array(from_fn(|l| of(l).low)),
            within: from_fn(|k| set(&|f| f.sides[k].within)),
            outside: from_fn(|k| set(&|f| f.sides[k].outside)),
            end: from_fn(|k| set(&|f| f.sides[k].end)),
        }
    }

    /// The way from the nearest place of each facet to these places.
    fn away(&self, p: V3x8) -> V3x8 {
        let mut on = Mx8::splat(true);
        let (mut way, mut least) = (V3x8::zero(), Fx8::splat(f32::INFINITY));
        for k in 0..3 {
            let (a, b) = (self.p[(k + 1) % 3], self.p[(k + 2) % 3]);
            let (from, along) = (p - a, b - a);
            on = on & self.into[k].dot(from).ge(Fx8::zero());
            let v = from - along * (from.dot(along) / along.len2()).saturate();
            let less = v.len2().lt(least);
            (way, least) = (V3x8::select(less, v, way), less.select(v.len2(), least));
        }
        V3x8::select(on, self.n * self.n.dot(p - self.p[0]), way)
    }
}

pub(super) struct Pieces {
    facets: Vec<Facet>,
    packs: Vec<Pack>,
    tree: Bvh8,
    /// How far numbers may be off.
    slack: f32,
}

impl Pieces {
    pub fn new(facets: Vec<Facet>, slack: f32) -> Pieces {
        let boxes: Vec<Aabb> = facets.iter().map(|f| Aabb::new(f.p[0].min(f.p[1]).min(f.p[2]), f.p[0].max(f.p[1]).max(f.p[2]))).collect();
        let mut packs = vec![];
        let tree = Bvh8::build(&boxes, LANES, |ids| {
            packs.push(Pack::new(&facets, ids));
            packs.len() as u32 - 1
        });
        Pieces { facets, packs, tree, slack }
    }

    /// The nearest place from `p`, unless it is farther than `far`.
    pub fn nearest(&self, p: V3, far: f32) -> Option<Near> {
        let at = V3x8::splat(p);
        let mut found: Option<Near> = None;
        self.tree.nearest(p, &mut (far * far), |k, most| {
            let pack = &self.packs[k as usize];
            let way = pack.away(at);
            let d = way.len2() * pack.low * pack.low;
            let least = d.least();
            if least > *most {
                return;
            }
            let near = (least.sqrt() + self.slack).powi(2);
            let over = way.dot(pack.n);
            let l = d.le(Fx8::splat(near)).each().max_by(|a, b| over.lane(*a).abs().total_cmp(&over.lane(*b).abs())).unwrap_or(0);
            let this = Near { far: d.lane(l).sqrt(), way: way.lane(l), over: over.lane(l), of: pack.ids[l] };
            found = Some(found.filter(|f| !f.yields(&this, self.slack)).unwrap_or(this));
            *most = most.min(near);
        });
        found
    }

    /// Whether one is outside of the body at `p`, from where the nearest place of all its
    /// surface is `near`.
    pub fn is_outside(&self, p: V3, near: &Near) -> bool {
        // Straight over a face there is nothing to ask.
        let straight = near.over.abs() > 0.9999 * near.far;
        let look = || self.facets[near.of as usize].look(p - near.way, 2.0 * self.slack);
        if straight { near.over > 0.0 } else { near.way.dot(look()) > 0.0 }
    }

    /// Between what the slopes of the distance stay in a box from whose middle it is
    /// `far` to the nearest place: within the body and outside they are taken this many
    /// times.
    pub fn slopes(&self, b: Room, far: f32, times: [f32; 2]) -> Span {
        let h = b.half.len();
        let reach = (far + 2.0 * h) * 1.0001 + self.slack;
        let (c, half) = (V3x8::splat(b.c), V3x8::splat(b.half));
        let by = |way: V3x8| way.abs().dot(half);
        let (mut lo, mut hi) = (V3x8::splat(Span::NONE.0), V3x8::splat(Span::NONE.1));
        let ends = |lo: V3x8, hi: V3x8| Span(V3::new(lo.x.least(), lo.y.least(), lo.z.least()), V3::new(hi.x.most(), hi.y.most(), hi.z.most()));
        self.tree.nearest(b.c, &mut (reach * reach), |k, most| {
            let pack = &self.packs[k as usize];
            let far = pack.away(c).len();
            let near = far.le(Fx8::splat(reach));
            let (over, up) = (pack.n.dot(c - pack.p[0]), by(pack.n));
            let sides = [near & (over - up).lt(Fx8::zero()), near & (over + up).gt(Fx8::zero())];
            let mut with = |on: Mx8, times: f32, a: V3x8, b: V3x8| {
                let (a, b) = if times < 0.0 { (-b, -a) } else { (a, b) };
                lo = V3x8::select(on, lo.min(a), lo);
                hi = V3x8::select(on, hi.max(b), hi);
            };
            // Between two faces that break the nearest place changes from one to the other
            // half way: what is under one of them alone gets narrower with depth.
            let on = (0..3).fold(Mx8::splat(true), |on, k| {
                let way = pack.into[k] + pack.n * pack.lean[k];
                on & (way.dot(c - pack.p[(k + 1) % 3]) + by(way)).ge(Fx8::zero())
            });
            with(on & sides[0], times[0], -pack.n, -pack.n);
            with(on & sides[1], times[1], pack.n, pack.n);
            let (short, long) = ((far - h).max(Fx8::splat(1e-9)), far + h);
            for k in 0..3 {
                let a = pack.p[(k + 1) % 3];
                let past = (pack.into[k].dot(c - a) - by(pack.into[k])).lt(Fx8::zero());
                let on = [sides[0] & past & Mx8::from_bits(pack.within[k]), sides[1] & past & Mx8::from_bits(pack.outside[k])];
                if !(on[0] | on[1]).any() {
                    continue;
                }
                // From somewhere on that side, straight away from it unless one is past
                // its end.
                let side = pack.p[(k + 2) % 3] - a;
                let length = side.len();
                let along = side * length.recip();
                let (at, by_a) = ((c - a).dot(along), by(along));
                let past = [(at - by_a).min(Fx8::zero()), (at + by_a - length).max(Fx8::zero())];
                let from = c - a - along * at;
                let [x, y, z] = from_fn(|axis| {
                    let one = |k: usize| Fx8::splat((k == axis) as u8 as f32);
                    let axis = V3x8::new(one(0), one(1), one(2));
                    let (from, by, ends) = (from.dot(axis), by(axis - along * along.dot(axis)), past.map(|p| p * along.dot(axis)));
                    let (lo, hi) = (from - by + ends[0].min(ends[1]), from + by + ends[0].max(ends[1]));
                    [lo / lo.lt(Fx8::zero()).select(short, long), hi / hi.gt(Fx8::zero()).select(short, long)]
                });
                let (lo, hi) = (V3x8::new(x[0], y[0], z[0]), V3x8::new(x[1], y[1], z[1]));
                // Between two faces the way from their edge is between theirs.
                let bend = V3x8::gray(Mx8::from_bits(pack.end[k]).select(Fx8::splat(2.0), pack.bend));
                for (o, n) in [-pack.n, pack.n].into_iter().enumerate() {
                    with(on[o], times[o], lo.max(n - bend).max(V3x8::splat(Span::ALL.0)), hi.min(n + bend).min(V3x8::splat(Span::ALL.1)));
                }
            }
            // No more is to be learnt.
            let Span(lo, hi) = ends(lo, hi);
            if (0..3).all(|k| hi[k] - lo[k] > 1.0) {
                *most = -1.0;
            }
        });
        let Span(lo, hi) = ends(lo, hi);
        if (0..3).all(|k| hi[k] - lo[k] > 1.0) { Span::ALL } else { Span(lo, hi) }
    }
}
