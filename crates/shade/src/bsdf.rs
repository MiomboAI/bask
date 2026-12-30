//! The layered surface model, evaluated eight paths at a time.
//!
//! From the top down: a clear coat, a fuzz of fibres, a microfacet interface
//! (metal or dielectric, reflecting and, for clear bodies, refracting), and a
//! matte body that can send light back, through, or inside. Layers are
//! coupled by directional albedo so no combination creates energy.
//!
//! Radiance is carried divided by the square of the refractive index, so
//! refraction needs no extra scale factor.

mod glint;

use crate::diffuse::Matte;
use crate::fresnel::{self, Ground, Metal};
use crate::microfacet as facet;
use crate::{fuzz, Tables};
use em_base::{sampler, Fx8, Mx8, V3x8, V3};
use std::f32::consts::FRAC_1_PI;

/// Shading inputs after textures have been evaluated.
#[derive(Copy, Clone, Debug)]
pub struct Surface {
    pub color: V3x8,
    /// Roughness of the interface, which shapes the highlight, and of the
    /// matte body under it. They are the same thing in nature, but only the
    /// highlight has a skirt: a rougher body is a darker one from the side.
    pub rough: Fx8,
    pub body_rough: Fx8,
    /// Share of the highlight that belongs to its wide skirt.
    pub haze: Fx8,
    pub metal: Fx8,
    /// Reflectance of the metal near its rim, relative to Schlick's curve.
    pub rim: V3x8,
    pub spec: Fx8,
    pub aniso: Fx8,
    pub coat: Fx8,
    pub coat_rough: Fx8,
    /// GGX width that every highlight has at least, unless it is a mirror. That
    /// spreads the light but takes none away: a surface that rough would
    /// reflect less of what comes in at a low angle.
    pub blur: Fx8,
    pub sheen: Fx8,
    pub clear: Fx8,
    pub through: Fx8,
    /// Thickness of an interference film, nm.
    pub film: Fx8,
    /// Thin sheet: transmission does not refract.
    pub thin: Mx8,
}

impl Surface {
    /// Real polish leaves a sharp highlight with a wide faint skirt: measured
    /// metals and glazes need two lobes, one about .35 rougher. Each path sees
    /// one of the two, chosen by `u`, so the pair costs nothing extra.
    #[inline(always)]
    pub fn pick_lobe(&mut self, u: Fx8) {
        let wide = u.lt(self.haze);
        let spread = |r: Fx8| wide.select(r + r.inv() * 0.35, r);
        (self.rough, self.coat_rough) = (spread(self.rough), spread(self.coat_rough));
    }

    /// How many numbers decide what comes out of the body under the interface.
    pub const BODY: usize = 13;

    /// These numbers for lane `l`.
    pub fn body(&self, l: usize) -> [f32; Self::BODY] {
        let c = self.color.lane(l);
        let one = [self.rough, self.body_rough, self.metal, self.spec, self.coat, self.coat_rough, self.sheen, self.clear, self.through, self.film];
        std::array::from_fn(|k| if k < 3 { c[k] } else { one[k - 3].lane(l) })
    }

    /// Surfaces with such bodies. What else there is to them is not known.
    pub fn of_bodies([r, g, b, rough, body_rough, metal, spec, coat, coat_rough, sheen, clear, through, film]: [Fx8; Self::BODY]) -> Surface {
        let zero = Fx8::zero();
        Surface {
            color: V3x8::new(r, g, b),
            rough,
            body_rough,
            haze: zero,
            metal,
            rim: V3x8::one(),
            spec,
            aniso: zero,
            coat,
            coat_rough,
            blur: zero,
            sheen,
            clear,
            through,
            film,
            thin: Mx8::splat(false),
        }
    }
}

