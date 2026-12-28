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
    net: Arc<Lattice>,
    /// Per centimetre at density 1: what is scattered, what is taken out of a
    /// ray, and what is added to it.
    scatter: V3,
    ext: V3,
    emit: V3,
    g: f32,
    /// Place of its lamp among the lights, if it glows.
    lamp: Option<u32>,
}

/// All clouds of a scene.
pub struct Clouds {
    all: Vec<Cloud>,
    /// Lamps that shed the light of those that glow.
    pub lamps: Vec<Light>,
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
            let nearest = v.inv.point(view.eye()).max(v.bounds.lo).min(v.bounds.hi);
            let pixel = view.pixel(v.inv.inverse().point(nearest)) * v.inv.mean_scale();
            let size = v.bounds.size();
            let lamp = v.glow(time).map(|l| {
                lamps.push(l);
                (first + lamps.len() - 1) as u32
            });
            Cloud {
                inv: v.inv,
                bounds: v.bounds,
                net: v.density.on_net(&v.bounds, pixel.max((size.x * size.y * size.z / points).cbrt()), time),
                scatter: v.scatter,
                ext: v.scatter + v.absorb,
                emit: v.emit,
                g: v.g,
                lamp,
            }
        };
        Clouds { all: volumes.iter().map(cloud).collect(), lamps }
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Follow a ray through each cloud. `seen` rays come from the lens; the
    /// numbers `u` place the steps and pick the mote.
    pub fn cross(&self, ray: &Ray, seen: bool, u: [f32; 2], mut met: impl FnMut(Passage)) {
        for (k, c) in (0..).zip(&self.all) {
            let passage = if seen { c.cross::<SEEN>(ray, k, u) } else { c.cross::<1>(ray, k, u) };
            passage.into_iter().for_each(&mut met);
        }
    }

    /// Dim a line of sight by the clouds on the way. The one that it starts in
    /// also sends light round about; one that glows is no obstacle to its own
    /// lamp, which stands for how it looks from outside.
    pub fn dim(&self, s: &mut Sight) {
        for (k, c) in (0..).zip(&self.all).filter(|(_, c)| c.lamp.is_none_or(|own| s.goal != Goal::Lamp(own))) {
            let depth = c.march::<1>(&s.ray, hash::unit(s.seed)).map_or(0.0, |(_, rho)| rho[0].sum());
            let straight = c.ext.map(|e| (-e * depth).exp());
            s.left = s.left * match s.turned {
                Some((from, cos)) if from.of == Medium::Cloud(k) => straight + c.detours(depth, from.across, cos),
                _ => straight,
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
        V3::new(by(e.x, s.x), by(e.y, s.y), by(e.z, s.z)) / hg(self.g, cos)
    }

    /// `cloud` is the number of this one.
    fn cross<const N: usize>(&self, ray: &Ray, cloud: u32, u: [f32; 2]) -> Option<Passage> {
        let (t, rho) = self.march::<N>(ray, u[0])?;
        let ext = V3x8::splat(self.ext);
        // Of what a stretch keeps from behind, the share it scatters; and what
        // it sends out itself in its place.
        let held = self.ext.max(V3::splat(1e-12));
        let (albedo, own) = (V3x8::splat(self.scatter / held), self.emit / held);
        let (mut depth, mut emit, mut sum) = (0.0, V3::ZERO, 0.0);
        let mut gains = [V3x8::zero(); N];
        let mut upto = [[0.0; LANES]; N];
        for i in 0..N {
            let each = rho[i].to_array();
            let before = Fx8::from_array(from_fn(|l| {
                depth += each[l];
                depth - each[l]
            }));
            let (reach, stay) = ((ext * -before).exp(), (ext * -rho[i]).exp());
            let kept = reach * (V3x8::one() - stay);
            gains[i] = kept * albedo;
            let gain = gains[i].luma().to_array();
            upto[i] = from_fn(|l| {
                sum += gain[l];
                sum
            });
            emit += own * V3::new(kept.x.sum(), kept.y.sum(), kept.z.sum());
        }
        // Those that scatter more have more numbers to themselves.
        let at = upto.as_flattened().iter().position(|s| *s > u[1] * sum);
        let mote = at.map(|k| {
            let gain = gains[k / LANES].lane(k % LANES);
            let p = ray.o + ray.d * t[k / LANES].lane(k % LANES);
            let within = Some(Within { of: Medium::Cloud(cloud), across: depth, near: 0.0 });
            Scatter { p, weight: gain / gain.luma() * sum, phase: Phase::dust(self.g), within }
        });
        let (near, far) = (t[0].lane(0), t[N - 1].lane(LANES - 1));
        Some(Passage { near, far, trans: self.ext.map(|e| (-e * depth).exp()), emit, lamp: self.lamp, mote })
    }
}
