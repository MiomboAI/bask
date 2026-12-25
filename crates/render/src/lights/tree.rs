//! Choosing one light among many.
//!
//! Lights are weighed by what they would shed on a place if nothing stood in
//! between: a few one by one; of many, neighbours stand together for one, so
//! the work grows with the logarithm of their number.

use em_base::{Fx8, Ix8, Mx8, V3x8, LANES, V3};
use std::array::from_fn;

/// Children of a node, which are weighed together.
const WIDE: usize = LANES;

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
    /// How narrow the beam is, as in `Light`.
    pub focus: f32,
    /// Illuminance times squared distance.
    pub power: f32,
    /// Squared distance below which coming closer makes no difference.
    pub near2: f32,
    /// Colour of the light, of luminance 1.
    pub tint: V3,
}

/// Eight glows, weighed together: several of them against one place, or the
/// same against several places.
struct Eight {
    c: V3x8,
    r: Fx8,
    /// 0 for lights that are far, else 1.
    near: Fx8,
    n: V3x8,
    flat: Mx8,
    both: Mx8,
    /// Exponent of the beam, if any is narrow.
    beam: Option<Fx8>,
    power: Fx8,
    near2: Fx8,
    tint: V3x8,
}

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
pub struct View<'a> {
    tree: &'a Tree,
    p: V3x8,
    n: V3x8,
    /// What the children of the root shed there, and all of them together.
    each: [Fx8; WIDE],
    sum: Fx8,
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

    /// Look at the lights from places `p`. Only light that comes from the side
    /// to which `n` points counts, unless `n` is zero.
    #[inline(always)]
    pub fn view(&self, p: V3x8, n: V3x8) -> View<'_> {
        let mut each = [Fx8::zero(); WIDE];
        each.iter_mut().zip(&self.top).for_each(|(w, g)| *w = g.weigh(p, n));
        View { tree: self, p, n, sum: sum(&each[..self.top.len()]), each }
    }

    /// The children of `node` weighed against one place.
    fn weigh(&self, node: u32, p: V3, n: V3) -> [f32; WIDE] {
        self.nodes[node as usize].glow.weigh(V3x8::splat(p), V3x8::splat(n)).to_array()
    }

    /// Go on from `node` to one of the lights below it.
    fn descend(&self, mut node: u32, p: V3, n: V3, mut u: f32) -> (u32, f32) {
        let mut chance = 1.0;
        loop {
            let each = self.weigh(node, p, n);
            let sum: f32 = each.iter().sum();
            if sum <= 0.0 {
                return (0, 0.0);
            }
            let (mut x, mut k) = (u * sum, 0);
            for (i, &e) in each.iter().enumerate().filter(|e| *e.1 > 0.0) {
                k = i;
                if x < e {
                    break;
                }
                x -= e;
            }
            chance *= each[k] / sum;
            let child = self.nodes[node as usize].child[k];
            if child & NODE == 0 {
                return (child, chance);
            }
            (node, u) = (child & !NODE, (x / each[k]).clamp(0.0, 0.999_999_9));
        }
    }
}

fn sum(each: &[Fx8]) -> Fx8 {
    each.iter().fold(Fx8::zero(), |s, &e| s + e)
}

impl View<'_> {
    /// Rough illuminance with nothing in the way.
    pub fn total(&self) -> Fx8 {
        self.sum
    }

    /// Leave out light `i`, one of those that are far, in some lanes.
    pub fn without(mut self, i: u32, lanes: Mx8) -> Self {
        let k = self.far(i);
        self.each[k] = lanes.select(Fx8::zero(), self.each[k]);
        self.sum = sum(&self.each[..self.tree.top.len()]);
        self
    }

    /// Colour of all light together, of luminance 1.
    pub fn tint(&self) -> V3x8 {
        let c = self.tree.top.iter().zip(&self.each).fold(V3x8::zero(), |c, (g, &w)| c + g.tint * w);
        V3x8::select(self.sum.gt(Fx8::zero()), c / self.sum, V3x8::one())
    }

    /// Lights chosen by `u`, and how likely each choice was: not at all where
    /// no light comes from.
    #[inline(always)]
    pub fn pick(&self, u: Fx8) -> ([u32; LANES], Fx8) {
        let x = u * self.sum;
        let (mut k, mut share, mut rest) = (Ix8::splat(0), Fx8::zero(), Fx8::zero());
        let mut before = Fx8::zero();
        for (i, &each) in self.each[..self.tree.top.len()].iter().enumerate() {
            let here = before.le(x) & each.gt(Fx8::zero());
            k = here.select_int(Ix8::splat(i as i32), k);
            (share, rest) = (here.select(each, share), here.select(x - before, rest));
            before += each;
        }
        let Some(root) = self.tree.nodes.first() else { return ([0; LANES], Fx8::zero()) };
        let mut found = k.to_array().map(|k| root.child[k as usize]);
        let mut chance = share / self.sum.max(Fx8::splat(1e-30));
        if found.iter().any(|f| f & NODE != 0) {
            let (p, n, u) = (self.p.to_lanes(), self.n.to_lanes(), (rest / share).clamp(0.0, 0.999_999_9).to_array());
            let mut below = [1.0; LANES];
            for (l, f) in found.iter_mut().enumerate().filter(|(_, f)| **f & NODE != 0) {
                (*f, below[l]) = self.tree.descend(*f & !NODE, p[l], n[l], u[l]);
            }
            chance *= Fx8::from_array(below);
        }
        (found, chance)
    }

    /// How likely `pick` is to choose light `i`, one that is far.
    #[inline(always)]
    pub fn chance_of_far(&self, i: u32) -> Fx8 {
        self.each[self.far(i)] / self.sum.max(Fx8::splat(1e-30))
    }

    /// Place at the top of light `i`, one that is far.
    fn far(&self, i: u32) -> usize {
        let (node, k) = self.tree.place[i as usize];
        debug_assert_eq!(node, 0, "far lights stand at the top");
        k as usize
    }

    /// How likely `pick` is to choose light `i` in lane `l`.
    pub fn chance(&self, l: usize, i: u32) -> f32 {
        let (mut node, mut k) = self.tree.place[i as usize];
        let mut chance = 1.0;
        while let Some(above) = self.tree.nodes[node as usize].above {
            let each = self.tree.weigh(node, self.p.lane(l), self.n.lane(l));
            chance *= each[k as usize] / each.iter().sum::<f32>().max(1e-30);
            (node, k) = above;
        }
        chance * self.each[k as usize].lane(l) / self.sum.lane(l).max(1e-30)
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
        Glow { c, r, far: false, n: V3::ZERO, both: false, focus: 0.0, power: sum, near2: 0.25 * r * r, tint: mean(|l| l.tint) }
    }
}