/// Least chance of looking at what a clear sheet reflects. It is little of a
/// window, but still brighter than most things behind the pane. A solid has
/// more surfaces, and each would add a chance of its own.
const GLANCE: f32 = 0.125;
/// Below this width a lobe is treated as a perfect mirror.
const MIRROR: f32 = 1e-3;
/// Below this width what a surface reflects is easier to recognise than the
/// surface itself.
const SHARP: f32 = 0.02;
/// Index of interference films: soap, oil and varnish on dielectrics, oxide
/// on metals.
const FILM: f32 = 1.4;
const OXIDE: f32 = 2.2;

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
    /// The share of it that the body has, whichever lobe was picked.
    pub body: V3x8,
    pub pdf: Fx8,
    /// GGX width of the lobe that was picked: 0 for a mirror, 1 for the body.
    pub width: Fx8,
    /// Mirror-like: next-event estimation cannot see this path.
    pub mirror: Mx8,
    /// Continues on the far side of the surface.
    pub crossed: Mx8,
    /// Came from the diffuse body rather than an interface.
    pub diffuse: Mx8,
    pub valid: Mx8,
}

/// What a surface makes of light, roughly, by where it comes from.
#[derive(Copy, Clone, Debug)]
pub struct Outline {
    /// Shares that body and gloss send on. Mirrors have no gloss: nobody can
    /// ask for their light.
    pub body: Fx8,
    pub gloss: Fx8,
    /// Direction of what the gloss mirrors, and the GGX width of its lobe.
    pub mirrors: V3x8,
    pub width: Fx8,
}

impl Sample {
    /// Lane by lane one or the other.
    pub fn select(m: Mx8, a: &Sample, b: &Sample) -> Sample {
        let either = |a: Mx8, b: Mx8| (m & a) | (!m & b);
        Sample {
            wi: V3x8::select(m, a.wi, b.wi),
            weight: V3x8::select(m, a.weight, b.weight),
            body: V3x8::select(m, a.body, b.body),
            pdf: m.select(a.pdf, b.pdf),
            width: m.select(a.width, b.width),
            mirror: either(a.mirror, b.mirror),
            crossed: either(a.crossed, b.crossed),
            diffuse: either(a.diffuse, b.diffuse),
            valid: either(a.valid, b.valid),
        }
    }
}

/// How much the interface under the coat reflects, by angle.
#[derive(Copy, Clone)]
struct Interface {
    curve: Metal,
    metal: Fx8,
    spec: Fx8,
    film: Fx8,
    /// Far index over near index.
    eta: Fx8,
    /// Seen through, with a second face right behind the first.
    sheet: Mx8,
}

impl Interface {
    /// Reflectance at half-vector cosine `c`.
    #[inline(always)]
    fn at(&self, c: Fx8) -> V3x8 {
        let f = fresnel::dielectric(c, self.eta);
        // Beyond the critical angle nothing gets through, however dim the
        // interface was made.
        let trapped = f.ge(Fx8::one());
        let one_face = trapped.select(f, f * self.spec);
        // A thin sheet reflects from both faces.
        let dielectric = self.sheet.select(one_face * 2.0 / (one_face + 1.0), one_face);
        let metal = self.curve.at(c);
        let bare = V3x8::mix(V3x8::gray(dielectric), metal, self.metal);
        let filmed = self.film.gt(Fx8::zero());
        if !filmed.any() {
            return bare;
        }
        // A film with nothing but air behind it is a bubble.
        let behind = self.sheet.select(Fx8::one(), self.eta);
        let on_clear = fresnel::film(c, self.film, FILM, Ground::Clear(behind)) * trapped.select(f, self.spec);
        let on_metal = fresnel::film(c, self.film, OXIDE, Ground::Metal(metal));
        V3x8::select(filmed, V3x8::mix(on_clear, on_metal, self.metal), bare)
    }

    #[inline(always)]
    fn select(m: Mx8, a: &Interface, b: &Interface) -> Interface {
        let f = |x: Fx8, y: Fx8| m.select(x, y);
        Interface {
            curve: Metal::select(m, &a.curve, &b.curve),
            metal: f(a.metal, b.metal),
            spec: f(a.spec, b.spec),
            film: f(a.film, b.film),
            eta: f(a.eta, b.eta),
            sheet: (m & a.sheet) | (!m & b.sheet),
        }
    }
}

