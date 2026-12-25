//! The layered surface model, evaluated eight paths at a time.
//!
//! From the top down: a clear coat, a sheen of fibres, a microfacet interface
//! (metal or dielectric, reflecting and, for clear bodies, refracting), and a
//! diffuse body that can send light back, through, or inside. Layers are
//! coupled by directional albedo so no combination creates energy.
//!
//! Radiance is carried divided by the square of the refractive index, so
//! refraction needs no extra scale factor.

use crate::tables::Tables;
use em_base::{sampler, Fx8, Mx8, V3x8};
use std::f32::consts::{FRAC_1_PI, PI};

/// Shading inputs after textures have been evaluated.
#[derive(Copy, Clone, Debug)]
pub struct Surface {
    pub color: V3x8,
    pub rough: Fx8,
    pub metal: Fx8,
    pub spec: Fx8,
    pub ior: Fx8,
    pub aniso: Fx8,
    pub coat: Fx8,
    pub coat_rough: Fx8,
    pub sheen: Fx8,
    pub clear: Fx8,
    pub through: Fx8,
    pub film: Fx8,
    /// Thin sheet: transmission does not refract.
    pub thin: Mx8,
}

/// Below this width a lobe is treated as a perfect mirror.
const MIRROR: f32 = 1e-3;

#[inline(always)]
fn lambda(w: V3x8, ax: Fx8, ay: Fx8) -> Fx8 {
    let t = ((w.x * ax).sq() + (w.y * ay).sq()) / w.z.sq().max(Fx8::splat(1e-12));
    ((t + 1.0).sqrt() - 1.0) * 0.5
}
#[inline(always)]
pub fn ggx_g1(w: V3x8, ax: Fx8, ay: Fx8) -> Fx8 {
    (lambda(w, ax, ay) + 1.0).recip()
}
/// Height-correlated masking and shadowing.
#[inline(always)]
pub fn ggx_g2(o: V3x8, i: V3x8, ax: Fx8, ay: Fx8) -> Fx8 {
    (lambda(o, ax, ay) + lambda(i, ax, ay) + 1.0).recip()
}
#[inline(always)]
fn ggx_d(h: V3x8, ax: Fx8, ay: Fx8) -> Fx8 {
    let e = (h.x / ax).sq() + (h.y / ay).sq() + h.z.sq();
    (ax * ay * e.sq() * PI).max(Fx8::splat(1e-20)).recip()
}
/// Sample a visible microfacet normal (Dupuy and Benyoub 2023).
#[inline(always)]
pub fn ggx_sample(wo: V3x8, ax: Fx8, ay: Fx8, u: Fx8, v: Fx8) -> V3x8 {
    let s = V3x8::new(wo.x * ax, wo.y * ay, wo.z).norm();
    let z = v.inv().mul_add(s.z + 1.0, -s.z);
    let r = (Fx8::one() - z * z).saturate().sqrt();
    let (sp, cp) = (u * std::f32::consts::TAU).sin_cos();
    let h = V3x8::new(r * cp, r * sp, z) + s;
    V3x8::new(h.x * ax, h.y * ay, h.z.max(Fx8::splat(1e-6))).norm()
}

/// Unpolarised dielectric reflectance; `eta` = far index over near index.
#[inline(always)]
pub fn fresnel(cos: Fx8, eta: Fx8) -> Fx8 {
    let c = cos.abs();
    let g2 = eta * eta - 1.0 + c * c;
    let g = g2.max(Fx8::zero()).sqrt();
    let a = ((g - c) / (g + c)).sq();
    let b = ((c * (g + c) - 1.0) / (c * (g - c) + 1.0)).sq();
    let f = a * (b + 1.0) * 0.5;
    g2.le(Fx8::zero()).select(Fx8::one(), f)
}

#[inline(always)]
fn schlick(f0: V3x8, c: Fx8) -> V3x8 {
    let m = c.inv().saturate();
    let m5 = m.sq().sq() * m;
    f0 + (V3x8::one() - f0) * m5
}

/// Value of the BSDF times the cosine, split for the denoiser.
#[derive(Copy, Clone, Debug)]
pub struct Eval {
    pub diffuse: V3x8,
    pub glossy: V3x8,
    pub pdf: Fx8,
}

