//! Choosing one light among many.
//!
//! Lights are weighed by what a surface would send on of them if nothing stood
//! in between: its body of all, its gloss of those that it mirrors. A few are
//! weighed one by one; of many, neighbours stand together for one, so the work
//! grows with the logarithm of their number.

use em_base::{Fx8, Ix8, Mx8, V3x8, LANES, V3};
use std::array::from_fn;

/// Children of a node, which are weighed together.
const WIDE: usize = LANES;
/// Those of the root: places may know how much of each gets through to them.
pub const BRANCHES: usize = WIDE;

/// What a light, or several close together, looks like from some distance.
#[derive(Clone, Copy)]
pub struct Glow {
    /// Centre and radius of a sphere around it; for lights that are `far`,
    /// the direction towards it and its angular radius.
    pub c: V3,
    pub r: f32,
    /// Coming closer makes no difference.
    pub far: bool,
    /// Where a flat light faces; zero for one that shines all around.
    pub n: V3,
    /// A flat light that shines from both sides.
    pub both: bool,
    /// How far one that is only nearly flat bends away from where it faces:
    /// the sine of that angle.
    pub bent: f32,
    /// How narrow the beam is, as in `Light`.
    pub focus: f32,
    /// Illuminance times squared distance.
    pub power: f32,
    /// Squared distance below which coming closer makes no difference.
    pub near2: f32,
    /// Colour of the light, of luminance 1.
    pub tint: V3,
}

/// What eight surfaces make of light, roughly, by where it comes from.
#[derive(Clone, Copy)]
pub struct Facing {
    /// The side from which light counts; zero if it may come from all around.
    pub side: V3x8,
    /// Share of the light that the body sends on.
    pub body: Fx8,
    /// Share that the gloss sends on, the direction of what it mirrors, and the
    /// square of its GGX width.
    pub gloss: Fx8,
    pub mirrors: V3x8,
    pub width2: Fx8,
    pub sees: [Sees; LANES],
}

/// The share of the light of every branch of the tree that nothing keeps from a
/// place, as far as is known. Roots are kept: small shares count too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sees([u8; BRANCHES]);

impl Sees {
    pub const ALL: Sees = Sees([u8::MAX; BRANCHES]);

    pub fn new(shares: [f32; BRANCHES]) -> Sees {
        Sees(shares.map(|s| (s.sqrt() * u8::MAX as f32).round() as u8))
    }

    /// By branch, for eight places.
    fn by_branch(of: &[Sees; LANES]) -> [Fx8; BRANCHES] {
        from_fn(|k| (Fx8::from_array(from_fn(|l| of[l].0[k] as f32)) * (1.0 / u8::MAX as f32)).sq())
    }
}

impl Facing {
    /// White and matte, with nothing in the way.
    pub fn matte(side: V3x8) -> Facing {
        let zero = Fx8::zero();
        Facing { side, body: Fx8::one(), gloss: zero, mirrors: V3x8::zero(), width2: zero, sees: [Sees::ALL; LANES] }
    }

    /// That of lane `l` in all lanes.
    fn all(&self, l: usize) -> Facing {
        let one = |v: Fx8| Fx8::splat(v.lane(l));
        Facing {
            side: V3x8::splat(self.side.lane(l)),
            body: one(self.body),
            gloss: one(self.gloss),
            mirrors: V3x8::splat(self.mirrors.lane(l)),
            width2: one(self.width2),
            sees: [self.sees[l]; LANES],
        }
    }
}

/// What lights are worth to a surface as it is and by what it can see, and to
/// a matte one in its place that knows nothing of that.
#[derive(Clone, Copy)]
pub struct Worth<T> {
    pub own: T,
    pub matte: T,
}

