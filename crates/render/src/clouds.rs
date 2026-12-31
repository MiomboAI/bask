//! Smoke, steam, vapour and flame, ready to be looked through.
//!
//! What glows is a lamp as well. Paths come upon a flame by accident only, so
//! rough surfaces ask a ball in its place that sheds the same light; the lens
//! and narrow reflections see the flame as it is.
//!
//! How dense a cloud is at a place may take a long expression to say, and rays
//! ask everywhere, again and again. So it is worked out once per frame on a
//! net about as fine as the picture. A ray then reads the net at a few places
//! only, which differ from sample to sample and fill the gaps between them.

use crate::frame::Settings;
use crate::matter::{Goal, Sight};
use crate::media::{hg, hg_later, Medium, Phase, Scatter, Within};
use crate::view::View;
use em_base::{hash, Aabb, Fx8, V3x8, Xf, LANES, V3};
use em_field::Lattice;
use em_geo::Ray;
use em_scene::{Light, Volume};
use std::array::from_fn;
use std::sync::Arc;

/// Points of a net, fewest and most, and for each path of the picture: it
/// takes about a hundredth of the time that its path does.
const POINTS: [f32; 2] = [2e5, 1.6e7];
const EACH: f32 = 0.5;
/// Eights of places where the net is read on the way from the lens; one eight
/// is enough for all other ways.
const SEEN: usize = 3;

struct Cloud {
    /// From the world to the space of the net.
    inv: Xf,
    bounds: Aabb,
    /// Conservative world-space bounds for fast rejection before transforming rays.
    world_bounds: Aabb,
    net: Arc<Lattice>,
    /// Per centimetre at density 1: what is scattered, what is taken out of a
    /// ray, and what is added to it.
    scatter: V3,
    ext: V3,
    albedo: V3,
    own: V3,
    g: f32,
    gray_ext: bool,
    gray_scatter: bool,
    has_scatter: bool,
    has_emit: bool,
    /// Place of its lamp among the lights, if it glows.
    lamp: Option<u32>,
}

/// All clouds of a scene.
pub struct Clouds {
    all: Vec<Cloud>,
    /// Union of world-space bounds across all clouds.
    all_bounds: Aabb,
    /// Lamps that shed the light of those that glow.
    pub lamps: Vec<Light>,
}

/// True when `ray` crosses `b` between `0` and `ray.tmax`.
#[inline(always)]
fn hits_box(b: &Aabb, ray: &Ray) -> bool {
    let (near, far) = b.span(ray.o, ray.d);
    near.max(0.0) < far.min(ray.tmax)
}

/// What a ray meets in a cloud, between two distances.
pub struct Passage {
    pub near: f32,
    pub far: f32,
    /// Share of the light behind that gets through.
    pub trans: V3,
    /// Light of its own, and which lamp sheds the same.
    pub emit: V3,
    pub lamp: Option<u32>,
    /// A point that scatters light towards where the ray came from, chosen in
    /// proportion to how much of it.
    pub mote: Option<Scatter>,
}