#[derive(Copy, Clone, Debug)]
pub struct Sample {
    /// World-space direction.
    pub wi: V3x8,
    /// Throughput multiplier: value * cosine / pdf.
    pub weight: V3x8,
    pub pdf: Fx8,
    /// Mirror-like: next-event estimation cannot see this path.
    pub mirror: Mx8,
    /// Continues on the far side of the surface.
    pub crossed: Mx8,
    /// Came from the diffuse body rather than an interface.
    pub diffuse: Mx8,
    pub valid: Mx8,
}

/// The surface model prepared for one set of outgoing directions.
#[derive(Copy, Clone)]
pub struct Bsdf {
    t: V3x8,
    b: V3x8,
    n: V3x8,
    wo: V3x8,
    ax: Fx8,
    ay: Fx8,
    ac: Fx8,
    f0: V3x8,
    metal: Fx8,
    spec: Fx8,
    /// Far index over near index.
    eta: Fx8,
    /// Multiple-scattering gain of the interface.
    gain: V3x8,
    cross_gain: Fx8,
    /// What reaches the interface under the coat and sheen.
    under: Fx8,
    /// Albedo of the diffuse body, already attenuated by everything above it.
    body: V3x8,
    clear: V3x8,
    through: Fx8,
    thin: Mx8,
    coat: Fx8,
    sheen: V3x8,
    /// Share of even light returned by body and sheen, and by the interfaces.
    albedo: (V3x8, V3x8),
    /// Lobe selection probabilities: coat, interface, body.
    p_coat: Fx8,
    p_face: Fx8,
    p_body: Fx8,
}

impl Bsdf {
    /// `n`: unit shading normal on the viewer's side. `t`: tangent for
    /// anisotropy. `wo`: unit direction to the viewer. `eta`: far index over
    /// near index for light crossing the surface away from the viewer.
    pub fn new(s: &Surface, n: V3x8, t: V3x8, wo: V3x8, eta: Fx8) -> Bsdf {
        let tab = Tables::get();
        // Keep the viewer above the bumped surface.
        let c = n.dot(wo);
        let lift = (Fx8::splat(0.02) - c).max(Fx8::zero());
        let n = n.madd(wo, lift).norm();
        let t = (t - n * t.dot(n)).norm();
        let (t0, _) = n.basis();
        let t = V3x8::select(t.len2().gt(Fx8::splat(0.5)), t, t0);
        let b = n.cross(t);
        let wo = V3x8::new(wo.dot(t), wo.dot(b), wo.dot(n).max(Fx8::splat(1e-3)));
        let mu = wo.z;

        let rough = s.rough.saturate();
        let alpha = rough.sq();
        let stretch = (Fx8::one() - s.aniso.saturate() * 0.9).sqrt();
        let floor = Fx8::splat(MIRROR * 0.5);
        let (ax, ay) = ((alpha / stretch).max(floor), (alpha * stretch).max(floor));

        // Under a varnish the lower interface sees light bent towards the normal.
        let r0 = ((s.ior - 1.0) / (s.ior + 1.0)).sq() * s.spec;
        let f0 = V3x8::mix(V3x8::gray(r0.saturate()), s.color, s.metal);
        let (sa, sb) = tab.lookup(mu, rough);
        // Dielectric grazing reflectance also scales with `spec`.
        let edge = s.metal.max(s.spec.saturate());
        let face = f0 * sa + V3x8::gray(sb * edge);
        let boost = (sa + sb).max(Fx8::splat(1e-3)).recip();
        let sheet = s.thin & s.clear.gt(Fx8::zero());
        let gain = V3x8::one() + f0 * (boost - 1.0);
        let face = face * gain;

        let (ca, cb) = tab.lookup(mu, s.coat_rough);
        let coat_alb = s.coat * (ca * 0.04 + cb);
        let sheen = V3x8::mix(V3x8::one(), s.color, Fx8::splat(0.5)) * (s.sheen * 0.35);
        let sheen_alb = sheen.max_comp() * mu.inv().sq() * mu.inv();
        let under = (Fx8::one() - coat_alb) * (Fx8::one() - sheen_alb).max(Fx8::zero());

        let pass = (V3x8::one() - face) * (Fx8::one() - s.metal);
        let body = s.color * pass * (s.clear.inv() * under);
        // Solids are tinted by what fills them; a sheet carries its own tint.
        let tint = V3x8::select(s.thin, s.color, V3x8::one());
        let clear = tint * (s.clear * (Fx8::one() - s.metal));
        let bare = face + (V3x8::one() - face) * clear;
        let albedo = (body + sheen * (mu.inv().sq() * mu.inv()), bare * under + V3x8::gray(coat_alb));

        let w_coat = coat_alb;
        let see = clear.luma().max(face.luma());
        let w_face = under * see.max(Fx8::splat(0.02));
        let w_body = body.luma() + sheen.luma() * 0.3;
        let sum = (w_coat + w_face + w_body).max(Fx8::splat(1e-6));
        Bsdf {
            t,
            b,
            n,
            wo,
            ax,
            ay,
            ac: s.coat_rough.sq().max(floor),
            f0,
            metal: s.metal,
            spec: s.spec,
            eta,
            // Both lobes of a sheet mirror each other, so one factor fits both.
            gain: V3x8::select(sheet, V3x8::gray(boost), gain),
            cross_gain: sheet.select(boost, Fx8::one()),
            under,
            body,
            clear,
            through: s.through,
            thin: s.thin,
            coat: s.coat,
            sheen,
            albedo,
            p_coat: w_coat / sum,
            p_face: w_face / sum,
            p_body: w_body / sum,
        }
    }