/// The surface model prepared for one set of outgoing directions.
#[derive(Copy, Clone)]
pub struct Bsdf {
    t: V3x8,
    b: V3x8,
    n: V3x8,
    wo: V3x8,
    /// Widths of the interface lobe and of the coat's.
    ax: Fx8,
    ay: Fx8,
    ac: Fx8,
    face: Interface,
    /// Multiple-scattering gain of light reflected and let through.
    gain: V3x8,
    cross_gain: Fx8,
    /// What reaches the interface under the coat and fuzz.
    under: Fx8,
    matte: Matte,
    /// Share of the light that gets in and out of the body through all layers.
    pass: V3x8,
    clear: V3x8,
    through: Fx8,
    thin: Mx8,
    /// Covered share of the surface, with the gain of the coat's lobe, and
    /// normal reflectance of the coat.
    coat: Fx8,
    coat_f0: Fx8,
    fuzz: V3x8,
    /// Share of even light returned by body and fuzz, and by the interfaces.
    albedo: (V3x8, V3x8),
    /// Lobe selection probabilities: coat, interface, body.
    p_coat: Fx8,
    p_face: Fx8,
    p_body: Fx8,
}

impl Bsdf {
    /// `n`: unit shading normal on the viewer's side. `t`: the way brushed
    /// scratches run. `wo`: unit direction to the viewer. `eta`: far index over
    /// near index for light crossing the surface away from the viewer.
    pub fn new(s: &Surface, n: V3x8, t: V3x8, wo: V3x8, eta: Fx8) -> Bsdf {
        let tab = Tables::get();
        let (zero, one, tiny) = (Fx8::zero(), Fx8::one(), Fx8::splat(1e-6));
        // Keep the viewer above the bumped surface.
        let c = n.dot(wo);
        let lift = (Fx8::splat(0.02) - c).max(zero);
        let n = n.madd(wo, lift).norm();
        let t = (t - n * t.dot(n)).norm();
        let (t0, _) = n.basis();
        let t = V3x8::select(t.len2().gt(Fx8::splat(0.5)), t, t0);
        let b = n.cross(t);
        let wo = V3x8::new(wo.dot(t), wo.dot(b), wo.dot(n).max(Fx8::splat(1e-3)));
        let mu = wo.z;

        let rough = s.rough.saturate();
        let alpha = rough.sq();
        // At most some thirty times as wide across them as along, as in the
        // groove of a record.
        let stretch = (one - s.aniso.saturate() * 0.97).sqrt();
        let floor = Fx8::splat(MIRROR * 0.5);
        // Scratches run along `t`: along them the surface is smooth, across
        // them its slopes spread the light, at most as far as roughness 1.
        let (ax, ay) = ((alpha * stretch).max(floor), (alpha / stretch).max(floor).min(one));
        // The tables know round facets: ask them for the mean width.
        let rough = rough.min((ax * ay).sqrt().sqrt());
        // Blurred lobes are wider than the surface makes them and send back as
        // much. So the tables are asked twice: for the true width, which tells
        // how much that is, and for that of the lobe.
        let spread = |a: Fx8| a.lt(Fx8::splat(MIRROR)).select(a, a.max(s.blur));
        let (ax, ay, ac) = (spread(ax), spread(ay), spread(s.coat_rough.saturate().sq().max(floor)));
        let blurred = s.blur.gt(zero).any();
        let terms = |rough: Fx8, lobe: Fx8| {
            let own = tab.interface(mu, rough);
            (own, if blurred { tab.interface(mu, lobe) } else { own })
        };
        let lobe = if blurred { (ax * ay).sqrt().sqrt() } else { rough };

        // A coat of .5 is a film of water, 1 is glaze or varnish; thinner
        // ones cover only part of the surface.
        let coat = (s.coat * 2.0).saturate();
        let coat_f0 = s.coat.clamp(0.5, 1.0) * 0.04;
        let (coat_albedo, coat_gain) = if coat.gt(zero).any() {
            let (own, wide) = terms(s.coat_rough, ac.sqrt());
            let own = own.0 * coat_f0 + own.1;
            (coat * own, own / (wide.0 * coat_f0 + wide.1).max(tiny))
        } else {
            (zero, one)
        };
        let (fuzz, fuzz_seen) = if s.sheen.gt(zero).any() {
            // Fibres show their colour more purely and lighter than the pile.
            let tint = V3x8::new(s.color.x.sqrt(), s.color.y.sqrt(), s.color.z.sqrt());
            let c = tint * (s.sheen.saturate() * coat_albedo.inv());
            (c, c * tab.fuzz(mu))
        } else {
            (V3x8::zero(), V3x8::zero())
        };
        let under = coat_albedo.inv() * fuzz_seen.max_comp().inv().max(zero);

        // Under a coat of similar index the interface of the body vanishes.
        let spec = s.spec.saturate() * (one - coat * 0.9);
        let open = s.clear * s.metal.inv();
        let interface = Interface {
            curve: Metal::new(s.color, s.rim),
            metal: s.metal,
            spec,
            film: s.film,
            eta,
            sheet: s.thin & open.gt(zero),
        };
        let (own, wide) = terms(rough, lobe);
        let r0 = ((eta - 1.0) / (eta + 1.0)).sq() * spec;
        let f0 = V3x8::mix(V3x8::gray(r0), s.color, s.metal);
        // Dielectric grazing reflectance also scales with `spec`. What a film
        // reflects follows no simple curve, so it is looked up at this angle.
        let filmed = s.film.gt(zero);
        let f0 = if filmed.any() { V3x8::select(filmed, interface.at(mu), f0) } else { f0 };
        let edge = filmed.select(zero, s.metal.max(spec));
        let once = |(a, b): (Fx8, Fx8)| f0 * (a + filmed.select(b, zero)) + V3x8::gray(b * edge);
        let boost = |(a, b): (Fx8, Fx8)| (a + b).max(Fx8::splat(1e-3)).recip();
        let face = once(own) * (V3x8::one() + f0 * (boost(own) - 1.0));
        // Without gloss it is one, for light that is trapped underneath.
        let nil = V3x8::gray(tiny);
        let mut gain = (face + nil) / (once(wide) + nil);
        let mut cross_gain = one;

        // Solids are tinted by what fills them; a sheet carries its own tint.
        let tint = V3x8::select(s.thin, s.color, V3x8::one());
        let clear = tint * open;
        if open.gt(zero).any() {
            // Both lobes of a sheet mirror each other, so one factor fits
            // both; through a solid they share what is left of the light.
            let solid = tab.clear(mu, lobe, eta).recip();
            let k = s.thin.select(boost(wide), solid);
            gain = V3x8::mix(gain, V3x8::gray(k), open);
            cross_gain = k;
        }

        let pass = (V3x8::one() - face) * ((s.metal.inv() - open) * under);
        let matte = Matte::new(s.color, s.body_rough.saturate().sq(), mu);

        let see = clear.luma().max(face.luma());
        let w_coat = coat_albedo;
        let w_face = under * see.max(Fx8::splat(0.02));
        let albedo = (
            pass * matte.albedo + fuzz_seen,
            (face + (V3x8::one() - face) * clear) * under + V3x8::gray(coat_albedo),
        );
        let w_body = albedo.0.luma();
        let sum = (w_coat + w_face + w_body).max(Fx8::splat(1e-6));
        Bsdf {
            t,
            b,
            n,
            wo,
            ax,
            ay,
            ac,
            face: interface,
            gain,
            cross_gain,
            under,
            matte,
            pass,
            clear,
            through: s.through,
            thin: s.thin,
            coat: coat * coat_gain,
            coat_f0,
            fuzz,
            albedo,
            p_coat: w_coat / sum,
            p_face: w_face / sum,
            p_body: w_body / sum,
        }
    }