impl Clouds {
    /// Lamps of clouds are numbered from `first`.
    pub fn new(volumes: &[Volume], first: usize, time: f32, view: &View, set: &Settings) -> Clouds {
        let points = (set.paths() as f32 * EACH).clamp(POINTS[0], POINTS[1]);
        let mut lamps = vec![];
        let cloud = |v: &Volume| {
            let to_world = v.inv.inverse();
            let nearest = v.inv.point(view.eye()).max(v.bounds.lo).min(v.bounds.hi);
            let pixel = view.pixel(to_world.point(nearest)) * v.inv.mean_scale();
            let size = v.bounds.size();
            let mut world_bounds = Aabb::EMPTY;
            for corner in v.bounds.corners() {
                world_bounds.grow(to_world.point(corner));
            }
            let pad = world_bounds.size().max_comp() * 1e-4 + 1e-4;
            world_bounds.lo = world_bounds.lo - V3::splat(pad);
            world_bounds.hi = world_bounds.hi + V3::splat(pad);
            let lamp = v.glow(time).map(|l| {
                lamps.push(l);
                (first + lamps.len() - 1) as u32
            });
            let ext = v.scatter + v.absorb;
            let held = ext.max(V3::splat(1e-12));
            Cloud {
                inv: v.inv,
                bounds: v.bounds,
                world_bounds,
                net: v.density.on_net(&v.bounds, pixel.max((size.x * size.y * size.z / points).cbrt()), time),
                scatter: v.scatter,
                ext,
                albedo: v.scatter / held,
                own: v.emit / held,
                g: v.g,
                gray_ext: ext.x == ext.y && ext.y == ext.z,
                gray_scatter: v.scatter.x == v.scatter.y && v.scatter.y == v.scatter.z,
                has_scatter: v.scatter.max_comp() > 0.0,
                has_emit: v.emit.max_comp() > 0.0,
                lamp,
            }
        };
        let all: Vec<Cloud> = volumes.iter().map(cloud).collect();
        let all_bounds = all.iter().fold(Aabb::EMPTY, |b, c| b.union(&c.world_bounds));
        Clouds { all, all_bounds, lamps }
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Follow a ray through each cloud. `seen` rays come from the lens; the
    /// numbers `u` place the steps and pick the mote.
    pub fn cross(&self, ray: &Ray, seen: bool, u: [f32; 2], mut met: impl FnMut(Passage)) {
        if self.all.is_empty() || !hits_box(&self.all_bounds, ray) {
            return;
        }
        for (k, c) in (0..).zip(&self.all) {
            if self.all.len() > 1 && !hits_box(&c.world_bounds, ray) {
                continue;
            }
            let passage = if seen { c.cross::<SEEN>(ray, k, u) } else { c.cross::<1>(ray, k, u) };
            passage.into_iter().for_each(&mut met);
        }
    }

    /// Dim a line of sight by the clouds on the way. The one that it starts in
    /// also sends light round about; one that glows is no obstacle to its own
    /// lamp, which stands for how it looks from outside.
    pub fn dim(&self, s: &mut Sight) {
        if self.all.is_empty() {
            return;
        }
        let in_cloud = s.turned.is_some_and(|(from, _)| matches!(from.of, Medium::Cloud(_)));
        if !in_cloud && !hits_box(&self.all_bounds, &s.ray) {
            return;
        }
        for (k, c) in (0..).zip(&self.all) {
            if c.lamp.is_some_and(|own| s.goal == Goal::Lamp(own)) {
                continue;
            }
            let inside = s.turned.filter(|(from, _)| from.of == Medium::Cloud(k));
            let hits = hits_box(&c.world_bounds, &s.ray);
            if !hits && inside.is_none() {
                continue;
            }
            let depth = if hits {
                c.march::<1>(&s.ray, hash::unit(s.seed)).map_or(0.0, |(_, rho)| rho[0].sum())
            } else {
                0.0
            };
            if depth <= 0.0 && inside.is_none() {
                continue;
            }
            let straight = if depth <= 0.0 {
                V3::ONE
            } else if c.gray_ext {
                V3::splat((-c.ext.x * depth).exp())
            } else {
                c.ext.map(|e| (-e * depth).exp())
            };
            s.left = s.left * match inside {
                Some((from, cos)) => straight + c.detours(depth, from.across, cos),
                None => straight,
            };
        }
    }
}

impl Cloud {
    /// Distances of places along a ray, by eights, and how much of the cloud
    /// it passes around each: density times length.
    #[inline(always)]
    fn march<const N: usize>(&self, ray: &Ray, jitter: f32) -> Option<([Fx8; N], [Fx8; N])> {
        // The direction keeps its length, so distances stay those of the world.
        let (o, d) = (self.inv.point(ray.o), self.inv.vector(ray.d));
        let (near, far) = self.bounds.span(o, d);
        let (near, far) = (near.max(0.0), far.min(ray.tmax));
        if near >= far {
            return None;
        }
        let spans = self.net.spans(o, d, near, far);
        if spans.is_empty() {
            return None;
        }
        let mut t = [[0.0; LANES]; N];
        let step = spans.divide(jitter, t.as_flattened_mut());
        let t = t.map(Fx8::from_array);
        let (o, d) = (V3x8::splat(o), V3x8::splat(d));
        Some((t, t.map(|t| self.net.sample(o.madd(d, t)) * step)))
    }