    /// Diffuse albedo of the body as seen from outside.
    pub fn body(&self) -> V3x8 {
        self.body
    }

    /// Brightness under even light, split like `Eval`. Light divided by it is
    /// free of the surface's own pattern.
    pub fn albedo(&self) -> (V3x8, V3x8) {
        self.albedo
    }

    /// A white matte surface: where subsurface light leaves the body.
    pub fn matte(n: V3x8) -> Bsdf {
        let (one, zero) = (Fx8::one(), Fx8::zero());
        let (t, b) = n.basis();
        Bsdf {
            t,
            b,
            n,
            wo: V3x8::splat(em_base::V3::Z),
            ax: one,
            ay: one,
            ac: one,
            f0: V3x8::zero(),
            metal: zero,
            spec: zero,
            eta: one,
            gain: V3x8::one(),
            cross_gain: one,
            under: one,
            body: V3x8::one(),
            clear: V3x8::zero(),
            through: zero,
            thin: Mx8::splat(false),
            coat: zero,
            sheen: V3x8::zero(),
            albedo: (V3x8::one(), V3x8::zero()),
            p_coat: zero,
            p_face: zero,
            p_body: one,
        }
    }

    /// Lane-wise choice between two prepared surfaces.
    pub fn select(m: Mx8, a: &Bsdf, b: &Bsdf) -> Bsdf {
        let v = |x: V3x8, y: V3x8| V3x8::select(m, x, y);
        let f = |x: Fx8, y: Fx8| m.select(x, y);
        Bsdf {
            t: v(a.t, b.t),
            b: v(a.b, b.b),
            n: v(a.n, b.n),
            wo: v(a.wo, b.wo),
            ax: f(a.ax, b.ax),
            ay: f(a.ay, b.ay),
            ac: f(a.ac, b.ac),
            f0: v(a.f0, b.f0),
            metal: f(a.metal, b.metal),
            spec: f(a.spec, b.spec),
            eta: f(a.eta, b.eta),
            gain: v(a.gain, b.gain),
            cross_gain: f(a.cross_gain, b.cross_gain),
            under: f(a.under, b.under),
            body: v(a.body, b.body),
            clear: v(a.clear, b.clear),
            through: f(a.through, b.through),
            thin: (m & a.thin) | (!m & b.thin),
            coat: f(a.coat, b.coat),
            sheen: v(a.sheen, b.sheen),
            albedo: (v(a.albedo.0, b.albedo.0), v(a.albedo.1, b.albedo.1)),
            p_coat: f(a.p_coat, b.p_coat),
            p_face: f(a.p_face, b.p_face),
            p_body: f(a.p_body, b.p_body),
        }
    }

    /// Scale the diffuse body, keeping the lobe probabilities.
    pub fn dim_body(&mut self, k: Fx8) {
        self.body = self.body * k;
    }

    /// Probability that `sample` picks the diffuse body.
    pub fn p_body(&self) -> Fx8 {
        self.p_body
    }

    /// Lanes that act as a perfect mirror or window: no diffuse body and no
    /// lobe wide enough for light sampling.
    pub fn is_pure_mirror(&self) -> Mx8 {
        let bare = self.body.max_comp().lt(Fx8::splat(1e-4));
        bare & self.mirror_face() & (self.coat.le(Fx8::zero()) | self.mirror_coat())
    }
    pub fn normal(&self) -> V3x8 {
        self.n
    }