/// Eight glows, weighed together: several of them against one place, or the
/// same against several places.
struct Eight {
    c: V3x8,
    r: Fx8,
    /// Squared radius of a disc as large as the light.
    size2: Fx8,
    /// Those that shine from everywhere.
    around: Mx8,
    /// 0 for lights that are far, else 1.
    near: Fx8,
    n: V3x8,
    flat: Mx8,
    both: Mx8,
    bent: Fx8,
    /// Exponent of the beam, if any is narrow.
    beam: Option<Fx8>,
    power: Fx8,
    near2: Fx8,
    tint: V3x8,
}

/// Bodies count for at least this share of the gloss: how that is spread is not
/// known so well that any light could be left out.
const LEAST: f32 = 0.02;

/// What a node leads to: a light, or another node if this bit is set.
const NODE: u32 = 1 << 31;

struct Node {
    glow: Eight,
    child: [u32; WIDE],
    /// The node above, and which of its children this is.
    above: Option<(u32, u32)>,
}

#[derive(Default)]
pub struct Tree {
    /// The first one is the root.
    nodes: Vec<Node>,
    /// The children of the root, each repeated to face eight places.
    top: Vec<Eight>,
    /// Node and place in it, by light.
    place: Vec<(u32, u32)>,
}

/// The lights as seen from eight places.
#[derive(Copy, Clone)]
pub struct View<'a> {
    tree: &'a Tree,
    p: V3x8,
    facing: Facing,
    /// What the children of the root are worth there, and all of them together.
    each: [Worth<Fx8>; WIDE],
    sum: Worth<Fx8>,
    /// Share of each that gets through.
    sees: [Fx8; WIDE],
}

/// Lights that eight places have chosen.
pub struct Picked {
    pub light: [u32; LANES],
    /// How likely each choice was: not at all where no light comes from.
    pub chance: Worth<Fx8>,
    /// Share of what this branch of the tree sends that gets through.
    pub sees: Fx8,
}

/// The power to which a beam falls off with the cosine from its axis.
pub fn narrowness(focus: f32) -> f32 {
    focus.max(0.0).powi(2) * 120.0
}

impl Tree {
    pub fn new(lights: &[Glow]) -> Tree {
        let mut t = Tree { place: vec![(0, 0); lights.len()], ..Tree::default() };
        if !lights.is_empty() {
            t.grow(lights, (0..lights.len() as u32).collect(), None);
        }
        t
    }

    /// Add a node for `ids` and all below it.
    fn grow(&mut self, lights: &[Glow], ids: Vec<u32>, above: Option<(u32, u32)>) -> u32 {
        let of = |g: &[u32]| Glow::merge(g.iter().map(|&i| &lights[i as usize]));
        // Far lights have no neighbours.
        let (far, near): (Vec<u32>, Vec<u32>) = ids.into_iter().partition(|&i| lights[i as usize].far);
        let mut groups: Vec<Vec<u32>> = far.into_iter().map(|i| vec![i]).collect();
        if !near.is_empty() {
            groups.push(near);
        }
        while groups.len() < WIDE {
            // Halve the group that is worst described as one.
            let blur = |g: &Vec<u32>| if g.len() > 1 { of(g).power * of(g).r } else { -1.0 };
            let Some(k) = (0..groups.len()).max_by(|&a, &b| blur(&groups[a]).total_cmp(&blur(&groups[b]))) else { break };
            if groups[k].len() < 2 {
                break;
            }
            let mut g = groups.swap_remove(k);
            let at = |i: u32| lights[i as usize].c;
            let (lo, hi) = g.iter().fold((at(g[0]), at(g[0])), |(lo, hi), &i| (lo.min(at(i)), hi.max(at(i))));
            let size = hi - lo;
            let along = |v: V3| if size.x >= size.y.max(size.z) { v.x } else if size.y >= size.z { v.y } else { v.z };
            g.sort_by(|&a, &b| along(at(a)).total_cmp(&along(at(b))));
            groups.push(g.split_off(g.len() / 2));
            groups.push(g);
        }
        let id = self.nodes.len() as u32;
        let glows: Vec<Glow> = groups.iter().map(|g| of(g)).collect();
        if above.is_none() {
            self.top = glows.iter().map(|&g| Eight::new(&[g; WIDE])).collect();
        }
        self.nodes.push(Node { glow: Eight::new(&glows), child: [0; WIDE], above });
        for (k, g) in groups.into_iter().enumerate() {
            let here = (id, k as u32);
            self.nodes[id as usize].child[k] = if let [one] = g[..] {
                self.place[one as usize] = here;
                one
            } else {
                NODE | self.grow(lights, g, Some(here))
            };
        }
        id
    }