    /// Light that comes to a point by way of other parts of the cloud,
    /// relative to what would come straight from the lamp with no cloud.
    fn detours(&self, depth: f32, across: f32, cos: f32) -> V3 {
        let by = |ext: f32, scatter: f32| hg_later(self.g, cos, scatter / ext.max(1e-12), ext * depth, ext * across);
        let (e, s) = (self.ext, self.scatter);
        if self.gray_ext && self.gray_scatter {
            V3::splat(by(e.x, s.x) / hg(self.g, cos))
        } else {
            V3::new(by(e.x, s.x), by(e.y, s.y), by(e.z, s.z)) / hg(self.g, cos)
        }
    }

    /// `cloud` is the number of this one.
    fn cross<const N: usize>(&self, ray: &Ray, cloud: u32, u: [f32; 2]) -> Option<Passage> {
        let (t, rho) = self.march::<N>(ray, u[0])?;
        let (mut depth, mut emit, mut sum) = (0.0, V3::ZERO, 0.0);
        let mut gains = [V3x8::zero(); N];
        let mut upto = [[0.0; LANES]; N];
        if self.gray_ext {
            let e = self.ext.x;
            let albedo = V3x8::splat(self.albedo);
            let albedo_luma = self.albedo.luma();
            for i in 0..N {
                if !rho[i].gt(Fx8::zero()).any() {
                    upto[i] = [sum; LANES];
                    continue;
                }
                let each = rho[i].to_array();
                let before = Fx8::from_array(from_fn(|l| {
                    depth += each[l];
                    depth - each[l]
                }));
                let kept = (before * -e).exp() * (rho[i] * -e).exp().inv();
                if self.has_scatter {
                    gains[i] = albedo * kept;
                    let gain = (kept * albedo_luma).to_array();
                    upto[i] = from_fn(|l| {
                        sum += gain[l];
                        sum
                    });
                }
                if self.has_emit {
                    emit += self.own * kept.sum();
                }
            }
        } else {
            let ext = V3x8::splat(self.ext);
            let albedo = V3x8::splat(self.albedo);
            for i in 0..N {
                if !rho[i].gt(Fx8::zero()).any() {
                    upto[i] = [sum; LANES];
                    continue;
                }
                let each = rho[i].to_array();
                let before = Fx8::from_array(from_fn(|l| {
                    depth += each[l];
                    depth - each[l]
                }));
                let (reach, stay) = ((ext * -before).exp(), (ext * -rho[i]).exp());
                let kept = reach * (V3x8::one() - stay);
                if self.has_scatter {
                    gains[i] = kept * albedo;
                    let gain = gains[i].luma().to_array();
                    upto[i] = from_fn(|l| {
                        sum += gain[l];
                        sum
                    });
                }
                if self.has_emit {
                    emit += self.own * V3::new(kept.x.sum(), kept.y.sum(), kept.z.sum());
                }
            }
        }
        if depth <= 0.0 {
            return None;
        }
        let mote = if self.has_scatter && sum > 0.0 {
            // Those that scatter more have more numbers to themselves.
            let at = upto.as_flattened().iter().position(|s| *s > u[1] * sum);
            at.map(|k| {
                let gain = gains[k / LANES].lane(k % LANES);
                let p = ray.o + ray.d * t[k / LANES].lane(k % LANES);
                let within = Some(Within { of: Medium::Cloud(cloud), across: depth, near: 0.0 });
                Scatter { p, weight: gain / gain.luma() * sum, phase: Phase::dust(self.g), within }
            })
        } else {
            None
        };
        let trans = if self.gray_ext {
            V3::splat((-self.ext.x * depth).exp())
        } else {
            self.ext.map(|e| (-e * depth).exp())
        };
        let (near, far) = (t[0].lane(0), t[N - 1].lane(LANES - 1));
        Some(Passage { near, far, trans, emit, lamp: self.lamp, mote })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    fn puff(scatter: V3, absorb: V3, emit: V3) -> Clouds {
        const N: usize = 17;
        let h = 1.0;
        let lo = V3::splat(-8.0);
        let at = |i: usize| lo + v3((i % N) as f32, (i / N % N) as f32, (i / N / N) as f32) * h;
        let v = (0..N * N * N).map(|i| (1.0 - at(i).len() / 5.0).max(0.0)).collect();
        let net = Arc::new(Lattice::new(lo, h, [N; 3], v));
        let bounds = Aabb { lo, hi: V3::splat(8.0) };
        let inv = Xf::translate(v3(-10.0, -5.0, 0.0));
        let to_world = inv.inverse();
        let mut world_bounds = Aabb::EMPTY;
        for c in bounds.corners() {
            world_bounds.grow(to_world.point(c));
        }
        let ext = scatter + absorb;
        let held = ext.max(V3::splat(1e-12));
        let cloud = Cloud {
            inv,
            bounds,
            world_bounds,
            net,
            scatter,
            ext,
            albedo: scatter / held,
            own: emit / held,
            g: 0.4,
            gray_ext: ext.x == ext.y && ext.y == ext.z,
            gray_scatter: scatter.x == scatter.y && scatter.y == scatter.z,
            has_scatter: scatter.max_comp() > 0.0,
            has_emit: emit.max_comp() > 0.0,
            lamp: None,
        };
        Clouds { all_bounds: world_bounds, all: vec![cloud], lamps: vec![] }
    }

    /// Achromatic fast paths in `cross` and `dim` match the general RGB paths,
    /// empty rays produce no passage, and `dim` still adds in-cloud detours
    /// when a ray exits immediately into zero density.
    #[test]
    fn fast_paths_match_general_cloud_and_preserve_detours() {
        let gray = puff(V3::splat(0.12), V3::splat(0.03), v3(2.0, 1.0, 0.5));
        let mut rgb = puff(V3::splat(0.12), V3::splat(0.03), v3(2.0, 1.0, 0.5));
        rgb.all[0].gray_ext = false;
        rgb.all[0].gray_scatter = false;
        for y in [5.0, 7.0, 9.5, 11.5] {
            let ray = Ray { o: v3(10.0, y, 20.0), d: -V3::Z, tmin: 0.0, tmax: 100.0 };
            for seen in [false, true] {
                let (mut a, mut b) = (None, None);
                gray.cross(&ray, seen, [0.3, 0.6], |p| a = Some(p));
                rgb.cross(&ray, seen, [0.3, 0.6], |p| b = Some(p));
                match (a, b) {
                    (None, None) => {}
                    (Some(a), Some(b)) => {
                        assert!((a.trans - b.trans).len() < 1e-6);
                        assert!((a.emit - b.emit).len() < 1e-5);
                        assert!((a.mote.unwrap().weight - b.mote.unwrap().weight).len() < 1e-5);
                    }
                    _ => panic!("mismatch at y={y}"),
                }
            }
        }
        // A ray skirting the empty corner of the box yields no passage.
        let empty = Ray { o: v3(17.5, 12.5, 20.0), d: -V3::Z, tmin: 0.0, tmax: 100.0 };
        let mut count = 0;
        gray.cross(&empty, true, [0.2, 0.4], |_| count += 1);
        assert_eq!(count, 0);
        // A sight starting in cloud 0 that leaves immediately with zero depth
        // must still receive multiple-scattering detours.
        let mut s = Sight::to_light(v3(10.0, 5.0, 20.0), V3::Z, 100.0, Goal::Sun, 0.0, 9);
        s.turned = Some((Within { of: Medium::Cloud(0), across: 2.0, near: 0.0 }, 0.5));
        let mut s_rgb = Sight::to_light(v3(10.0, 5.0, 20.0), V3::Z, 100.0, Goal::Sun, 0.0, 9);
        s_rgb.turned = s.turned;
        gray.dim(&mut s);
        rgb.dim(&mut s_rgb);
        assert!(s.left.x > 1.0 && (s.left - s_rgb.left).len() < 1e-6, "{:?} vs {:?}", s.left, s_rgb.left);
    }
}