    #[inline(always)]
    fn mirror_face(&self) -> Mx8 {
        self.ax.max(self.ay).lt(Fx8::splat(MIRROR))
    }
    #[inline(always)]
    fn mirror_coat(&self) -> Mx8 {
        self.ac.lt(Fx8::splat(MIRROR))
    }

    /// Interface reflectance at half-vector cosine `c`, with multiple-scatter gain.
    #[inline(always)]
    fn reflectance(&self, c: Fx8) -> V3x8 {
        let metal = schlick(self.f0, c);
        let diel = V3x8::gray(fresnel(c, self.eta) * self.spec.min(Fx8::one()));
        let r = V3x8::mix(diel, metal, self.metal);
        // A thin sheet reflects from both faces.
        let two = V3x8::gray(diel.x * 2.0 / (diel.x + 1.0));
        let sheet = self.thin & self.clear.max_comp().gt(Fx8::zero());
        V3x8::select(sheet, two, r)
    }

    /// Chance that the interface lobe reflects rather than transmits at `c`.
    #[inline(always)]
    fn p_reflect(&self, r: V3x8) -> Fx8 {
        let f = r.luma();
        let t = f.inv().max(Fx8::zero()) * self.clear.luma();
        (f / (f + t).max(Fx8::splat(1e-8))).clamp(0.0, 1.0)
    }

    #[inline(always)]
    fn coat_reflectance(&self, c: Fx8) -> Fx8 {
        self.coat * schlick(V3x8::gray(Fx8::splat(0.04)), c).x
    }

    /// Evaluate all lobes with finite width for world direction `wi`.
    pub fn eval(&self, wi: V3x8) -> Eval {
        let zero = Fx8::zero();
        let wi = V3x8::new(wi.dot(self.t), wi.dot(self.b), wi.dot(self.n));
        let up = wi.z.gt(zero);
        let cos = wi.z.abs();
        let wo = self.wo;
        let mut out = Eval { diffuse: V3x8::zero(), glossy: V3x8::zero(), pdf: zero };

        // Diffuse body: reflected above, transmitted below.
        let share = up.select(self.through.inv(), self.through);
        out.diffuse = self.body * (share * cos * FRAC_1_PI);
        out.pdf = self.p_body * share * cos * FRAC_1_PI;

        // Sheen: inverted gaussian-like lobe that peaks at grazing half-vectors.
        if self.sheen.x.gt(zero).any() {
            let h = (wo + wi).norm();
            let s = (Fx8::one() - h.z * h.z).max(zero).sqrt();
            let d = s * s * s * (5.0 * 0.5 * FRAC_1_PI);
            let vis = ((wo.z + cos - wo.z * cos) * 4.0).max(Fx8::splat(1e-4)).recip();
            out.diffuse += self.sheen * up.select(d * vis * cos, zero);
        }

        // Interface reflection (and thin-sheet transmission, its mirror image).
        let wide = !self.mirror_face();
        if wide.any() {
            let flip = V3x8::new(wi.x, wi.y, cos);
            let sheet = self.thin & self.clear.max_comp().gt(zero);
            let on = wide & (up | sheet);
            let h = (wo + flip).norm();
            let c = wo.dot(h).max(zero);
            let d = ggx_d(h, self.ax, self.ay);
            let r = self.reflectance(c);
            let pr = self.p_reflect(r);
            let base = d * ggx_g2(wo, flip, self.ax, self.ay) / (wo.z * 4.0);
            let f = V3x8::select(up, r * self.gain, (V3x8::one() - r) * self.clear * self.cross_gain);
            let pdf = d * ggx_g1(wo, self.ax, self.ay) / (wo.z * 4.0) * up.select(pr, pr.inv());
            out.glossy += V3x8::select(on, f * (base * self.under), V3x8::zero());
            out.pdf += on.select(pdf * self.p_face, zero);

            // Refraction through a rough solid boundary.
            let solid = wide & !up & !self.thin & self.clear.max_comp().gt(zero);
            if solid.any() {
                let h = -(wo + wi * self.eta).norm();
                let h = V3x8::select(h.z.lt(zero), -h, h);
                let (co, ci) = (wo.dot(h), wi.dot(h));
                let ok = solid & co.gt(zero) & ci.lt(zero);
                let r = self.reflectance(co);
                let pr = self.p_reflect(r);
                let den = (co + self.eta * ci).sq().max(Fx8::splat(1e-10));
                let jac = self.eta.sq() * ci.abs() / den;
                let d = ggx_d(h, self.ax, self.ay);
                let k = co * jac * d / wo.z;
                let below = V3x8::new(wi.x, wi.y, cos);
                let f = (V3x8::one() - r) * self.clear * (k * ggx_g2(wo, below, self.ax, self.ay));
                let pdf = k * ggx_g1(wo, self.ax, self.ay) * pr.inv();
                out.glossy += V3x8::select(ok, f * self.under, V3x8::zero());
                out.pdf += ok.select(pdf * self.p_face, zero);
            }
        }

        // Clear coat.
        let on = up & self.coat.gt(zero) & !self.mirror_coat();
        if on.any() {
            let h = (wo + wi).norm();
            let c = wo.dot(h).max(zero);
            let d = ggx_d(h, self.ac, self.ac);
            let k = d / (wo.z * 4.0);
            let f = self.coat_reflectance(c) * k * ggx_g2(wo, wi, self.ac, self.ac);
            out.glossy += V3x8::gray(on.select(f, zero));
            out.pdf += on.select(k * ggx_g1(wo, self.ac, self.ac) * self.p_coat, zero);
        }
        out
    }