impl Eight {
    fn new(g: &[Glow]) -> Eight {
        let s = |f: &dyn Fn(&Glow) -> f32| Fx8::from_array(from_fn(|k| g.get(k).map_or(0.0, f)));
        let v = |f: &dyn Fn(&Glow) -> V3| V3x8::from_lanes(|k| g.get(k).map_or(V3::ZERO, f));
        let m = |f: &dyn Fn(&Glow) -> bool| s(&|g| f(g) as u32 as f32).gt(Fx8::zero());
        Eight {
            c: v(&|g| g.c),
            r: s(&|g| g.r),
            near: s(&|g| if g.far { 0.0 } else { 1.0 }),
            n: v(&|g| g.n),
            flat: m(&|g| g.n != V3::ZERO),
            both: m(&|g| g.both),
            beam: g.iter().any(|g| g.focus > 0.0).then(|| s(&|g| narrowness(g.focus))),
            power: s(&|g| g.power),
            near2: s(&|g| g.near2).max(Fx8::splat(1e-20)),
            tint: v(&|g| g.tint),
        }
    }

    /// Rough illuminance that each sheds on a surface at `p` facing `n`, or on
    /// one that turns towards it if `n` is zero.
    #[inline(always)]
    fn weigh(&self, p: V3x8, n: V3x8) -> Fx8 {
        let to = self.c - p * self.near;
        let d2 = to.len2();
        let inv = Fx8::one() / d2.sqrt().max(Fx8::splat(1e-9));
        let mut w = self.power / d2.max(self.near2);
        if self.flat.any() {
            let cos = -to.dot(self.n) * inv;
            let cos = self.both.select(cos.abs(), cos);
            // Never quite dark at the edge, where a rough guess may be wrong.
            let mut shed = cos.gt(Fx8::zero()).select(cos.max(Fx8::splat(0.05)), Fx8::zero());
            if let Some(b) = self.beam {
                shed = shed * cos.max(Fx8::splat(1e-6)).powf(b).max(Fx8::splat(0.01));
            }
            w = self.flat.select(w * shed, w);
        }
        // Counts as long as any of it is above the horizon.
        let up = ((to.dot(n) + self.r) * inv).saturate();
        n.len2().gt(Fx8::zero()).select(w * up, w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, v3};

    fn lamp(c: V3, power: f32) -> Glow {
        Glow { c, r: 0.5, far: false, n: V3::ZERO, both: false, focus: 0.0, power, near2: 0.25, tint: V3::ONE }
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
            let view = tree.view(p, n);
            let fair: Vec<Fx8> = lamps.iter().map(|&g| Eight::new(&[g; WIDE]).weigh(p, n)).collect();
            for l in 0..LANES {
                let sum: f32 = (0..lamps.len() as u32).map(|i| view.chance(l, i)).sum();
                assert!((sum - 1.0).abs() < 1e-3, "{count} lamps: {sum}");
            }
            for _ in 0..50 {
                let (picked, chances) = view.pick(Fx8::from_array(from_fn(|_| r.f())));
                for (l, (i, chance)) in picked.into_iter().zip(chances.to_array()).enumerate() {
                    assert!((view.chance(l, i) / chance - 1.0).abs() < 1e-3);
                    let fair = fair[i as usize].lane(l) / sum(&fair).lane(l);
                    assert!(chance > 0.15 * fair && (count > 6 || (chance / fair - 1.0).abs() < 1e-3), "{count}: {chance} {fair}");
                }
            }
        }
    }

    /// Lamps behind a surface are not asked, nor those left out.
    #[test]
    fn only_lamps_that_can_shine_here_count() {
        let sun = Glow { c: V3::Y, r: 0.005, far: true, near2: 1.0, ..lamp(V3::ZERO, 1.0) };
        let tree = Tree::new(&[lamp(v3(0.0, 50.0, 0.0), 1.0), lamp(v3(0.0, -50.0, 0.0), 1e6), sun]);
        let from = |n: V3| tree.view(V3x8::zero(), V3x8::splat(n));
        assert_eq!(from(V3::Y).chance(0, 1), 0.0);
        assert!(from(V3::ZERO).chance(0, 1) > 0.99);
        assert!(from(V3::Y).chance(0, 2) > 0.99 && from(V3::Y).chance_of_far(2).lane(7) > 0.99);
        let dark = from(V3::Y).without(2, Mx8::first(1));
        assert!((dark.chance(0, 0) - 1.0).abs() < 1e-6 && dark.chance(1, 2) > 0.99);
    }
}
