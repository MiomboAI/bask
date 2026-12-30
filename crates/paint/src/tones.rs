//! What colour a material has in a plain picture.

use em_base::color::linear_to_srgb;
use em_base::{v3, Aabb, LANES, V3};
use em_field::at_point;
use em_scene::{Material, Slot};

/// A colour as it is on the screen, and how far it shines by itself: that much of it is not shaded.
pub type Tone = [f32; 4];

/// Where nothing is.
pub const NOWHERE: Tone = [0.90, 0.91, 0.925, 1.0];

/// What is black still has to show which way it faces, and what is white where it ends.
const DARK: f32 = 0.2;
const BRIGHT: f32 = 0.94;

/// How something looks: its colour, and which share it hides of what lies behind it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Look {
    pub tone: Tone,
    pub hides: f32,
}

/// However clear something is, one sees that it is there.
const VEIL: f32 = 0.25;
/// Light that goes a long way through a liquid is dark in the end. Its colour is that which it has where this much of its lightest
/// part is left.
const LEFT: f32 = 0.06;
/// What hides less than this is not there, and what hides more than that hides everything: a liquid so dark in its glass is seen
/// through the glass, and cloth with holes in it lets something through.
const NONE: f32 = 0.05;
const LIQUID: f32 = 0.5;
const CLOTH: f32 = 0.95;

/// How `m` looks on a body that fills `b`, through which light goes for so many cm: a pattern is as light as all of it together.
pub fn look(m: &Material, b: &Aabb, through: impl Fn() -> f32) -> Look {
    // Places all over the body, no two of them in line with a side of it.
    let place = |k: usize| {
        let share = |step: f32| (0.5 + k as f32 * step).fract();
        b.lo + b.size() * v3(share(0.618), share(0.755), share(0.570))
    };
    let all = m.program.eval(LANES, |i, k| at_point(i, place(k), 0.0));
    let mean = |s: Slot| {
        let (low, high) = s.range();
        let own = m.slots.iter().position(|x| *x == s).map(|k| all[k].iter().map(|v| v.clamp(low, high)).sum::<f32>() / LANES as f32);
        own.unwrap_or(Slot::DEFAULTS[s as usize])
    };
    let most = |hides: f32, enough: f32| if hides > enough { 1.0 } else if hides < NONE { 0.0 } else { hides };
    let hides = most(mean(Slot::Opacity), CLOTH);
    let glow = v3(mean(Slot::EmitR), mean(Slot::EmitG), mean(Slot::EmitB));
    if glow.max_comp() > 0.0 {
        // Of a lamp one sees its colour and not how bright it is.
        let [r, g, b] = screen(glow / glow.max_comp());
        return Look { tone: [r, g, b, 1.0], hides };
    }
    let (own, clear) = (v3(mean(Slot::ColorR), mean(Slot::ColorG), mean(Slot::ColorB)), mean(Slot::Clear));
    let (left, passes) = match m.interior.filter(|_| clear > 0.0) {
        Some(i) => {
            let (far, lightest) = (through(), i.absorb.x.min(i.absorb.y).min(i.absorb.z));
            let after = |lost: V3, far: f32| lost.map(|l| (-l * far).exp());
            (after(i.absorb, far.min(-LEFT.ln() / lightest.max(1e-6))), after(i.absorb + i.scatter, far).luma())
        }
        None => (V3::ONE, 1.0),
    };
    let [r, g, b] = screen(own * V3::ONE.mix(left, clear));
    Look { tone: [r, g, b, 0.0], hides: hides * most(1.0 - clear * passes * (1.0 - VEIL), LIQUID) }
}

/// The colour of what a body is filled with where it is cut: paler, and the same wherever it faces.
pub fn filled(own: &Tone) -> Tone {
    let pale = |v: f32| v + (BRIGHT - v) * 0.4;
    [pale(own[0]), pale(own[1]), pale(own[2]), 1.0]
}

fn screen(c: V3) -> [f32; 3] {
    c.to_array().map(|v| DARK + (BRIGHT - DARK) * linear_to_srgb(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_field::{Bin, Graph, Input, N};
    use em_scene::Medium;

    /// Of a body 10 cm large through which light goes for 5 cm.
    fn of(slots: &[Slot], make: &dyn Fn(&mut Graph) -> Vec<N>, interior: Option<Medium>) -> Look {
        let mut g = Graph::default();
        let out = make(&mut g);
        let made = Material { program: g.compile(&out), slots: slots.to_vec(), interior, ..Material::default() };
        look(&made, &Aabb::new(V3::ZERO, V3::splat(10.0)), || 5.0)
    }

    #[test]
    fn a_pattern_is_as_light_as_all_of_it_and_a_lamp_has_its_colour() {
        let even = of(&[], &|_| vec![], None);
        // Dark on one side and light on the other, along each axis.
        for axis in [Input::X, Input::Y, Input::Z] {
            let halves = |slot: Slot| {
                of(&[slot], &|g| {
                    let (x, five) = (g.input(axis), g.k(5.0));
                    vec![g.bin(Bin::Less, five, x)]
                }, None)
            };
            let (dark, full) = (halves(Slot::ColorR), halves(Slot::Opacity));
            assert!((dark.tone[0] - even.tone[0]).abs() < 0.12 && dark.hides == 1.0, "{dark:?}");
            assert!((full.hides - 0.5).abs() < 0.2 && full.tone == even.tone, "{full:?}");
        }
        let lamp = of(&[Slot::EmitR, Slot::EmitG], &|g| vec![g.k(9000.0), g.k(4500.0)], None).tone;
        assert!(lamp[0] > 0.9 && lamp[1] < lamp[0] && lamp[2] < lamp[1] && lamp[3] == 1.0, "{lamp:?}");
    }

    #[test]
    fn clear_things_have_the_colour_of_what_gets_through_them() {
        let filled = |absorb: V3| of(&[Slot::ColorR, Slot::ColorG, Slot::ColorB, Slot::Clear], &|g| vec![g.k(1.0); 4], Some(Medium { absorb, ..Medium::VACUUM }));
        let (water, whisky, coffee) = (filled(v3(0.0025, 0.0006, 0.0001)), filled(v3(0.08, 0.34, 1.3)), filled(v3(2.6, 5.4, 12.0)));
        assert!(water.hides < 0.3 && water.tone[0] > 0.9, "{water:?}");
        // What is dark in a glass is seen as if it were solid: that one brown, that one nearly black.
        assert!(whisky.hides == 1.0 && whisky.tone[0] > 1.3 * whisky.tone[1] && whisky.tone[1] > 1.3 * whisky.tone[2], "{whisky:?}");
        assert!(coffee.hides == 1.0 && coffee.tone[0] < 0.7 * whisky.tone[0] && coffee.tone[0] > coffee.tone[1], "{coffee:?}");
        // A pane has no inside, and what is hardly there is not painted.
        assert_eq!(of(&[Slot::Clear], &|g| vec![g.k(1.0)], None).hides, VEIL);
        assert_eq!(of(&[Slot::Opacity], &|g| vec![g.k(0.01)], None).hides, 0.0);
    }
}