    pub fn branches(&self) -> usize {
        self.top.len()
    }

    /// Look at the lights from places `p` with such surfaces.
    #[inline(always)]
    pub fn view(&self, p: V3x8, facing: &Facing) -> View<'_> {
        let mut each = [Worth::none(); WIDE];
        let sees = Sees::by_branch(&facing.sees);
        for ((w, g), sees) in each.iter_mut().zip(&self.top).zip(&sees) {
            *w = g.weigh(p, facing);
            w.own = w.own * *sees;
        }
        View { tree: self, p, facing: *facing, sum: sum(&each[..self.top.len()]), each, sees }
    }

    /// Go on from `node` to one of the lights below it, seen from lane `l` of
    /// `view`; with the chances of that choice.
    fn descend(&self, mut node: u32, view: &View, l: usize, mut u: f32) -> (u32, Worth<f32>) {
        let (p, facing) = (V3x8::splat(view.p.lane(l)), view.facing.all(l));
        let mut chance = Worth { own: 1.0, matte: 1.0 };
        loop {
            let w = self.nodes[node as usize].glow.weigh(p, &facing);
            let (each, sum) = (w.own.to_array(), w.own.sum());
            if sum <= 0.0 {
                return (0, Worth { own: 0.0, matte: 0.0 });
            }
            let (mut x, mut k) = (u * sum, 0);
            for (i, &e) in each.iter().enumerate().filter(|e| *e.1 > 0.0) {
                k = i;
                if x < e {
                    break;
                }
                x -= e;
            }
            chance = chance.share(&w, k);
            let child = self.nodes[node as usize].child[k];
            if child & NODE == 0 {
                return (child, chance);
            }
            (node, u) = (child & !NODE, (x / each[k]).clamp(0.0, 0.999_999_9));
        }
    }
}

impl Worth<f32> {
    /// The chance of child `k` of a node if this is that of the node and its
    /// children are worth `each`.
    fn share(self, each: &Worth<Fx8>, k: usize) -> Worth<f32> {
        let part = |w: Fx8| w.lane(k) / w.sum().max(1e-30);
        Worth { own: self.own * part(each.own), matte: self.matte * part(each.matte) }
    }
}

impl Worth<Fx8> {
    fn none() -> Worth<Fx8> {
        Worth { own: Fx8::zero(), matte: Fx8::zero() }
    }
}

fn sum(each: &[Worth<Fx8>]) -> Worth<Fx8> {
    each.iter().fold(Worth::none(), |s, e| Worth { own: s.own + e.own, matte: s.matte + e.matte })
}

