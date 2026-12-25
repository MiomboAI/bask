//! What happens to a path between two surfaces: absorption and scattering in
//! the medium it is in, haze, smoke, escape to the sky, arrival at a lamp.

use super::shadow::ShadowRay;
use super::{mis, Chain, Paths, Tracer, NOWHERE};
use crate::frame::{Part, PARTS};
use crate::matter::Sight;
use crate::media::{self, offset};
use em_base::hash::{combine, Rng};
use em_base::V3;
use em_geo::{Hit, Ray};

/// Clear air is invisible over shorter distances, cm.
const NEAR_AIR: f32 = 2_000.0;

impl Tracer<'_> {
    /// Everything that happens between a ray's origin and its hit.
    pub(super) fn segment(&mut self, p: &mut Paths, id: u32, hit: &Hit, wave: u32, order: &mut Vec<(u32, u32)>, next: &mut Vec<u32>) {
        let i = id as usize;
        let (o, d) = (p.o[i], p.d[i]);
        let mut rng = Rng::new(combine(p.seed[i] ^ p.index[i].wrapping_mul(0x9e37), 77 + wave));

        if let Some(m) = p.inside[i].owner(&self.r.matter).and_then(|m| m.interior) {
            if m.scatter.max_comp() <= 0.0 {
                let len = hit.t.min(1e6);
                p.beta[i] = p.beta[i] * m.absorb.map(|a| (-a * len).exp());
            } else {
                let ext = m.absorb + m.scatter;
                let w = p.beta[i] / (p.beta[i].x + p.beta[i].y + p.beta[i].z).max(1e-20);
                let u = rng.f();
                let e = if u < w.x { ext.x } else if u < w.x + w.y { ext.y } else { ext.z };
                let t = -(1.0 - rng.f()).ln() / e.max(1e-9);
                let len = t.min(hit.t);
                let tr = ext.map(|e| (-e * len).exp());
                if t < hit.t {
                    p.beta[i] = p.beta[i] * m.scatter * tr / w.dot(ext * tr).max(1e-20);
                    if p.part[i] == Part::Air {
                        // A cloudy drink or wax shows its own body.
                        p.part[i] = Part::Body;
                        p.body[i] = p.beta[i];
                        p.depth[i] += t;
                    }
                    p.turn(i, o + d * t, media::hg_sample(m.g, d, rng.f(), rng.f()));
                    p.pdf[i] = -1.0;
                    p.chain[i] = Chain::Seen;
                    let q = p.beta[i].max_comp().min(1.0);
                    if rng.f() < q {
                        p.beta[i] = p.beta[i] / q;
                        next.push(id);
                    }
                    return;
                }
                p.beta[i] = p.beta[i] * tr / w.dot(tr).max(1e-20);
            }
        } else {
            if let Some(h) = &self.r.scene.haze {
                let len = if hit.item == Hit::NONE { self.r.haze_ahead(h, o, d) } else { hit.t };
                let (tr, s) = media::haze(h, o, d, len, rng.f());
                if let (Some(s), true) = (s, wave < 3) {
                    self.scatter_light(p, i, d, s, &mut rng);
                }
                p.beta[i] = p.beta[i] * tr;
            }
            if let (Some(sky), true) = (&self.r.sky, hit.item != Hit::NONE && hit.t > NEAR_AIR) {
                let (gain, pass) = sky.between(d, hit.t);
                p.add(i, p.beta[i] * gain);
                p.beta[i] = p.beta[i] * pass;
            }
            for v in &self.r.scene.volumes {
                let ray = Ray { o, d, tmin: 0.0, tmax: hit.t };
                let (tr, emit, s) = media::volume(v, &mut self.machine, &ray, self.r.scene.time, &mut rng);
                p.add(i, p.beta[i] * emit);
                if let Some(s) = s {
                    self.scatter_light(p, i, d, s, &mut rng);
                }
                p.beta[i] = p.beta[i] * tr;
            }
        }

        if p.part[i] == Part::Air {
            p.depth[i] += hit.t.min(1e7);
        }
        if wave < 8 && hit.item != Hit::NONE && p.part[i] == Part::Air && p.pdf[i] < 0.0 && p.item[i] == NOWHERE {
            // Still on the way from the lens: walk through off-camera objects
            // and through lamps that are drawn separately.
            if self.r.scene.items[hit.item as usize].off_camera || self.r.bokeh.draws(hit.item) {
                p.o[i] = o + d * (hit.t + offset(o + d * hit.t));
                p.foot[i] += p.spread[i] * hit.t;
                next.push(id);
                return;
            }
        }
        if hit.item == Hit::NONE {
            self.escape(p, i);
            if p.item[i] == NOWHERE {
                p.pos[i] = o + d * 1e7;
            }
            return;
        }
        if p.item[i] == NOWHERE {
            p.pos[i] = self.r.matter.world.items[hit.item as usize].inv_at(p.s[i]).point(o + d * hit.t);
            p.item[i] = hit.item;
        }
        if let Some(l) = self.r.scene.items[hit.item as usize].light {
            if !self.is_known(p.chain[i], l) {
                let (light, pdf) = self.r.lights.at(p.from[i], p.side[i]).hit(l, d, (o + d * hit.t - p.from[i]).len());
                p.add(i, p.beta[i] * light * mis(p.pdf[i], pdf));
            }
            return;
        }
        order.push((self.r.matter.material_at(hit), id));
    }

    /// Has the light of a lamp that ends a path been counted beforehand?
    fn is_known(&self, chain: Chain, lamp: u32) -> bool {
        match chain {
            Chain::Crossed => true,
            Chain::Past(item) => self.r.caustics.owns(lamp, item),
            Chain::Seen | Chain::Wide => false,
        }
    }

    /// Collect the light from outside that path `i` leaves towards.
    fn escape(&mut self, p: &mut Paths, i: usize) {
        let [sky, sun] = self.r.lights.at(p.from[i], p.side[i]).escape(p.d[i], 2.0 * p.spread[i]);
        p.add(i, p.beta[i] * sky.0 * mis(p.pdf[i], sky.1));
        if sun.0 != V3::ZERO && !self.r.lights.sun().is_some_and(|s| self.is_known(p.chain[i], s)) {
            let mut s = Sight::new(Ray { o: p.o[i], d: p.d[i], tmin: 0.0, tmax: f32::INFINITY }, p.s[i]);
            self.r.dim_sun(&mut self.machine, &mut [&mut s]);
            p.add(i, p.beta[i] * sun.0 * s.left * mis(p.pdf[i], sun.1));
        }
    }

    /// Light one scattering point in the air directly.
    fn scatter_light(&mut self, p: &Paths, i: usize, d: V3, s: media::Scatter, rng: &mut Rng) {
        let lit = self.r.lights.at(s.p, V3::ZERO);
        if let Some(l) = lit.sample(rng.f(), (rng.f(), rng.f())) {
            let f = media::hg(s.g, d.dot(l.d)) / l.pdf;
            let light = p.beta[i] * s.weight * lit.exact(&l) * f;
            let mut parts = [V3::ZERO; PARTS];
            parts[p.part[i] as usize] = light;
            let sight = Sight::to(&l, s.p, p.s[i], combine(p.seed[i], p.index[i]));
            self.shadows.push(ShadowRay { sight, path: i as u32, light: parts });
        }
    }
}