    /// A white matte surface: where subsurface light leaves the body.
    pub fn matte(n: V3x8) -> Bsdf {
        let (one, zero) = (Fx8::one(), Fx8::zero());
        let (t, b) = n.basis();
        Bsdf {
            t,
            b,
            n,
            wo: V3x8::splat(V3::Z),
            ax: one,
            ay: one,
            ac: one,
            face: Interface {
                curve: Metal::new(V3x8::zero(), V3x8::one()),
                metal: zero,
                spec: zero,
                film: zero,
                eta: one,
                sheet: Mx8::splat(false),
            },
            gain: V3x8::one(),
            cross_gain: one,
            under: one,
            matte: Matte::white(),
            pass: V3x8::one(),
            clear: V3x8::zero(),
            through: zero,
            thin: Mx8::splat(false),
            coat: zero,
            coat_f0: zero,
            fuzz: V3x8::zero(),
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
            face: Interface::select(m, &a.face, &b.face),
            gain: v(a.gain, b.gain),
            cross_gain: f(a.cross_gain, b.cross_gain),
            under: f(a.under, b.under),
            matte: Matte::select(m, &a.matte, &b.matte),
            pass: v(a.pass, b.pass),
            clear: v(a.clear, b.clear),
            through: f(a.through, b.through),
            thin: (m & a.thin) | (!m & b.thin),
            coat: f(a.coat, b.coat),
            coat_f0: f(a.coat_f0, b.coat_f0),
            fuzz: v(a.fuzz, b.fuzz),
            albedo: (v(a.albedo.0, b.albedo.0), v(a.albedo.1, b.albedo.1)),
            p_coat: f(a.p_coat, b.p_coat),
            p_face: f(a.p_face, b.p_face),
            p_body: f(a.p_body, b.p_body),
        }
    }