impl View<'_> {
    /// Rough illuminance with nothing in the way.
    pub fn total(&self) -> Fx8 {
        self.sum.matte
    }

    /// Total weight of all lights to the surface.
    #[inline(always)]
    pub fn own_sum(&self) -> Fx8 {
        self.sum.own
    }

    /// Leave out light `i`, one of those that are far, in some lanes.
    pub fn without(mut self, i: u32, lanes: Mx8) -> Self {
        let k = self.far(i);
        let left = |w: Fx8| lanes.select(Fx8::zero(), w);
        self.each[k] = Worth { own: left(self.each[k].own), matte: left(self.each[k].matte) };
        self.sum = sum(&self.each[..self.tree.top.len()]);
        self
    }

    /// Leave light `i`, one of those that are far, out of sampling in some lanes,
    /// while keeping matte shares unchanged.
    #[inline(always)]
    pub fn skip_far(mut self, i: u32, lanes: Mx8) -> Self {
        let k = self.far(i);
        self.each[k].own = lanes.select(Fx8::zero(), self.each[k].own);
        self.sum.own = self.each[..self.tree.top.len()].iter().fold(Fx8::zero(), |s, e| s + e.own);
        self
    }

    /// Whether far light `i` can shine here, and the share of its light that gets
    /// through.
    #[inline(always)]
    pub fn sees_far(&self, i: u32) -> (Mx8, Fx8) {
        let k = self.far(i);
        (self.each[k].own.gt(Fx8::zero()), self.sees[k])
    }

    /// Leave out all but branch `k`.
    pub fn only(mut self, k: usize) -> Self {
        self.each = from_fn(|i| if i == k { self.each[i] } else { Worth::none() });
        self.sum = self.each[k];
        self
    }

    /// Colour of all light together, of luminance 1.
    pub fn tint(&self) -> V3x8 {
        let c = self.tree.top.iter().zip(&self.each).fold(V3x8::zero(), |c, (g, w)| c + g.tint * w.matte);
        V3x8::select(self.total().gt(Fx8::zero()), c / self.total(), V3x8::one())
    }

    /// Lights chosen by `u`.
    #[inline(always)]
    pub fn pick(&self, u: Fx8) -> Picked {
        let zero = Fx8::zero();
        let x = u * self.sum.own;
        let (mut k, mut share, mut matte, mut rest, mut sees) = (Ix8::splat(0), zero, zero, zero, zero);
        let mut before = zero;
        for (i, each) in self.each[..self.tree.top.len()].iter().enumerate() {
            let here = before.le(x) & each.own.gt(zero);
            k = here.select_int(Ix8::splat(i as i32), k);
            (share, matte, rest) = (here.select(each.own, share), here.select(each.matte, matte), here.select(x - before, rest));
            sees = here.select(self.sees[i], sees);
            before += each.own;
        }
        let tiny = Fx8::splat(1e-30);
        let mut chance = Worth { own: share / self.sum.own.max(tiny), matte: matte / self.sum.matte.max(tiny) };
        let Some(root) = self.tree.nodes.first() else { return Picked { light: [0; LANES], chance: Worth::none(), sees } };
        let mut light = k.to_array().map(|k| root.child[k as usize]);
        if light.iter().any(|f| f & NODE != 0) {
            let u = (rest / share).clamp(0.0, 0.999_999_9).to_array();
            let (mut own, mut matte) = ([1.0; LANES], [1.0; LANES]);
            for (l, f) in light.iter_mut().enumerate().filter(|(_, f)| **f & NODE != 0) {
                let (one, below) = self.tree.descend(*f & !NODE, self, l, u[l]);
                (*f, own[l], matte[l]) = (one, below.own, below.matte);
            }
            chance = Worth { own: chance.own * Fx8::from_array(own), matte: chance.matte * Fx8::from_array(matte) };
        }
        Picked { light, chance, sees }
    }

    /// How likely `pick` is to choose light `i`, one that is far.
    #[inline(always)]
    pub fn chance_of_far(&self, i: u32) -> Worth<Fx8> {
        let (each, tiny) = (&self.each[self.far(i)], Fx8::splat(1e-30));
        Worth { own: each.own / self.sum.own.max(tiny), matte: each.matte / self.sum.matte.max(tiny) }
    }

    /// Place at the top of light `i`, one that is far.
    fn far(&self, i: u32) -> usize {
        let (node, k) = self.tree.place[i as usize];
        debug_assert_eq!(node, 0, "far lights stand at the top");
        k as usize
    }

    /// How likely `pick` is to choose light `i` in lane `l`.
    pub fn chance(&self, l: usize, i: u32) -> Worth<f32> {
        let (mut node, mut k) = self.tree.place[i as usize];
        let mut chance = Worth { own: 1.0, matte: 1.0 };
        while let Some(above) = self.tree.nodes[node as usize].above {
            let each = self.tree.nodes[node as usize].glow.weigh(V3x8::splat(self.p.lane(l)), &self.facing.all(l));
            chance = chance.share(&each, k as usize);
            (node, k) = above;
        }
        let (each, sum) = (&self.each[k as usize], &self.sum);
        let part = |w: Fx8, sum: Fx8| w.lane(l) / sum.lane(l).max(1e-30);
        Worth { own: chance.own * part(each.own, sum.own), matte: chance.matte * part(each.matte, sum.matte) }
    }
}

