//! Shore wetness: whatever stands in water or beside it darkens as pores fill
//! and wears a shining water film up to a ragged waterline, with a fading damp
//! band above. One mechanism for all materials, driven by `Scene::waters`.

use crate::matter::Matter;
use crate::path::surface::{Faces, Slots};
use em_base::{v3, Fx8, Mx8, V3x8};
use em_field::noise::fbm;
use em_scene::{Material, Slot};

#[inline(always)]
fn clamp01(x: Fx8) -> Fx8 {
    x.max(Fx8::zero()).min(Fx8::one())
}

#[inline(always)]
fn smooth(a: Fx8, b: Fx8, x: Fx8) -> Fx8 {
    let t = clamp01((x - a) / (b - a));
    t * t * (Fx8::splat(3.0) - t * 2.0)
}

#[inline(always)]
fn mix(a: Fx8, b: Fx8, t: Fx8) -> Fx8 {
    a + (b - a) * t
}

/// Apply wetness from the scene's waters to the evaluated material `slots`.
/// Called before relief normal-bending so the water film also smooths micro-bump.
pub(crate) fn apply(matter: &Matter, m: &Material, faces: &[Faces], slots: &mut Slots) {
    let waters = &matter.waters;
    if waters.is_empty() {
        return;
    }
    let zero = Fx8::zero();
    let one = Fx8::one();
    let off = V3x8::splat(v3(13.7, 5.3, 29.1));

    for (g, f) in faces.iter().enumerate() {
        let p = f.at.p;
        let rough0 = slots[Slot::Rough as usize][g];

        // Fast-path: skip noise completely unless at least one lane lies within a water's wet/damp envelope.
        let mut damp_best = zero;
        let mut film_best = zero;
        let mut above_best = zero;
        let mut any_wet = false;

        for (wi, w) in waters.iter().enumerate() {
            let margin = w.reach * 0.9 + 2.0;
            let max_y = w.ceiling();
            if !p.y.lt(Fx8::splat(max_y)).any() {
                continue;
            }
            let water_item = matter.water_items[wi];
            let not_self = Mx8::from_bits(
                (0..8).fold(0u32, |bits, l| bits | ((f.item[l] != water_item) as u32) << l),
            );
            if !not_self.any() {
                continue;
            }

            // Bounded water bodies (pools, garden ponds) only wet around their horizontal perimeter.
            let horiz_fade = if let Some([x0, z0, x1, z1]) = w.span {
                let dx = (Fx8::splat(x0) - p.x).max(p.x - Fx8::splat(x1)).max(zero);
                let dz = (Fx8::splat(z0) - p.z).max(p.z - Fx8::splat(z1)).max(zero);
                let out = (dx * dx + dz * dz).sqrt();
                let reach_out = Fx8::splat(w.reach + w.damp + 16.0);
                if !(not_self & out.lt(reach_out)).any() {
                    continue;
                }
                smooth(reach_out, zero, out)
            } else {
                one
            };

            let level = Fx8::splat(w.level) + w.rise8(p.x, p.z);
            let h = p.y - level;
            let top_env = Fx8::splat(w.reach + w.damp + margin);
            // Bounded waters (pools, tiled fountains, tubs) keep their basin's colours
            // byte-for-byte below the water line; only the rim above level gets wet.
            let near = if w.span.is_some() {
                not_self & h.lt(top_env) & h.gt(zero)
            } else {
                not_self & h.lt(top_env)
            };
            if !near.any() {
                continue;
            }

            // Multi-scale ragged waterline: coarse splash/swash lobes scaled to `reach`
            // plus crisp ~5 cm capillary wicking fingers along stone/bark pores.
            let k_lo = (0.35 / w.reach.max(2.0)).clamp(0.008, 0.09);
            let n_lo = fbm::<false>(p * Fx8::splat(k_lo), f.foot * Fx8::splat(k_lo), 3, 0.5).v;
            let n_hi = fbm::<false>(p * Fx8::splat(0.22) + off, f.foot * Fx8::splat(0.22), 3, 0.55).v;
            let ragged = Fx8::splat(w.reach) * (n_lo * 0.45 + n_hi * 0.25) + n_hi * 0.8;

            // Rougher porous surfaces wick water slightly higher by capillarity.
            let wick = smooth(Fx8::splat(0.20), Fx8::splat(0.85), rough0) * Fx8::splat(0.22 * w.reach);
            let h_eff = h - wick + ragged;

            let reach = Fx8::splat(w.reach);
            let damp_top = Fx8::splat(w.reach + w.damp);
            let t_damp = smooth(damp_top, reach, h_eff);
            let rim_fade = if w.span.is_some() { smooth(zero, Fx8::splat(0.3), h) } else { one };
            let damp_w = near.select(t_damp * t_damp.sqrt() * horiz_fade * rim_fade, zero);

            // Water film shines strongest near still water and breaks up patchily up to the
            // ragged wet line, fading off cleanly just below still water so submerged pebbles
            // never wear a fake air-water clearcoat.
            let above = smooth(Fx8::splat(-1.2), Fx8::splat(0.3), h);
            let splash = smooth(reach * 1.05, reach * 0.18, h_eff);
            let patch = smooth(Fx8::splat(-0.45), Fx8::splat(0.55), n_hi + splash * 1.35 - 0.55);
            let film_w = near.select(above * splash * patch * horiz_fade * rim_fade, zero);

            let take = damp_w.gt(damp_best);
            damp_best = damp_best.max(damp_w);
            film_best = film_best.max(film_w);
            above_best = take.select(above, above_best);
            any_wet = true;
        }

        if !any_wet || !damp_best.gt(Fx8::splat(1e-4)).any() {
            continue;
        }

        let metal = slots[Slot::Metal as usize][g];
        let coat0 = slots[Slot::Coat as usize][g];
        let clear = slots[Slot::Clear as usize][g];

        // Water fills pores of rough, uncoated dielectrics: the rougher and lighter
        // the surface, the more diffuse light is trapped (Lekner-Dorf darkening).
        let non_metal = (one - metal) * (one - coat0) * (one - clear);
        let rough_por = smooth(Fx8::splat(0.18), Fx8::splat(0.76), rough0);
        let por = damp_best * non_metal * rough_por;
        let p_dark = por * (Fx8::splat(0.58) + above_best * 0.42);
        let numer = one - p_dark * 0.72;
        let denom_k = p_dark * 0.26;

        for s in [Slot::ColorR, Slot::ColorG, Slot::ColorB] {
            let c = slots[s as usize][g];
            slots[s as usize][g] = c * numer / (one - denom_k * c);
        }

        // Shining surface film in the wet band (coat=0.5 is exact water F0=0.02 in em-shade).
        let target_cr = Fx8::splat(0.018) + rough_por * 0.045;
        let cr0 = slots[Slot::CoatRough as usize][g];
        slots[Slot::CoatRough as usize][g] = mix(cr0, target_cr, film_best);
        slots[Slot::Coat as usize][g] = coat0.max(film_best * 0.50 * (one - clear));

        // Base pores smooth out beneath the film and dry dusty sheen vanishes when wet.
        let r_damp = mix(rough0, rough0 * 0.86, damp_best * 0.5);
        slots[Slot::Rough as usize][g] = mix(r_damp, rough0 * 0.52, film_best);
        slots[Slot::Sheen as usize][g] = slots[Slot::Sheen as usize][g] * (one - damp_best * 0.85);

        if m.drives(Slot::ReliefX) {
            let soften = one - film_best * 0.55;
            for s in [Slot::ReliefX, Slot::ReliefY, Slot::ReliefZ] {
                slots[s as usize][g] = slots[s as usize][g] * soften;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path::surface::look_up;
    use em_base::{Xf, V3};
    use em_field::{Graph, Machine};
    use em_geo::{shapes, Hit, Shape};
    use em_scene::{Item, Water};
    use std::sync::Arc;

    fn mat(color: f32, rough: f32) -> Arc<Material> {
        let mut g = Graph::default();
        let (r, gr, b, ro) = (g.k(color), g.k(color), g.k(color), g.k(rough));
        Arc::new(Material {
            program: g.compile(&[r, gr, b, ro]),
            slots: vec![Slot::ColorR, Slot::ColorG, Slot::ColorB, Slot::Rough],
            ..Material::default()
        })
    }

    fn shade_at(y: f32, color: f32, rough: f32, waters: &[Water], item_id: u64) -> (f32, f32, f32) {
        let m = mat(color, rough);
        let item = Item {
            shape: Arc::new(Shape::new(shapes::plane(20.0, 20.0))),
            xf: [Xf::translate(v3(0.0, y, 0.0)); 2],
            materials: vec![m.clone()],
            id: item_id,
            light: None,
            no_shadow: false,
            off_camera: false,
        };
        let matter = Matter::new(std::iter::once(&item), 0.0, 0.0, waters, |_| false);
        let hit = Hit { t: 10.0, u: 0.3, v: 0.3, tri: 0, item: 0, ..Hit::MISS };
        let mut faces = [Faces::new(&matter, [&hit; 8], V3x8::splat(-V3::Y), Fx8::zero(), Fx8::splat(0.1))];
        let slots = look_up(&matter, &mut Machine::default(), &m, &mut faces);
        (
            slots[Slot::ColorR as usize][0].to_array()[0],
            slots[Slot::Coat as usize][0].to_array()[0],
            slots[Slot::Rough as usize][0].to_array()[0],
        )
    }

    #[test]
    fn wet_band_darkens_and_shines_while_damp_fades_and_dry_is_untouched() {
        let water = Water { level: 0.0, span: None, reach: 10.0, damp: 12.0, horizon: [0.0; 4], id: 99 };
        let (dry_c, dry_coat, dry_r) = shade_at(80.0, 0.4, 0.9, &[water.clone()], 1);
        assert!((dry_c - 0.4).abs() < 1e-5 && dry_coat == 0.0 && (dry_r - 0.9).abs() < 1e-5);

        // Wet zone (3 cm above brook): clearly darker and wearing a shining water film.
        let (wet_c, wet_coat, wet_r) = shade_at(3.0, 0.4, 0.9, &[water.clone()], 1);
        assert!(wet_c < 0.25 && wet_coat > 0.45 && wet_r < 0.65, "wet: {wet_c} {wet_coat} {wet_r}");

        // Damp band (16 cm above brook): darker than dry, lighter than soaked, no glossy film.
        let (damp_c, damp_coat, _) = shade_at(16.0, 0.4, 0.9, &[water.clone()], 1);
        assert!(damp_c > wet_c && damp_c < dry_c && damp_coat < 0.05, "damp: {damp_c} {damp_coat}");

        // Underwater (-5 cm): pores darkened, no fake air-water clearcoat.
        let (sub_c, sub_coat, _) = shade_at(-5.0, 0.4, 0.9, &[water.clone()], 1);
        assert!(sub_c < dry_c && sub_c > wet_c && sub_coat == 0.0, "sub: {sub_c} {sub_coat}");

        // Rough light stone loses more reflectance than smooth stone.
        let (smooth_c, _, _) = shade_at(3.0, 0.4, 0.1, &[water.clone()], 1);
        assert!((0.4 - wet_c) > (0.4 - smooth_c) * 4.0, "rough {wet_c} vs smooth {smooth_c}");

        // The water surface itself is never wetted.
        let (self_c, self_coat, _) = shade_at(0.0, 0.4, 0.9, &[water], 99);
        assert!((self_c - 0.4).abs() < 1e-5 && self_coat == 0.0);
    }

    #[test]
    fn bounded_basin_keeps_submerged_colours_bit_for_bit_while_wetting_its_rim() {
        let pool = Water {
            level: 0.0,
            span: Some([-450.0, -400.0, 450.0, 400.0]),
            reach: 2.5,
            damp: 3.5,
            horizon: [0.0; 4],
            id: 99,
        };
        // Submerged basin floor & walls (including rough 0.92 grout and 0.42 lining)
        // must match the dry/unwetted material bit-for-bit below the water line.
        for &(y, color, rough) in &[(-150.0, 0.33, 0.92), (-15.0, 0.60, 0.42), (0.0, 0.33, 0.92)] {
            let (c, coat, r) = shade_at(y, color, rough, &[pool.clone()], 1);
            let (c0, coat0, r0) = shade_at(y, color, rough, &[], 1);
            assert_eq!(c.to_bits(), c0.to_bits(), "submerged y={y} colour changed: {c} vs {c0}");
            assert_eq!(coat.to_bits(), coat0.to_bits(), "submerged y={y} coat changed");
            assert_eq!(r.to_bits(), r0.to_bits(), "submerged y={y} rough changed");
        }
        // The rim just above the water line still gets darkened and wears a wet film.
        let (rim_c, rim_coat, rim_r) = shade_at(1.0, 0.4, 0.9, &[pool.clone()], 1);
        assert!(rim_c < 0.25 && rim_coat > 0.35 && rim_r < 0.65, "rim: {rim_c} {rim_coat} {rim_r}");
        // Well above the rim is completely dry.
        let (dry_c, dry_coat, dry_r) = shade_at(20.0, 0.4, 0.9, &[pool], 1);
        assert_eq!(dry_c.to_bits(), 0.4f32.to_bits());
        assert_eq!(dry_coat, 0.0);
        assert_eq!(dry_r.to_bits(), 0.9f32.to_bits());
    }
}
