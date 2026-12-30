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

/// The one colour that `m` has on a body that fills `b`: a pattern is as light as all of it together.
pub fn tone(m: &Material, b: &Aabb) -> Tone {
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
    let glow = v3(mean(Slot::EmitR), mean(Slot::EmitG), mean(Slot::EmitB));
    if glow.max_comp() > 0.0 {
        // Of a lamp one sees its colour and not how bright it is.
        let [r, g, b] = screen(glow / glow.max_comp());
        return [r, g, b, 1.0];
    }
    let [r, g, b] = screen(v3(mean(Slot::ColorR), mean(Slot::ColorG), mean(Slot::ColorB)));
    [r, g, b, 0.0]
}

fn screen(c: V3) -> [f32; 3] {
    c.to_array().map(|v| DARK + (BRIGHT - DARK) * linear_to_srgb(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_field::{Bin, Graph, Input, N};

    #[test]
    fn a_pattern_is_as_light_as_all_of_it_and_a_lamp_has_its_colour() {
        let b = Aabb::new(V3::ZERO, V3::splat(10.0));
        let of = |slots: &[Slot], make: &dyn Fn(&mut Graph) -> Vec<N>| {
            let mut g = Graph::default();
            let out = make(&mut g);
            tone(&Material { program: g.compile(&out), slots: slots.to_vec(), ..Material::default() }, &b)
        };
        // Dark on one side and light on the other, along each axis.
        for axis in [Input::X, Input::Y, Input::Z] {
            let halves = of(&[Slot::ColorR], &|g| {
                let (x, five) = (g.input(axis), g.k(5.0));
                vec![g.bin(Bin::Less, five, x)]
            });
            assert!((halves[0] - tone(&Material::default(), &b)[0]).abs() < 0.12, "{halves:?}");
        }
        let lamp = of(&[Slot::EmitR, Slot::EmitG], &|g| vec![g.k(9000.0), g.k(4500.0)]);
        assert!(lamp[0] > 0.9 && lamp[1] < lamp[0] && lamp[2] < lamp[1] && lamp[3] == 1.0, "{lamp:?}");
    }
}
