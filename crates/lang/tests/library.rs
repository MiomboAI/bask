//! Every object of the standard library, as an author gets it without settings.

use em_base::{par, Aabb};
use em_lang::{Cache, Film};
use em_scene::{Light, LightShape};
use std::collections::HashMap;
use std::sync::Arc;

#[test]
fn every_object_builds_stands_on_the_ground_and_stays_affordable() {
    let library = Film::compile("").unwrap();
    let [names, ..] = library.vocabulary();
    let faults = par::map(names.len(), |i| {
        let film = Film::compile(&format!("{}\nvoid", names[i])).unwrap();
        let mut stage = film.stage(0, Cache::default()).unwrap();
        let scene = match stage.scene(0) {
            Ok(s) => s,
            Err(e) => return Some(format!("{}: {e:?}", names[i])),
        };
        let mut b = Aabb::EMPTY;
        // Copies share their shapes.
        let mut shapes = HashMap::new();
        for item in &scene.items {
            // Corner by corner: the box around a leaning box is too large.
            for p in &item.shape.mesh.p {
                b.grow(item.xf[0].point(*p));
            }
            shapes.insert(Arc::as_ptr(&item.shape), item.shape.mesh.tri.len());
        }
        let triangles: usize = shapes.values().sum();
        let size = b.size().max_comp();
        if size > 1e5 {
            // Land to the horizon has hollows, and its price is per shot.
            return None;
        }
        // A flame hangs above its wick; a stone, a puddle or a soft loaf is let
        // into the ground.
        let stands = (-0.2 * size..0.03 * size).contains(&b.lo.y) || !scene.volumes.is_empty();
        (!stands || triangles > 400_000).then(|| format!("{}: from y {} up, {triangles} triangles", names[i], b.lo.y))
    });
    let faults: Vec<String> = faults.into_iter().flatten().collect();
    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn every_fixture_shines_from_where_it_is_asked_to_stand() {
    let library = Film::compile("").unwrap();
    let [.., names] = library.vocabulary();
    let faults = par::map(names.len(), |i| {
        let film = Film::compile(&format!("ball 3\nlight {} left\nvoid", names[i])).unwrap();
        let scene = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
        let triangles: usize = scene.items.iter().map(|i| i.shape.mesh.tri.len()).sum();
        let left = |l: &Light| match l.shape {
            LightShape::Rect { c, .. } | LightShape::Disc { c, .. } | LightShape::Sphere { c, .. } => c.x < 0.0,
            _ => false,
        };
        let good = !scene.lights.is_empty() && scene.lights.iter().all(left) && triangles < 700_000;
        (!good).then(|| format!("{}: {} lights, {triangles} triangles", names[i], scene.lights.len()))
    });
    let faults: Vec<String> = faults.into_iter().flatten().collect();
    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn nothing_in_the_library_replaces_something_else() {
    let mut seen = HashMap::new();
    for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/std")).unwrap() {
        let path = file.unwrap().path();
        for line in std::fs::read_to_string(&path).unwrap().lines() {
            let mut words = line.split([' ', '=']);
            let (kind, name) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
            if ["mat", "mod", "def", "set", "look", "fixture"].contains(&kind) {
                let before = seen.insert((kind.to_string(), name.to_string()), path.clone());
                assert!(before.is_none(), "{kind} {name} is defined in {before:?} and in {path:?}");
            }
        }
    }
    assert!(seen.len() > 100);
}
