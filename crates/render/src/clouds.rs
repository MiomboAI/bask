//! Smoke, steam, vapour and flame, ready to be looked through.
//!
//! How dense a cloud is at a place may take a long expression to say, and rays
//! ask everywhere, again and again. So it is worked out once per frame on a
//! net about as fine as the picture. A ray then reads the net at a few places
//! only, which differ from sample to sample and fill the gaps between them.

use crate::frame::Settings;
use crate::matter::Sight;
use crate::media::{hg, hg_later, Scatter, Within};
use crate::view::View;
use em_base::{hash, par, Aabb, Fx8, V3x8, Xf, LANES, V3};
use em_field::{Input, Lattice, Program};
use em_geo::Ray;
use em_scene::{Density, Volume};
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
}

/// All clouds of a scene.
#[derive(Default)]
pub struct Clouds(Vec<Cloud>);

/// What a ray meets in a cloud.
pub struct Passage {
    /// Share of the light behind that gets through.
    pub trans: V3,
    /// Light of its own.
    pub emit: V3,
    /// A point that scatters light towards where the ray came from, chosen in
    /// proportion to how much of it.
    pub mote: Option<Scatter>,
}

impl Clouds {
    pub fn new(volumes: &[Volume], time: f32, view: &View, set: &Settings) -> Clouds {
        let points = ((set.w * set.h) as f32 * set.spp as f32 * EACH).clamp(POINTS[0], POINTS[1]);
        let net = |v: &Volume| match &v.density {
            Density::Lattice(l) => l.clone(),
            Density::Field(f) => {
                let nearest = v.inv.point(view.eye()).max(v.bounds.lo).min(v.bounds.hi);
                let pixel = view.pixel(v.inv.inverse().point(nearest)) * v.inv.mean_scale();
                let size = v.bounds.size();
                Arc::new(worked_out(f, &v.bounds, pixel.max((size.x * size.y * size.z / points).cbrt()), time))
            }
        };
        let cloud = |v: &Volume| Cloud {
            inv: v.inv,
            bounds: v.bounds,
            net: net(v),
            scatter: v.scatter,
            ext: v.scatter + v.absorb,
            emit: v.emit,
            g: v.g,
        };
        Clouds(volumes.iter().map(cloud).collect())
    }

    /// Follow a ray through each cloud. `seen` rays come from the lens; the
    /// numbers `u` place the steps and pick the mote.
    pub fn cross(&self, ray: &Ray, seen: bool, u: [f32; 2], mut met: impl FnMut(Passage)) {
        for (k, c) in (0..).zip(&self.0) {
            let passage = if seen { c.cross::<SEEN>(ray, k, u) } else { c.cross::<1>(ray, k, u) };
            passage.into_iter().for_each(&mut met);
        }
    }

    /// Dim a line of sight by the clouds on the way. The one that it starts in
    /// also sends light round about.
    pub fn dim(&self, s: &mut Sight) {
        for (k, c) in (0..).zip(&self.0) {
            let depth = c.march::<1>(&s.ray, hash::unit(s.seed)).map_or(0.0, |(_, rho)| rho[0].sum());
            let straight = c.ext.map(|e| (-e * depth).exp());
            s.left = s.left * match s.turned {
                Some((from, cos)) if from.cloud == k => straight + c.detours(depth, from.across, cos),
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
        let albedo = V3x8::splat(self.scatter / self.ext.max(V3::splat(1e-12)));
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
            gains[i] = reach * (V3x8::one() - stay) * albedo;
            let gain = gains[i].luma().to_array();
            upto[i] = from_fn(|l| {
                sum += gain[l];
                sum
            });
            let shine = reach * (V3x8::one() + stay) * (rho[i] * 0.5);
            emit += self.emit * V3::new(shine.x.sum(), shine.y.sum(), shine.z.sum());
        }
        // Those that scatter more have more numbers to themselves.
        let at = upto.as_flattened().iter().position(|s| *s > u[1] * sum);
        let mote = at.map(|k| {
            let gain = gains[k / LANES].lane(k % LANES);
            let p = ray.o + ray.d * t[k / LANES].lane(k % LANES);
            let within = Some(Within { cloud, across: depth });
            Scatter { p, weight: gain / gain.luma() * sum, g: self.g, within }
        });
        Some(Passage { trans: self.ext.map(|e| (-e * depth).exp()), emit, mote })
    }
}

/// The values of a density within `b`, at points `h` apart.
fn worked_out(f: &Program, b: &Aabb, h: f32, time: f32) -> Lattice {
    let n = (b.size() / h).map(|s| s.ceil().max(1.0) + 1.0);
    let n = [n.x as usize, n.y as usize, n.z as usize];
    let layer = |z: usize| {
        let at = |i: Input, k: usize| match i {
            Input::X | Input::Wx => b.lo.x + (k % n[0]) as f32 * h,
            Input::Y | Input::Wy => b.lo.y + (k / n[0]) as f32 * h,
            Input::Z | Input::Wz => b.lo.z + z as f32 * h,
            Input::Time => time,
            _ => 0.0,
        };
        f.eval(n[0] * n[1], at).swap_remove(0).into_iter().map(|v| v.max(0.0)).collect::<Vec<_>>()
    };
    Lattice::new(b.lo, h, n, par::map(n[2], layer).concat())
}