impl Glow {
    /// Several lights as one that shines all around.
    fn merge<'a>(lights: impl Iterator<Item = &'a Glow> + Clone) -> Glow {
        let one = *lights.clone().next().expect("a light");
        if lights.clone().nth(1).is_none() {
            return one;
        }
        let sum = lights.clone().map(|l| l.power).sum::<f32>().max(1e-30);
        let mean = |f: fn(&Glow) -> V3| lights.clone().fold(V3::ZERO, |s, l| s + f(l) * (l.power / sum));
        let c = mean(|l| l.c);
        let r = lights.clone().map(|l| (l.c - c).len() + l.r).fold(0.0, f32::max);
        // From among them, the light comes from all sides at about half the
        // radius.
        Glow { c, r, far: false, n: V3::ZERO, both: false, bent: 0.0, focus: 0.0, power: sum, near2: 0.25 * r * r, tint: mean(|l| l.tint) }
    }
}

impl Eight {
    fn new(g: &[Glow]) -> Eight {
        let s = |f: &dyn Fn(&Glow) -> f32| Fx8::from_array(from_fn(|k| g.get(k).map_or(0.0, f)));
        let v = |f: &dyn Fn(&Glow) -> V3| V3x8::from_lanes(|k| g.get(k).map_or(V3::ZERO, f));
        let m = |f: &dyn Fn(&Glow) -> bool| s(&|g| f(g) as u32 as f32).gt(Fx8::zero());
        Eight {
            c: v(&|g| g.c),
            r: s(&|g| if g.r.is_finite() { g.r } else { 0.0 }),
            size2: s(&|g| if g.far { g.r * g.r } else { (g.near2 * 3.2).min(g.r * g.r) }),
            around: m(&|g| g.r.is_infinite()),
            near: s(&|g| if g.far { 0.0 } else { 1.0 }),
            n: v(&|g| g.n),
            flat: m(&|g| g.n != V3::ZERO),
            both: m(&|g| g.both),
            bent: s(&|g| g.bent),
            beam: g.iter().any(|g| g.focus > 0.0).then(|| s(&|g| narrowness(g.focus))),
            power: s(&|g| g.power),
            near2: s(&|g| g.near2).max(Fx8::splat(1e-20)),
            tint: v(&|g| g.tint),
        }
    }

    /// What each is worth to surfaces at `p`, in shares of its rough illuminance
    /// that they send on.
    #[inline(always)]
    fn weigh(&self, p: V3x8, f: &Facing) -> Worth<Fx8> {
        let (zero, one) = (Fx8::zero(), Fx8::one());
        let to = self.c - p * self.near;
        let d2 = to.len2();
        let inv = one / d2.sqrt().max(Fx8::splat(1e-9));
        let mut w = self.power / d2.max(self.near2);
        if self.flat.any() {
            let cos = -to.dot(self.n) * inv;
            let cos = self.both.select(cos.abs(), cos);
            // Of a bent one a part is still in sight from behind.
            let rest = (cos + self.bent).max(zero).sq() / (self.bent * 4.0).max(Fx8::splat(1e-6));
            let cos = cos.lt(self.bent).select(rest, cos);
            // Never quite dark at the edge, where a rough guess may be wrong.
            let mut shed = cos.gt(zero).select(cos.max(Fx8::splat(0.05)), zero);
            if let Some(b) = self.beam {
                shed = shed * cos.max(Fx8::splat(1e-6)).powf(b).max(Fx8::splat(0.01));
            }
            w = self.flat.select(w * shed, w);
        }
        // Counts as long as any of it is above the horizon.
        let up = self.around.select(one, ((to.dot(f.side) + self.r) * inv).saturate());
        let matte = f.side.len2().gt(zero).select(w * up, w);
        // The lobe of the gloss, as wide as the light makes it.
        let wide = f.width2 + (self.size2 * inv.sq()).min(one) * 0.25;
        let off = (one - to.dot(f.mirrors) * inv) * 0.5;
        let lobe = self.around.select(one, wide / (off + wide).sq().max(Fx8::splat(1e-20)) * 0.25);
        let gloss = matte.gt(zero).select(w * f.gloss * lobe, zero);
        Worth { own: matte * f.body.max(f.gloss * LEAST) + gloss, matte }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, v3};

