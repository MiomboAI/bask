//! What colour a material has in a plain picture.

use em_base::color::linear_to_srgb;
use em_base::{hash, v3, Xf, LANES, V3};
use em_field::Input;
use em_geo::{Few, Mesh};
use em_scene::{Item, Slot};
use std::array::from_fn;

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

/// Open water is as good as black by itself and shows what is above it. It has at least so much of each colour, or a brook would look
/// like a road.
const WATER: V3 = V3::new(0.014, 0.050, 0.075);
/// Nothing else that is not clear bends light as little as water does.
const WET: f32 = 1.34;

/// Of so many places the lightest and the darkest do not count: the dark marks on a birch do not make it dark.
const RARE: usize = LANES / 4;
/// What takes no more of the light than this on the longest way through it is as clear as nothing.
const FAINT: f32 = 0.05;

/// A place on a surface: where it is, which way it faces, its surface coordinates, and how far around it reaches what it stands for:
/// halfway to the nearest of the others.
#[derive(Copy, Clone, Default)]
pub struct Place {
    p: V3,
    n: V3,
    uv: [f32; 2],
    reach: f32,
}

/// Number `k` of any count that lie all over from 0 to 1.
fn share(k: usize, step: f32) -> f32 {
    (0.5 + k as f32 * step).fract()
}

/// Places all over each part of a surface that has a material of its own, if there is such a part. There are more of them where it is
/// finer: of land that is where the camera is. No two are at the same spot of their triangles, so that a wall of two of these will do.
pub fn places(mesh: &Mesh, materials: usize) -> Vec<Option<[Place; LANES]>> {
    let count = mesh.tri.len();
    // In no step with the rows of a mesh, or all of them might be on its rim.
    let spread = |count: usize| (0..LANES).map(move |k| (share(k, 0.618) * count as f32) as usize % count);
    if materials == 1 {
        return vec![(count > 0).then(|| on(mesh, spread(count)))];
    }
    let mut own = vec![vec![]; materials];
    (0..count).for_each(|t| own[(mesh.slot_of(t) as usize).min(materials - 1)].push(t));
    own.into_iter().map(|all| (!all.is_empty()).then(|| on(mesh, spread(all.len()).map(|k| all[k])))).collect()
}

/// A place on each of these triangles.
fn on(mesh: &Mesh, these: impl Iterator<Item = usize>) -> [Place; LANES] {
    let mut all = [Place::default(); LANES];
    for ((k, t), place) in these.enumerate().zip(&mut all) {
        let (b, c) = (share(k, 0.755), share(k, 0.570));
        let (b, c) = if b + c > 1.0 { (1.0 - b, 1.0 - c) } else { (b, c) };
        let corners = mesh.tri[t].map(|i| i as usize);
        let at = |get: &dyn Fn(usize) -> f32| get(corners[0]) * (1.0 - b - c) + get(corners[1]) * b + get(corners[2]) * c;
        let vec = |of: &[V3]| v3(at(&|i| of[i].x), at(&|i| of[i].y), at(&|i| of[i].z));
        *place = Place { p: vec(&mesh.p), n: vec(&mesh.n).norm(), uv: [0, 1].map(|k| at(&|i| mesh.uv.get(i).map_or(0.0, |uv| uv[k]))), reach: 0.0 };
    }
    let there = all.map(|a| a.p);
    for (k, a) in all.iter_mut().enumerate() {
        let others = there.iter().enumerate().filter(|o| o.0 != k);
        a.reach = 0.5 * others.map(|o| (*o.1 - a.p).len()).fold(f32::INFINITY, f32::min);
    }
    all
}

/// How far light goes, in cm, through a skin of something clear at `place` that is open where it lies on something: from these places
/// down to what there is of all the others, and back. Where it is farther than `most` it has slipped out at the rim.
pub fn down(there: &[Place; LANES], place: &Xf, others: &Few, most: f32) -> f32 {
    let back = place.inverse();
    let deep: Vec<f32> = there.iter().filter_map(|a| {
        let way = -back.normal_by_inverse(a.n).norm();
        // It begins a little below the skin, not to meet that.
        others.first(place.point(a.p) + way * 0.01, way).filter(|far| *far < most)
    }).collect();
    2.0 * deep.iter().sum::<f32>() / deep.len().max(1) as f32
}

