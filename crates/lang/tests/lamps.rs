//! The light of a lamp gets out of it, and what a lamp is made of.

use em_base::{hash::Rng, v3};
use em_geo::{Placed, Ray, World};
use em_lang::{Cache, Film};
use em_scene::{LightShape, Scene};
use std::f32::consts::TAU;

/// Share of the light of every bulb that begins inside of a solid: rays from
/// there leave the first surface they meet.
fn buried(s: &Scene) -> Vec<f32> {
    const RAYS: usize = 256;
    let world = World::new(s.items.iter().map(|i| Placed::new(i.shape.clone(), i.xf[0], i.xf[0])).collect());
    let mut rng = Rng::new(7);
    let mut shares = vec![];
    for (k, l) in s.lights.iter().enumerate() {
        let LightShape::Sphere { c, r } = l.shape else { continue };
        let inside = (0..RAYS).filter(|_| {
            let mut any = || {
                let (z, a) = (1.0 - 2.0 * rng.f(), TAU * rng.f());
                let q = (1.0f32 - z * z).max(0.0).sqrt();
                v3(q * a.cos(), q * a.sin(), z)
            };
            let n = any();
            let d = (n + any() * 0.999).norm();
            let mut from = r * 0.002;
            loop {
                let h = world.hit(Ray { o: c + n * r, d, tmin: from, tmax: f32::INFINITY }, 0.0);
                match s.items.get(h.item as usize) {
                    Some(i) if i.light == Some(k as u32) => from = h.t + 1e-4,
                    Some(i) => {
                        let [a, b, c] = i.shape.mesh.corners(h.tri as usize, 0.0).map(|p| i.xf[0].point(p));
                        return (b - a).cross(c - a).dot(d) > 0.0;
                    }
                    None => return false,
                }
            }
        });
        shares.push(inside.count() as f32 / RAYS as f32);
    }
    shares
}

/// In every height that the places of the library ask for.
#[test]
fn bulbs_are_not_buried_in_their_lamps() {
    for lamp in ["tablelamp", "tablelamp h=36", "tablelamp h=32", "floorlamp", "lamp", "pendant"] {
        let scene = Film::compile(&format!("{lamp}\nvoid")).unwrap().stage(0, Cache::default()).unwrap().scene(0).unwrap();
        let shares = buried(&scene);
        assert!(!shares.is_empty() && shares.iter().all(|s| *s < 0.1), "{lamp}: {shares:?} of the light begins inside of something");
    }
}

/// White glass, be it in a thing of rubber, unless the line of the lamp names something:
/// that is seen when it is out. A film in which no lamp is ever out has no such glass, or
/// its pictures would not be bit for bit what they were.
#[test]
fn lamps_are_of_white_glass_or_of_what_they_say() {
    let of = |lamp: &str, shot: &str| {
        let film = format!("def hung : rubber\n  box 2\n  {lamp} at 0,5,0\nhung\nvoid\n{shot}");
        let scene = Film::compile(&film).unwrap().stage(0, Cache::default()).unwrap().scene(0).unwrap();
        let lamp = scene.items.iter().find(|i| i.light.is_some()).expect("there is a lamp");
        lamp.materials[0].name.clone()
    };
    let lamps = ["bulb 3 lumens 400", "panel 5,5 nits 4000", "bulb 3 lumens 400 brass"];
    let [flight, usual] = ["  flight 1ns", ""].map(|l| lamps.map(|lamp| of(lamp, &format!("shot 1s 50mm on hung\n{l}"))));
    assert_eq!((flight, usual), (["opal", "opal", "brass"].map(Into::into), ["rubber"; 3].map(Into::into)));
}
