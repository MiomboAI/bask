//! Print on things of the library: it lies on them and can be read.

use em_base::{par, v3, V3};
use em_field::Input;
use em_geo::{Hit, Placed, Ray, World};
use em_lang::{Cache, Film};
use em_scene::{Item, Material, Slot};

/// Letters are thin bodies of their own, laid on what they are printed on.
struct Printed {
    items: Vec<Item>,
    world: World,
}

/// A face of a letter, with the direction it looks in.
struct Face {
    area: f32,
    m: V3,
    n: V3,
}

impl Printed {
    fn new(src: &str) -> Printed {
        let film = Film::compile(&format!("{src}\nvoid")).unwrap();
        let items = film.stage(0, Cache::default()).unwrap().scene(0).unwrap().items;
        let world = World::new(items.iter().map(|i| Placed::new(i.shape.clone(), i.xf[0], i.xf[0])).collect());
        Printed { items, world }
    }

    fn material(&self, i: usize, t: usize) -> &Material {
        let all = &self.items[i].materials;
        &all[(self.items[i].shape.mesh.slot_of(t) as usize).min(all.len() - 1)]
    }

    fn face(&self, i: usize, t: usize) -> Face {
        let (item, mesh) = (&self.items[i], &self.items[i].shape.mesh);
        let [a, b, c] = mesh.tri[t].map(|v| item.xf[0].point(mesh.p[v as usize]));
        let across = (b - a).cross(c - a);
        Face { area: across.len(), m: (a + b + c) / 3.0, n: across.norm() }
    }

    fn ink(&self) -> Vec<(usize, usize)> {
        let triangles = |i: usize| (0..self.items[i].shape.mesh.tri.len()).map(move |t| (i, t));
        (0..self.items.len()).flat_map(triangles).filter(|&(i, t)| self.material(i, t).name == "_ink").collect()
    }

    /// The next surface from a point that is not of ink, how far it is, and
    /// whether the ray leaves a body there.
    fn next(&self, o: V3, d: V3) -> Option<(Hit, f32, bool)> {
        let mut t = 2e-4;
        loop {
            let h = self.world.hit(Ray { o: o + d * t, d, tmin: 0.0, tmax: f32::INFINITY }, 0.0);
            let (i, tri) = (h.item as usize, h.tri as usize);
            t += h.t;
            self.items.get(i)?;
            if self.material(i, tri).name != "_ink" {
                return Some((h, t, self.face(i, tri).n.dot(d) > 0.0));
            }
            t += 2e-4;
        }
    }

    fn looks_out(&self, f: &Face) -> bool {
        self.next(f.m, f.n).is_none_or(|(_, far, leaves)| !leaves && far > 0.12)
    }

    /// How much of the ink is sunk in what it is printed on, and how much
    /// stands off it.
    fn misplaced(&self) -> [f32; 2] {
        let [mut faces, mut free, mut all, mut loose] = [0.0; 4];
        for (i, t) in self.ink() {
            let f = self.face(i, t);
            let near = |d: V3| self.next(f.m, d).is_some_and(|h| h.1 < 0.12);
            all += f.area;
            loose += if [V3::X, V3::Y, V3::Z, f.n].into_iter().any(|d| near(d) || near(-d)) { 0.0 } else { f.area };
            // Of a face and its back one looks out, if it is not sunk. Rims do
            // not count.
            if self.world.hit(Ray { o: f.m - f.n * 2e-4, d: -f.n, tmin: 0.0, tmax: 0.0135 }, 0.0).item != Hit::NONE {
                faces += f.area;
                free += if self.looks_out(&f) { f.area } else { 0.0 };
            }
        }
        [1.0 - 2.0 * free / faces, loose / all]
    }