/// How material number `slot` of something looks at a time, given places that have it. `through` tells how far it is, in cm, through
/// it from these.
pub fn look(item: &Item, slot: usize, there: &Option<[Place; LANES]>, time: f32, through: impl Fn(&[Place; LANES]) -> f32) -> Look {
    let Some(there) = there else { return Look { tone: NOWHERE, hides: 0.0 } };
    let m = &item.materials[slot];
    let (place, back) = (&item.xf[0], item.xf[0].inverse());
    let all = m.program.eval(LANES, |i, k| {
        let Place { p, n, uv, reach } = &there[k];
        match i {
            Input::X => p.x,
            Input::Y => p.y,
            Input::Z => p.z,
            Input::Nx => n.x,
            Input::Ny => n.y,
            Input::Nz => n.z,
            Input::U => uv[0],
            Input::V => uv[1],
            // These are in centimetres, whichever way they run.
            Input::Ux | Input::Vy => 1.0,
            Input::Wx => place.point(*p).x,
            Input::Wy => place.point(*p).y,
            Input::Wz => place.point(*p).z,
            Input::Up => back.normal_by_inverse(*n).norm().y,
            Input::Facing => 1.0,
            Input::Id => hash::unit(hash::mix32(item.id as u32)),
            Input::Time => time,
            Input::Foot => *reach,
            // Where it is worn makes no difference to all of it.
            _ => 0.0,
        }
    });
    let of = |s: Slot| -> [f32; LANES] {
        let (low, high) = s.range();
        m.slots.iter().position(|x| *x == s).map_or([Slot::DEFAULTS[s as usize]; LANES], |k| from_fn(|l| all[k][l].clamp(low, high)))
    };
    let mean = |s: Slot| of(s).iter().sum::<f32>() / LANES as f32;
    let most = |hides: f32, enough: f32| if hides > enough { 1.0 } else if hides < NONE { 0.0 } else { hides };
    let hides = most(mean(Slot::Opacity), CLOTH);
    let glow = v3(mean(Slot::EmitR), mean(Slot::EmitG), mean(Slot::EmitB));
    if glow.max_comp() > 0.0 {
        // Of a lamp one sees its colour and not how bright it is.
        let [r, g, b] = screen(glow / glow.max_comp());
        return Look { tone: [r, g, b, 1.0], hides };
    }
    let (red, green, blue, clear) = (of(Slot::ColorR), of(Slot::ColorG), of(Slot::ColorB), mean(Slot::Clear));
    let mut colours: [V3; LANES] = from_fn(|l| v3(red[l], green[l], blue[l]));
    colours.sort_unstable_by(|a, b| a.luma().total_cmp(&b.luma()));
    // Foam lies on water and is not its colour: that is where there is the least of it.
    let wet = clear == 0.0 && m.ior < WET;
    let common = if wet { &colours[..1] } else { &colours[RARE..LANES - RARE] };
    let own = common.iter().fold(V3::ZERO, |sum, c| sum + *c) / common.len() as f32;
    let own = if wet { own.max(WATER) } else { own };
    let (left, passes) = match m.interior.filter(|_| clear > 0.0) {
        Some(i) => {
            // What comes out of a liquid has mostly been thrown back inside of it once.
            let longest = 2.0 * item.shape.bounds().size().len() * place.mean_scale();
            let far = if (i.absorb + i.scatter).max_comp() * longest > FAINT { 2.0 * through(there) } else { 0.0 };
            let lightest = i.absorb.x.min(i.absorb.y).min(i.absorb.z);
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
    use em_field::{Bin, Graph, Pattern, Tex, N};
    use em_geo::{shapes, Shape};
    use em_scene::{Material, Medium};
    use std::sync::Arc;

    /// How number `slot` of the three materials of `mesh` looks, all of which are the same, if it is 2.5 cm through it.
    fn seen(mesh: Mesh, slot: usize, slots: &[Slot], make: &dyn Fn(&mut Graph) -> Vec<N>, other: Material) -> Look {
        let mut g = Graph::default();
        let out = make(&mut g);
        let made = Arc::new(Material { program: g.compile(&out), slots: slots.to_vec(), ..other });
        let item = Item { shape: Arc::new(Shape::new(mesh)), xf: [Xf::ID; 2], materials: vec![made; 3], id: 1, light: None, no_shadow: false, off_camera: false };
        look(&item, slot, &places(&item.shape.mesh, 3)[slot], 0.0, |_| 2.5)
    }

    /// A block 10 cm large.
    fn block() -> Mesh {
        shapes::rounded_box(V3::splat(10.0), 0.0, 1)
    }

    fn of(slots: &[Slot], make: &dyn Fn(&mut Graph) -> Vec<N>, interior: Option<Medium>) -> Look {
        seen(block(), 0, slots, make, Material { interior, ..Material::default() })
    }

    /// 1 where `i` is more than `least`, and 0 elsewhere.
    fn more(i: Input, least: f32) -> impl Fn(&mut Graph) -> Vec<N> {
        move |g| {
            let (x, k) = (g.input(i), g.k(least));
            vec![g.bin(Bin::Less, k, x)]
        }
    }

    #[test]
    fn a_pattern_is_as_light_as_all_of_it_and_a_lamp_has_its_colour() {
        let even = of(&[], &|_| vec![], None);
        // Dark on one side and light on the other, along each axis.
        for (axis, middle) in [(Input::X, 0.0), (Input::Y, 5.0), (Input::Z, 0.0)] {
            let halves = |slot: Slot| of(&[slot], &more(axis, middle), None);
            let (dark, full) = (halves(Slot::ColorR), halves(Slot::Opacity));
            assert!((dark.tone[0] - even.tone[0]).abs() < 0.17 && dark.hides == 1.0, "{axis:?} {dark:?}");
            assert!((full.hides - 0.5).abs() < 0.2 && full.tone == even.tone, "{axis:?} {full:?}");
        }
        let lamp = of(&[Slot::EmitR, Slot::EmitG], &|g| vec![g.k(9000.0), g.k(4500.0)], None).tone;
        assert!(lamp[0] > 0.9 && lamp[1] < lamp[0] && lamp[2] < lamp[1] && lamp[3] == 1.0, "{lamp:?}");
    }

    /// Moss grows on what faces up, and water that falls is there where its sheet is.
    #[test]
    fn a_material_is_asked_on_the_surface_it_is_on() {
        let up = |least: f32| of(&[Slot::ColorR], &more(Input::Ny, least), None);
        let (least, most) = (of(&[Slot::ColorR], &|g| vec![g.k(0.0)], None), of(&[Slot::ColorR], &|g| vec![g.k(1.0)], None));
        // The top is a small part of a block, and all but the bottom is most of it.
        assert_eq!((up(0.5), up(-0.5)), (least, most));
        let sheet = seen(shapes::plane(10.0, 10.0), 0, &[Slot::Opacity], &more(Input::U, 1.0), Material::default());
        assert!(sheet.hides > 0.5, "{sheet:?}");
        // Each material has its own part of a surface.
        let mut two = block();
        two.slot = (0..two.tri.len()).map(|t| (two.face_normal(t, 0.0).y > 0.0) as u8).collect();
        let top = |slot: usize| seen(two.clone(), slot, &[Slot::ColorR], &more(Input::Ny, 0.5), Material::default());
        assert_eq!((top(1).tone, top(0).tone), (most.tone, least.tone));
        assert_eq!(top(2).hides, 0.0);
        // Of two sheets in one mesh, one after the other, both are there by half.
        let sheet = shapes::height_grid(10.0, 10.0, 16, 16, &vec![vec![0.0; 17]; 17]);
        let mut both = sheet.clone();
        both.append(&sheet);
        both.slot = (0..both.tri.len()).map(|t| (t >= sheet.tri.len()) as u8).collect();
        for slot in [0, 1] {
            let seen = seen(both.clone(), slot, &[Slot::Opacity], &more(Input::U, 0.0), Material::default());
            assert!((seen.hides - 0.5).abs() < 0.2, "{slot} {seen:?}");
        }
    }

    /// Bark that is light with dark marks on it is light everywhere, and not here so and there so.
    #[test]
    fn a_fine_pattern_evens_out() {
        let marks = |id: f32| {
            let of = |g: &mut Graph| {
                let (id, limit) = (g.k(id), g.k(0.1));
                let at = [g.input(Input::U), g.input(Input::V)].map(|x| g.mul(x, id));
                let noise = g.tex(Tex::Layers { pattern: Pattern::Fbm, octaves: 3, gain: 500 }, [at[0], at[1], id]);
                let noise = g.out(noise, 0);
                vec![g.bin(Bin::Less, limit, noise)]
            };
            seen(block(), 0, &[Slot::ColorR], &of, Material::default()).tone[0]
        };
        let all = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0].map(marks);
        let (least, most) = all.iter().fold((1.0f32, 0.0f32), |(l, m), v| (l.min(*v), m.max(*v)));
        assert!(most - least < 0.02, "{all:?}");
    }

    #[test]
    fn water_is_blue_where_it_is_as_good_as_black() {
        let dark = |ior: f32, much: f32| seen(block(), 0, &[Slot::ColorR, Slot::ColorG, Slot::ColorB], &|g| vec![g.k(much); 3], Material { ior, ..Material::default() }).tone;
        let (brook, foam, lacquer) = (dark(1.333, 0.01), dark(1.333, 0.8), dark(1.5, 0.01));
        assert!(brook[2] > 1.3 * brook[0] && lacquer[2] == lacquer[0], "{brook:?} {lacquer:?}");
        assert!(foam[0] > 0.8 && foam[2] == foam[0], "{foam:?}");
        // Foam on most of it does not make it grey.
        let specks = seen(block(), 0, &[Slot::ColorR, Slot::ColorG, Slot::ColorB], &|g| vec![more(Input::Z, -2.0)(g)[0]; 3], Material { ior: 1.333, ..Material::default() });
        assert_eq!(specks.tone, dark(1.333, 0.0));
    }

    /// Of syrup on a table there is only the skin: light goes down to the table and back.
    #[test]
    fn what_is_open_below_is_as_deep_as_what_it_lies_on() {
        let amber = Some(Medium { absorb: v3(0.1, 0.3, 1.5), ..Medium::VACUUM });
        let (slab, place) = (|deep: f32| shapes::rounded_box(v3(40.0, deep, 40.0), 0.0, 1), Xf::translate(v3(100.0, 70.0, 0.0)));
        let mut skin = slab(1.0);
        let below = |t: &[u32; 3]| t.iter().all(|k| skin.p[*k as usize].y < 0.01);
        skin.tri = skin.tri.iter().copied().filter(|t| !below(t)).collect();
        let table = Few::new([(Arc::new(Shape::new(slab(5.0))), Xf::translate(v3(0.0, -5.0, 0.0)) * place)].into_iter());
        let of = |mesh: Mesh, far: &dyn Fn(&[Place; LANES]) -> f32| {
            let mut g = Graph::default();
            let one = [g.k(1.0)];
            let made = Arc::new(Material { program: g.compile(&one), slots: vec![Slot::Clear], interior: amber, ..Material::default() });
            let item = Item { shape: Arc::new(Shape::new(mesh)), xf: [place; 2], materials: vec![made], id: 1, light: None, no_shadow: false, off_camera: false };
            look(&item, 0, &places(&item.shape.mesh, 1)[0], 0.0, far)
        };
        let (open, whole) = (of(skin, &|there| down(there, &place, &table, 50.0)), of(slab(1.0), &|_| 2.0));
        assert!((0..3).all(|k| (open.tone[k] - whole.tone[k]).abs() < 0.03) && open.tone[0] > open.tone[2] + 0.3, "{open:?} {whole:?}");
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