    /// Choose a direction. `u` picks the lobe, `(v, w)` the direction.
    pub fn sample(&self, u: Fx8, v: Fx8, w: Fx8) -> Sample {
        let zero = Fx8::zero();
        let wo = self.wo;
        let (body, u) = sampler::split(u, self.p_body);
        let (coat, u) = sampler::split(u, self.p_coat / (self.p_coat + self.p_face).max(Fx8::splat(1e-8)));
        let coat = coat & !body;
        let face = !(body | coat);

        // Body.
        let far = u.lt(self.through);
        let d = sampler::cosine(v, w);
        let dir_body = V3x8::new(d.x, d.y, far.select(-d.z, d.z));

        // Microfacet normal of whichever interface was picked.
        let ax = coat.select(self.ac, self.ax);
        let ay = coat.select(self.ac, self.ay);
        let smooth = (coat & self.mirror_coat()) | (face & self.mirror_face());
        let h = ggx_sample(wo, ax, ay, v, w);
        let h = V3x8::select(smooth, V3x8::splat(em_base::V3::Z), h);
        let c = wo.dot(h).max(zero);
        let r = self.reflectance(c);
        let pr = self.p_reflect(r);
        let cross = face & !u.lt(pr);
        let mirrored = wo.reflect(h);
        // Refraction about h.
        let ie = self.eta.recip();
        let k = (Fx8::one() - ie.sq() * (Fx8::one() - c * c)).max(zero).sqrt();
        let bent = h * (ie * c - k) - wo * ie;
        let sheet = V3x8::new(mirrored.x, mirrored.y, -mirrored.z);
        let crossed_dir = V3x8::select(self.thin, sheet, bent);
        let dir_face = V3x8::select(cross, crossed_dir, mirrored);

        let local = V3x8::select(body, dir_body, dir_face);
        let wi = (self.t * local.x + self.b * local.y + self.n * local.z).norm();
        let below = local.z.lt(zero);
        let crossed = (body & far) | cross;

        // Mirror lobes carry their own weight; everything else is evaluated.
        let e = self.eval(wi);
        let f = e.diffuse + e.glossy;
        let weight = f / e.pdf.max(Fx8::splat(1e-12));
        let coat_w = V3x8::gray(self.coat_reflectance(c) / self.p_coat.max(Fx8::splat(1e-8)));
        let refl_w = r * self.gain * (self.under / (self.p_face * pr).max(Fx8::splat(1e-8)));
        let cross_w = (V3x8::one() - r) * self.clear * (self.under / (self.p_face * pr.inv()).max(Fx8::splat(1e-8)));
        let mirror_w = V3x8::select(coat, coat_w, V3x8::select(cross, cross_w, refl_w));
        let weight = V3x8::select(smooth, mirror_w, weight);
        let valid = below.bits() ^ crossed.bits();
        let ok = (smooth | e.pdf.gt(Fx8::splat(1e-10))) & weight.max_comp().is_finite();
        let side = mask_from_bits(!valid);
        Sample {
            wi,
            weight,
            pdf: e.pdf,
            mirror: smooth,
            crossed,
            diffuse: body,
            valid: ok & side,
        }
    }
}