    /// How bright the colour of a triangle is at a place on it.
    fn brightness(&self, i: usize, t: usize, [u, v]: [f32; 2]) -> f32 {
        let (mesh, m) = (&self.items[i].shape.mesh, self.material(i, t));
        let [a, b, c] = mesh.tri[t].map(|k| k as usize);
        let p = mesh.p[a] * (1.0 - u - v) + mesh.p[b] * u + mesh.p[c] * v;
        let uv: [f32; 2] = std::array::from_fn(|k| mesh.uv[a][k] * (1.0 - u - v) + mesh.uv[b][k] * u + mesh.uv[c][k] * v);
        let at = |i: Input, _: usize| match i {
            Input::U => uv[0],
            Input::V => uv[1],
            Input::Foot => 0.01,
            Input::Id => 0.5,
            i => em_field::at_point(i, p, 0.0),
        };
        let out = m.program.eval(1, at);
        let of = |s: Slot| m.slots.iter().position(|&o| o == s).map_or(0.0, |k| out[k][0]);
        v3(of(Slot::ColorR), of(Slot::ColorG), of(Slot::ColorB)).dot(v3(0.21, 0.72, 0.07))
    }

    /// How much of the ink is about as bright as what it is printed on.
    fn faint(&self) -> f32 {
        let [mut all, mut faint] = [0.0; 2];
        for (i, t) in self.ink() {
            let f = self.face(i, t);
            let Some((h, far, false)) = self.next(f.m, -f.n) else { continue };
            if far < 0.05 && self.looks_out(&f) {
                let [a, b] = [self.brightness(i, t, [0.33; 2]), self.brightness(h.item as usize, h.tri as usize, [h.u, h.v])];
                all += f.area;
                faint += if a.max(b) + 0.05 < 1.4 * (a.min(b) + 0.05) { f.area } else { 0.0 };
            }
        }
        faint / all
    }
}

/// Those of the films that make print of which `is_bad` says so.
fn bad(films: &[&str], is_bad: impl Fn(&Printed) -> Option<String> + Sync) -> Vec<String> {
    let told = par::map(films.len(), |i| is_bad(&Printed::new(films[i])).map(|how| format!("{}: {how}", films[i])));
    told.into_iter().flatten().collect()
}

#[test]
fn print_lies_on_what_it_is_printed_on() {
    let films = [
        "tin", "tin h 3.5 r 4.2", "tin badge 3 h 6", "packet w 6 h 8 d 3", "cereal_box kind 3 say \"Orchard Flakes\"", "milk_carton", "milk_carton w 5 d 5 h 10",
        "jam_jar", "jam_jar r 2 h 5", "spice_jar", "spice_jar h 5", "books 9", "newspaper", "receipt", "leaflet", "calendar w 12 h 8", "postcard",
        "calendar say \"AN OVERLONG MONTH NAME THAT NEVER ENDS\"",
    ];
    let faults = bad(&films, |p| {
        let [sunk, loose] = p.misplaced();
        (!(sunk < 0.03 && loose < 0.01)).then(|| format!("{sunk} sunk, {loose} loose"))
    });
    assert!(faults.is_empty(), "{faults:#?}");
}

/// On every ground that a label may have, and for a kind that is one too many.
#[test]
fn print_can_be_read() {
    let films = [
        "tin plan 0 badge 0", "tin plan 1 badge 1", "tin plan 2 badge 0", "tin plan 3 badge 2", "tin plan 4 badge 3", "tin plan 5 badge 0",
        "packet plan 0 badge 3", "packet plan 1 badge 2", "packet plan 2 badge 0", "packet plan 4 badge 1", "cereal_box", "milk_carton", "jam_jar", "spice_jar kind 10",
        "books 9", "newspaper", "receipt", "leaflet", "calendar kind 12", "postcard kind 4",
    ];
    let faults = bad(&films, |p| {
        let faint = p.faint();
        (!(faint < 0.05)).then(|| format!("{faint} faint"))
    });
    assert!(faults.is_empty(), "{faults:#?}");
}

/// The darkest fruits are still fruits with light on them, not one black blob.
#[test]
fn blackcurrants_on_a_label_can_be_told_apart() {
    let jar = Printed::new("jam_jar kind 2");
    let seen = |k: usize| {
        let o = v3((k % 20) as f32 * 0.07 - 0.7, 2.6 + (k / 20) as f32 * 0.06, 50.0);
        let h = jar.world.hit(Ray { o, d: -V3::Z, tmin: 0.0, tmax: f32::INFINITY }, 0.0);
        jar.brightness(h.item as usize, h.tri as usize, [h.u, h.v])
    };
    let lit = (0..400).filter(|&k| seen(k) > 0.04).count();
    assert!(lit > 200, "{lit} of 400 places are lit");
}
