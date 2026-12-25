//! Choosing one light among many.
//!
//! A node weighs up to eight children at once by the light that they would
//! shed on a place if nothing stood in between. A few lights are weighed one
//! by one; of many, neighbours stand together for one, so the work grows with
//! the logarithm of their number.

use em_base::{Fx8, Mx8, V3x8, V3};
use std::array::from_fn;

const WIDE: usize = 8;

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

/// Up to eight glows, weighed together.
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

#[derive(Clone, Copy)]
enum Child {
    Light(u32),
    Node(u32),
}

struct Node {
    glow: Eight,
    child: [Option<Child>; WIDE],
    /// The node above, and which of its children this is.
    above: Option<(u32, u32)>,
}

#[derive(Default)]
pub struct Tree {
    nodes: Vec<Node>,
    /// Node and place in it, by light.
    place: Vec<(u32, u32)>,
}

/// The lights as seen from one place.
pub struct View<'a> {
    tree: &'a Tree,
    p: V3,
    n: V3,
    top: Weights,
}

struct Weights {
    each: Fx8,
    sum: f32,
}

/// The power to which a beam falls off with the cosine from its axis.
pub fn narrowness(focus: f32) -> f32 {
    focus * focus * 120.0
}

impl Tree {
    pub fn new(lights: &[Glow]) -> Tree {
        let mut t = Tree { nodes: vec![], place: vec![(0, 0); lights.len()] };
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
        self.nodes.push(Node { glow: Eight::new(&glows), child: [None; WIDE], above });
        for (k, g) in groups.into_iter().enumerate() {
            let here = (id, k as u32);
            self.nodes[id as usize].child[k] = Some(if let [one] = g[..] {
                self.place[one as usize] = here;
                Child::Light(one)
            } else {
                Child::Node(self.grow(lights, g, Some(here)))
            });
        }
        id
    }

    /// Look at the lights from `p`. Only light that comes from the side to
    /// which `n` points counts, unless `n` is zero.
    #[inline(always)]
    pub fn view(&self, p: V3, n: V3) -> View<'_> {
        let top = self.nodes.first().map_or(Weights { each: Fx8::zero(), sum: 0.0 }, |t| t.glow.weigh(p, n));
        View { tree: self, p, n, top }
    }
}

impl View<'_> {
    /// Rough illuminance with nothing in the way.
    pub fn total(&self) -> f32 {
        self.top.sum
    }

    /// Leave out light `i`, one of those that are far.
    pub fn without(mut self, i: u32) -> Self {
        let (node, k) = self.tree.place[i as usize];
        debug_assert_eq!(node, 0, "far lights stand at the top");
        let mut each = self.top.each.to_array();
        each[k as usize] = 0.0;
        self.top = Weights { each: Fx8::from_array(each), sum: each.iter().sum() };
        self
    }

    /// Colour of all light together, of luminance 1.
    pub fn tint(&self) -> V3 {
        let Some(top) = self.tree.nodes.first().filter(|_| self.top.sum > 0.0) else { return V3::ONE };
        let c = top.glow.tint * self.top.each;
        V3::new(c.x.sum(), c.y.sum(), c.z.sum()) / self.top.sum
    }

    /// A light chosen by `u`, and how likely that choice was.
    #[inline(always)]
    pub fn pick(&self, mut u: f32) -> Option<(u32, f32)> {
        let mut node = self.tree.nodes.first()?;
        let mut chance = 1.0;
        let mut below;
        let mut w = &self.top;
        loop {
            if w.sum <= 0.0 {
                return None;
            }
            let each = w.each.to_array();
            let mut x = u * w.sum;
            let mut k = WIDE;
            for (i, &e) in each.iter().enumerate().filter(|e| *e.1 > 0.0) {
                k = i;
                if x < e {
                    break;
                }
                x -= e;
            }
            chance *= each[k] / w.sum;
            match node.child[k]? {
                Child::Light(i) => return Some((i, chance)),
                Child::Node(i) => {
                    node = &self.tree.nodes[i as usize];
                    below = node.glow.weigh(self.p, self.n);
                    w = &below;
                    u = (x / each[k]).clamp(0.0, 0.999_999_9);
                }
            }
        }
    }

    /// How likely `pick` is to choose light `i`.
    #[inline(always)]
    pub fn chance(&self, i: u32) -> f32 {
        let mut chance = 1.0;
        let mut at = Some(self.tree.place[i as usize]);
        while let Some((node, k)) = at {
            let node = &self.tree.nodes[node as usize];
            let part = |w: &Weights| w.each.to_array()[k as usize] / w.sum.max(1e-30);
            chance *= if node.above.is_none() { part(&self.top) } else { part(&node.glow.weigh(self.p, self.n)) };
            at = node.above;
        }
        chance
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
    fn weigh(&self, p: V3, n: V3) -> Weights {
        let to = self.c - V3x8::splat(p) * self.near;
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
        if n != V3::ZERO {
            // Counts as long as any of it is above the horizon.
            w = w * ((to.dot(V3x8::splat(n)) + self.r) * inv).saturate();
        }
        Weights { each: w, sum: w.sum() }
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
            for (p, n) in [(v3(0.0, 0.0, 0.0), V3::Y), (v3(100.0, 190.0, -50.0), V3::ZERO)] {
                let view = tree.view(p, n);
                let sum: f32 = (0..lamps.len() as u32).map(|i| view.chance(i)).sum();
                assert!((sum - 1.0).abs() < 1e-3, "{count} lamps: {sum}");
                let fair: Vec<f32> = lamps.iter().map(|l| Eight::new(&[*l]).weigh(p, n).sum).collect();
                let all: f32 = fair.iter().sum();
                for _ in 0..200 {
                    let (i, chance) = view.pick(r.f()).unwrap();
                    assert!((view.chance(i) / chance - 1.0).abs() < 1e-3);
                    let fair = fair[i as usize] / all;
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
        assert_eq!(tree.view(V3::ZERO, V3::Y).chance(1), 0.0);
        assert!(tree.view(V3::ZERO, V3::ZERO).chance(1) > 0.99);
        assert!(tree.view(V3::ZERO, V3::Y).chance(2) > 0.99);
        assert!((tree.view(V3::ZERO, V3::Y).without(2).chance(0) - 1.0).abs() < 1e-6);
    }
}