#[inline(always)]
fn mask_from_bits(b: u32) -> Mx8 {
    use em_base::Ix8;
    let k = Ix8::from_array([1, 2, 4, 8, 16, 32, 64, 128]);
    (Ix8::splat(b as i32) & k).eq(k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{sampler::Sampler8, v3, Ix8, V3};

    fn surface() -> Surface {
        let k = Fx8::splat;
        Surface {
            color: V3x8::one(),
            rough: k(0.5),
            metal: k(0.0),
            spec: k(1.0),
            ior: k(1.5),
            aniso: k(0.0),
            coat: k(0.0),
            coat_rough: k(0.1),
            sheen: k(0.0),
            clear: k(0.0),
            through: k(0.0),
            film: k(0.0),
            thin: Mx8::splat(false),
        }
    }

    /// Mean throughput of sampled directions (a furnace test) and the same
    /// integral estimated by uniform sampling of `eval`.
    fn albedo(s: &Surface, mu: f32, eta: f32) -> (f32, f32) {
        let n = V3x8::splat(V3::Z);
        let wo = V3x8::splat(v3((1.0 - mu * mu).sqrt(), 0.0, mu));
        let b = Bsdf::new(s, n, V3x8::splat(V3::X), wo, Fx8::splat(eta));
        let (mut a, mut e) = (0.0, 0.0);
        const G: i32 = 4096;
        for k in 0..G {
            let q = Sampler8 { seed: Ix8::splat(9), index: Ix8::from_array(std::array::from_fn(|i| k * 8 + i as i32)) };
            let (u, _) = q.get2(0);
            let (v, w) = q.get2(1);
            let r = b.sample(u, v, w);
            a += r.valid.select(r.weight.x, Fx8::zero()).sum();
            let (x, y) = q.get2(2);
            let d = sampler::cone(x, y, Fx8::splat(-1.0));
            let f = b.eval(d);
            e += (f.diffuse.x + f.glossy.x).sum() * 4.0 * PI;
        }
        (a / (G * 8) as f32, e / (G * 8) as f32)
    }

    #[test]
    fn layers_conserve_energy_and_sampling_matches_evaluation() {
        for mu in [0.15, 0.5, 0.95] {
            for rough in [0.25, 0.5, 1.0] {
                for (name, metal, coat, clear, thin, eta) in [
                    ("plastic", 0.0, 0.0, 0.0, false, 1.5),
                    ("metal", 1.0, 0.0, 0.0, false, 1.5),
                    ("lacquer", 0.0, 1.0, 0.0, false, 1.5),
                    ("glass in", 0.0, 0.0, 1.0, false, 1.5),
                    ("glass out", 0.0, 0.0, 1.0, false, 1.0 / 1.5),
                    ("sheet", 0.0, 0.0, 1.0, true, 1.5),
                ] {
                    let k = Fx8::splat;
                    let s = Surface {
                        rough: k(rough),
                        metal: k(metal),
                        coat: k(coat),
                        coat_rough: k(0.4),
                        clear: k(clear),
                        thin: Mx8::splat(thin),
                        ..surface()
                    };
                    let (a, e) = albedo(&s, mu, eta);
                    // Rough glass loses light between facets and the model does
                    // not return it yet: up to half at roughness 1.
                    let floor = if clear > 0.0 { 1.0 - 0.6 * rough } else { 0.8 };
                    assert!(a < 1.06 && a > floor, "{name} mu {mu} rough {rough}: albedo {a}");
                    // Uniform directions are too sparse to integrate tight lobes.
                    let tol = if rough < 0.5 { 0.2 } else { 0.05 };
                    assert!((a - e).abs() < tol, "{name} mu {mu} rough {rough}: sampled {a} evaluated {e}");
                }
            }
        }
    }

    #[test]
    fn smooth_glass_splits_by_fresnel() {
        let s = Surface { rough: Fx8::zero(), clear: Fx8::one(), ..surface() };
        let (a, _) = albedo(&s, 0.8, 1.5);
        assert!((a - 1.0).abs() < 0.01, "{a}");
        // Beyond the critical angle everything reflects.
        let (a, _) = albedo(&s, 0.3, 1.0 / 1.5);
        assert!((a - 1.0).abs() < 0.01, "{a}");
    }
}