    fn lamp(c: V3, power: f32) -> Glow {
        Glow { c, r: 0.5, far: false, n: V3::ZERO, both: false, bent: 0.0, focus: 0.0, power, near2: 0.25, tint: V3::ONE }
    }

    /// Whatever the number of lamps, `pick` and `chance` agree, all chances
    /// add up to one, and lamps are chosen about as often as they deserve.
    #[test]
    fn chances_add_up_and_follow_the_light() {
        let mut r = Rng::new(3);
        for count in [1, 2, 8, 9, 40, 200] {
            let mut lamps: Vec<Glow> =
                (0..count).map(|_| lamp(v3(r.range(-300.0, 300.0), r.range(150.0, 250.0), r.range(-300.0, 300.0)), r.range(1.0, 3.0))).collect();
            // The sun, and a sky that lights from everywhere.
            lamps.push(Glow { c: v3(0.6, 0.8, 0.0), r: 0.005, far: true, power: 1e-5, near2: 1.0, ..lamps[0] });
            lamps.push(Glow { c: V3::ZERO, r: f32::INFINITY, far: true, power: 1e-5, near2: 1.0, ..lamps[0] });
            let tree = Tree::new(&lamps);
            // Two places, by turns.
            let turns = |a: V3, b: V3| V3x8::from_lanes(|l| if l % 2 == 0 { a } else { b });
            let (p, n) = (turns(V3::ZERO, v3(100.0, 190.0, -50.0)), turns(V3::Y, V3::ZERO));
            // And two kinds of surface.
            let by_turns = |a: f32, b: f32| Fx8::from_array(from_fn(|l| if l % 4 < 2 { a } else { b }));
            let gloss = Facing { body: by_turns(1.0, 0.1), gloss: by_turns(0.0, 0.8), mirrors: V3x8::splat(v3(0.6, 0.8, 0.0)), width2: Fx8::splat(0.1), ..Facing::matte(n) };
            let view = tree.view(p, &gloss);
            let fair: Vec<Fx8> = lamps.iter().map(|&g| Eight::new(&[g; WIDE]).weigh(p, &gloss).own).collect();
            for l in 0..LANES {
                let sum = |f: fn(Worth<f32>) -> f32| (0..lamps.len() as u32).map(|i| f(view.chance(l, i))).sum::<f32>();
                let (own, matte) = (sum(|w| w.own), sum(|w| w.matte));
                assert!((own - 1.0).abs() < 1e-3 && (matte - 1.0).abs() < 1e-3, "{count} lamps: {own} {matte}");
            }
            for _ in 0..50 {
                let Picked { light: picked, chance: chances, .. } = view.pick(Fx8::from_array(from_fn(|_| r.f())));
                for (l, i) in picked.into_iter().enumerate() {
                    let (told, chance) = (view.chance(l, i), chances.own.lane(l));
                    assert!((told.own / chance - 1.0).abs() < 1e-3 && (told.matte / chances.matte.lane(l) - 1.0).abs() < 1e-3);
                    let fair = fair[i as usize].lane(l) / fair.iter().map(|f| f.lane(l)).sum::<f32>();
                    // Of many lamps, one may stand for others that are mirrored.
                    let least = if l % 4 < 2 { 0.15 } else { 0.01 };
                    assert!(chance > least * fair && (count > 6 || (chance / fair - 1.0).abs() < 1e-3), "{count}: {chance} {fair}");
                }
            }
        }
    }