    /// Albedo of the body as seen through the layers above it.
    pub fn body(&self) -> V3x8 {
        self.pass * self.matte.albedo
    }

    /// Brightness under even light, split like `Eval`. Light divided by it is
    /// free of the surface's own pattern.
    pub fn albedo(&self) -> (V3x8, V3x8) {
        self.albedo
    }

    /// What the layers above the body let through.
    pub fn pass(&self) -> V3x8 {
        self.pass
    }

    /// What is left if a path had the choice to go through the body, for
    /// `share` of the light that it sends on, and did not. Lobes are picked as
    /// often as if there had been no such choice.
    pub fn split_body(&mut self, share: Fx8) {
        self.albedo.0 = self.albedo.0 - self.body() * share;
        self.pass = self.pass * share.inv();
        let rest = (self.p_body * share).inv().max(Fx8::splat(1e-6)).recip();
        (self.p_coat, self.p_face) = (self.p_coat * rest, self.p_face * rest);
        self.p_body = self.p_body * share.inv() * rest;
    }

    /// Leave the body to others in the lanes `known`. It is evaluated as ever,
    /// but directions are chosen for the sake of the interfaces alone.
    pub fn skip_body(&mut self, known: Mx8) {
        let rest = known.select((self.p_coat + self.p_face).max(Fx8::splat(1e-8)).recip(), Fx8::one());
        (self.p_coat, self.p_face) = (self.p_coat * rest, self.p_face * rest);
        self.p_body = known.select(Fx8::zero(), self.p_body);
    }

    /// Take body and fibres away from the lanes `known`: only interfaces are left.
    pub fn strip(&mut self, known: Mx8) {
        let left = known.select(Fx8::zero(), Fx8::one());
        (self.albedo.0, self.pass, self.fuzz) = (self.albedo.0 * left, self.pass * left, self.fuzz * left);
        self.skip_body(known);
    }

    /// Lanes without any lobe narrower than `width`.
    pub fn is_rough(&self, width: f32) -> Mx8 {
        let width = Fx8::splat(width);
        self.ax.min(self.ay).ge(width) & (self.coat.le(Fx8::zero()) | self.ac.ge(width))
    }

    /// The same surface with lobes at least `width` wide, except for mirrors.
    pub fn softened(&self, width: Fx8) -> Bsdf {
        let (face, coat) = (self.mirror_face(), self.mirror_coat());
        let soft = |mirror: Mx8, a: Fx8| mirror.select(a, a.max(width));
        Bsdf { ax: soft(face, self.ax), ay: soft(face, self.ay), ac: soft(coat, self.ac), ..*self }
    }

    /// Probability that `sample` picks the diffuse body.
    pub fn p_body(&self) -> Fx8 {
        self.p_body
    }

    /// Lanes that act as a perfect mirror or window: no diffuse body and no
    /// lobe wide enough for light sampling.
    pub fn is_pure_mirror(&self) -> Mx8 {
        self.narrower_than(MIRROR)
    }
    /// Lanes through which the picture shows other things rather than the
    /// surface: windows and mirrors, polished ones included.
    pub fn is_see_through(&self) -> Mx8 {
        self.narrower_than(SHARP)
    }
    fn narrower_than(&self, width: f32) -> Mx8 {
        let width = Fx8::splat(width);
        let bare = self.body().max_comp().max(self.fuzz.max_comp()).lt(Fx8::splat(1e-4));
        bare & self.ax.max(self.ay).lt(width) & (self.coat.le(Fx8::zero()) | self.ac.lt(width))
    }
    /// Shares of the light that a mirror-like interface sends back and lets
    /// across; nothing where the interface is not smooth enough for that.
    pub fn mirror_shares(&self) -> (V3x8, V3x8) {
        let r = V3x8::select(self.mirror_face(), self.face.at(self.wo.z), V3x8::zero());
        let across = V3x8::select(self.mirror_face(), V3x8::one() - r, V3x8::zero());
        (r * self.under, across * self.clear * self.under)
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

    /// Chance that the interface lobe reflects rather than transmits at `c`.
    #[inline(always)]
    fn p_reflect(&self, r: V3x8) -> Fx8 {
        let f = r.luma();
        let t = f.inv().max(Fx8::zero()) * self.clear.luma();
        let p = (t / (f + t).max(Fx8::splat(1e-8))).inv().clamp(0.0, 1.0);
        (self.thin & t.gt(Fx8::zero())).select(p.max(Fx8::splat(GLANCE)), p)
    }

    #[inline(always)]
    fn coat_reflectance(&self, c: Fx8) -> Fx8 {
        self.coat * fresnel::schlick(self.coat_f0, c)
    }

    /// The world direction `wi` as the surface sees it.
    #[inline(always)]
    fn local(&self, wi: V3x8) -> V3x8 {
        V3x8::new(wi.dot(self.t), wi.dot(self.b), wi.dot(self.n))
    }

    /// What the body, reflecting above and letting through below, and fibres make of light
    /// from `wi`, and how much of the body's share goes there.
    #[inline(always)]
    fn dull(&self, wi: V3x8) -> (V3x8, Fx8) {
        let zero = Fx8::zero();
        let up = wi.z.gt(zero);
        let share = up.select(self.through.inv(), self.through) * wi.z.abs();
        let body = V3x8::select(up, self.matte.reflect(self.wo, wi), self.matte.transmit());
        let mut sent = self.pass * body * share;
        if self.fuzz.max_comp().gt(zero).any() {
            sent += self.fuzz * up.select(fuzz::eval(self.wo, wi), zero);
        }
        (sent, share)
    }

    /// Only the diffuse part of `eval`.
    #[inline(always)]
    pub fn diffuse(&self, wi: V3x8) -> V3x8 {
        self.dull(self.local(wi)).0
    }

    /// Evaluate all lobes with finite width for world direction `wi`.
    pub fn eval(&self, wi: V3x8) -> Eval {
        let zero = Fx8::zero();
        let wi = self.local(wi);
        let up = wi.z.gt(zero);
        let cos = wi.z.abs();
        let wo = self.wo;
        let (diffuse, share) = self.dull(wi);
        let mut out = Eval { diffuse, glossy: V3x8::zero(), pdf: self.p_body * share * FRAC_1_PI };

        // Interface reflection (and thin-sheet transmission, its mirror image).
        let wide = !self.mirror_face();
        if wide.any() {
            let flip = V3x8::new(wi.x, wi.y, cos);
            let on = wide & (up | self.face.sheet);
            let h = (wo + flip).norm();
            let c = wo.dot(h).max(zero);
            let d = facet::density(h, self.ax, self.ay);
            let r = self.face.at(c);
            let pr = self.p_reflect(r);
            let base = d * facet::g2(wo, flip, self.ax, self.ay) / (wo.z * 4.0);
            let f = V3x8::select(up, r * self.gain, (V3x8::one() - r) * self.clear * self.cross_gain);
            let pdf = d * facet::g1(wo, self.ax, self.ay) / (wo.z * 4.0) * up.select(pr, pr.inv());
            out.glossy += V3x8::select(on, f * (base * self.under), V3x8::zero());
            out.pdf += on.select(pdf * self.p_face, zero);

            // Refraction through a rough solid boundary.
            let solid = wide & !up & !self.thin & self.clear.max_comp().gt(zero);
            if solid.any() {
                let h = -(wo + wi * self.face.eta).norm();
                let h = V3x8::select(h.z.lt(zero), -h, h);
                let (co, ci) = (wo.dot(h), wi.dot(h));
                let ok = solid & co.gt(zero) & ci.lt(zero);
                let r = self.face.at(co);
                let pr = self.p_reflect(r);
                let den = (co + self.face.eta * ci).sq().max(Fx8::splat(1e-10));
                let jac = self.face.eta.sq() * ci.abs() / den;
                let d = facet::density(h, self.ax, self.ay);
                let k = co * jac * d / wo.z;
                let below = V3x8::new(wi.x, wi.y, cos);
                let g = facet::g2(wo, below, self.ax, self.ay) * self.cross_gain;
                let f = (V3x8::one() - r) * self.clear * (k * g);
                let pdf = k * facet::g1(wo, self.ax, self.ay) * pr.inv();
                out.glossy += V3x8::select(ok, f * self.under, V3x8::zero());
                out.pdf += ok.select(pdf * self.p_face, zero);
            }
        }

        // Clear coat.
        let on = up & self.coat.gt(zero) & !self.mirror_coat();
        if on.any() {
            let h = (wo + wi).norm();
            let c = wo.dot(h).max(zero);
            let k = facet::density(h, self.ac, self.ac) / (wo.z * 4.0);
            let f = self.coat_reflectance(c) * k * facet::g2(wo, wi, self.ac, self.ac);
            out.glossy += V3x8::gray(on.select(f, zero));
            out.pdf += on.select(k * facet::g1(wo, self.ac, self.ac) * self.p_coat, zero);
        }
        out
    }

    /// Where the light comes from that it sends on, in few words.
    pub fn outline(&self) -> Outline {
        let zero = Fx8::zero();
        let (face, coat) = (!self.mirror_face(), self.coat.gt(zero) & !self.mirror_coat());
        let by_coat = coat & (!face | self.p_coat.gt(self.p_face));
        // What a clear body lets through counts with what matte ones do.
        let (seen, clear) = (self.albedo.1.luma(), self.clear.luma().saturate());
        let back = self.wo.reflect(V3x8::splat(V3::Z));
        Outline {
            body: self.albedo.0.luma() + face.select(seen * clear, zero),
            gloss: (face | coat).select(seen * clear.inv(), zero),
            mirrors: self.t * back.x + self.b * back.y + self.n * back.z,
            width: by_coat.select(self.ac, self.ax.max(self.ay)),
        }
    }

    /// The two ways light takes at a bare clear interface as smooth as a
    /// mirror, off it and across, each with its full share; and the lanes that
    /// have both.
    pub fn both_ways(&self) -> (Mx8, [Sample; 2]) {
        let (zero, never) = (Fx8::zero(), Mx8::splat(false));
        let (sent, across) = self.mirror_shares();
        let some = |share: V3x8| share.luma().gt(Fx8::splat(1e-6));
        let n = V3x8::splat(V3::Z);
        let back = self.wo.reflect(n);
        let bent = facet::refract(self.wo, n, self.wo.z, self.face.eta);
        let through = V3x8::select(self.thin, V3x8::new(back.x, back.y, -back.z), bent);
        let way = |local: V3x8, weight: V3x8, crossed: bool| Sample {
            wi: (self.t * local.x + self.b * local.y + self.n * local.z).norm(),
            weight,
            body: V3x8::zero(),
            pdf: zero,
            width: zero,
            mirror: Mx8::splat(true),
            crossed: Mx8::splat(crossed),
            diffuse: never,
            valid: Mx8::splat(!crossed) | local.z.lt(zero),
        };
        let bare = self.p_face.gt(Fx8::splat(0.999));
        (bare & some(sent) & some(across), [way(back, sent, false), way(through, across, true)])
    }

    /// Choose a direction. `u` picks the lobe, `(v, w)` the direction. A body
    /// that is skipped has no part in the weight.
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
        let h = facet::sample(wo, ax, ay, v, w);
        let h = V3x8::select(smooth, V3x8::splat(V3::Z), h);
        let c = wo.dot(h).max(zero);
        let r = self.face.at(c);
        let pr = self.p_reflect(r);
        let cross = face & !u.lt(pr);
        let mirrored = wo.reflect(h);
        let bent = facet::refract(wo, h, c, self.face.eta);
        let sheet = V3x8::new(mirrored.x, mirrored.y, -mirrored.z);
        let crossed_dir = V3x8::select(self.thin, sheet, bent);
        let dir_face = V3x8::select(cross, crossed_dir, mirrored);

        let local = V3x8::select(body, dir_body, dir_face);
        let wi = (self.t * local.x + self.b * local.y + self.n * local.z).norm();
        let below = local.z.lt(zero);
        let crossed = (body & far) | cross;

        // Mirror lobes carry their own weight; everything else is evaluated.
        let e = self.eval(wi);
        let own = V3x8::select(self.p_body.gt(zero), e.diffuse, V3x8::zero());
        let f = own + e.glossy;
        let weight = f / e.pdf.max(Fx8::splat(1e-12));
        let coat_w = V3x8::gray(self.coat_reflectance(c) / self.p_coat.max(Fx8::splat(1e-8)));
        let refl_w = r * (self.under / (self.p_face * pr).max(Fx8::splat(1e-8)));
        let cross_w = (V3x8::one() - r) * self.clear * (self.under / (self.p_face * pr.inv()).max(Fx8::splat(1e-8)));
        let mirror_w = V3x8::select(coat, coat_w, V3x8::select(cross, cross_w, refl_w));
        let weight = V3x8::select(smooth, mirror_w, weight);
        let ok = (smooth | e.pdf.gt(Fx8::splat(1e-10))) & weight.max_comp().is_finite();
        Sample {
            wi,
            weight,
            body: V3x8::select(smooth, V3x8::zero(), own / f.max(V3x8::splat(V3::splat(1e-12)))),
            pdf: e.pdf,
            width: body.select(Fx8::one(), smooth.select(zero, ax.max(ay))),
            mirror: smooth,
            crossed,
            diffuse: body,
            // A direction that ends up on the wrong side carries nothing.
            valid: ok & !(below ^ crossed),
        }
    }
}