    /// What hardly gets through is hardly asked for, and `pick` and `chance`
    /// agree about that. A matte surface that knows nothing of it does not care.
    #[test]
    fn places_ask_for_what_they_see() {
        let lamps = [0.0, 120.0, 240.0].map(|a: f32| lamp(v3(a.to_radians().cos() * 100.0, 50.0, a.to_radians().sin() * 100.0), 1.0));
        let tree = Tree::new(&lamps);
        // In which branch a lamp stands is up to the tree.
        let hidden = tree.place[1].1 as usize;
        let sees = [Sees::new(from_fn(|k| if k == hidden { 0.01 } else { 1.0 })); LANES];
        let view = tree.view(V3x8::zero(), &Facing { sees, ..Facing::matte(V3x8::splat(V3::Y)) });
        for i in 0..3 {
            let (w, fair) = (view.chance(0, i), if i == 1 { 0.01 / 2.01 } else { 1.0 / 2.01 });
            assert!((w.own / fair - 1.0).abs() < 0.05 && (w.matte - 1.0 / 3.0).abs() < 1e-4, "{i}: {} {}", w.own, w.matte);
        }
        let mut asked = [0; 3];
        for k in 0..1000 {
            let Picked { light, chance, sees } = view.pick(Fx8::splat((k as f32 + 0.5) / 1000.0));
            asked[light[0] as usize] += 1;
            assert!((chance.own.lane(0) / view.chance(0, light[0]).own - 1.0).abs() < 1e-3);
            assert_eq!(sees.lane(0) < 1.0, light[0] == 1);
        }
        assert!((3..8).contains(&asked[1]), "{asked:?}");
    }

    /// Lamps behind a surface are not asked, nor those left out.
    #[test]
    fn only_lamps_that_can_shine_here_count() {
        let sun = Glow { c: V3::Y, r: 0.005, far: true, near2: 1.0, ..lamp(V3::ZERO, 1.0) };
        let tree = Tree::new(&[lamp(v3(0.0, 50.0, 0.0), 1.0), lamp(v3(0.0, -50.0, 0.0), 1e6), sun]);
        let from = |n: V3| tree.view(V3x8::zero(), &Facing::matte(V3x8::splat(n)));
        assert_eq!(from(V3::Y).chance(0, 1).own, 0.0);
        assert!(from(V3::ZERO).chance(0, 1).own > 0.99);
        assert!(from(V3::Y).chance(0, 2).own > 0.99 && from(V3::Y).chance_of_far(2).own.lane(7) > 0.99);
        let dark = from(V3::Y).without(2, Mx8::first(1));
        assert!((dark.chance(0, 0).own - 1.0).abs() < 1e-6 && dark.chance(1, 2).own > 0.99);
    }

    /// Polished metal looks for the lamp that it mirrors, though another sheds
    /// a hundred times as much light on it.
    #[test]
    fn gloss_looks_at_what_it_mirrors() {
        let mirrored = v3(0.6, 0.8, 0.0);
        let tree = Tree::new(&[lamp(mirrored * 300.0, 1.0), lamp(v3(-240.0, 180.0, 0.0), 100.0)]);
        let chance = |body: f32, gloss: f32| {
            let (body, gloss, width2) = (Fx8::splat(body), Fx8::splat(gloss), Fx8::splat(0.01));
            let facing = Facing { body, gloss, mirrors: V3x8::splat(mirrored), width2, ..Facing::matte(V3x8::splat(V3::Y)) };
            tree.view(V3x8::zero(), &facing).chance(0, 0)
        };
        assert!(chance(0.0, 0.9).own > 0.8 && chance(0.9, 0.0).own < 0.02, "{} {}", chance(0.0, 0.9).own, chance(0.9, 0.0).own);
        assert!((chance(0.0, 0.9).matte - chance(0.9, 0.0).own).abs() < 1e-6);
    }
}
