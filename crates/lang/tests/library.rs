//! Every object of the standard library, as an author gets it without settings.

use em_base::{par, v3, Aabb, V3};
use em_field::Input;
use em_lang::{Cache, Film};
use em_scene::{Env, Item, Light, LightShape, Material, Scene, Slot};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::Arc;

/// Copies share their shapes.
fn triangles(items: &[Item]) -> usize {
    let shapes: HashMap<_, _> = items.iter().map(|i| (Arc::as_ptr(&i.shape), i.shape.mesh.tri.len())).collect();
    shapes.values().sum()
}

/// What fills the air does not end at the ground, where nobody sees it.
const AIRBORNE: [&str; 5] = ["rainfall", "snowfall", "leaffall", "motes", "fireflies"];

/// `tall 20` makes anything 20 cm tall, and `scale` and `turn` work on everything. An object
/// with a setting of that name would take the word for itself: a candle once had a flame of
/// 16 cm that way. One that has the word means the same by it.
#[test]
fn no_object_takes_a_word_for_itself_that_is_there_for_all() {
    let mut own = vec!["mug".to_string()];
    for file in std::fs::read_dir("std").unwrap() {
        for line in std::fs::read_to_string(file.unwrap().path()).unwrap().lines().filter(|l| l.starts_with("def ")) {
            let has = |word: &str| line.contains(&format!(" {word}="));
            assert!(!["turn", "tilt", "scale", "gap", "at"].iter().any(|w| has(w)), "{line}");
            if has("tall") || has("height") {
                own.push(line.split_whitespace().nth(1).unwrap().into());
            }
        }
    }
    for name in own {
        for tall in [9.0, 20.0] {
            let film = Film::compile(&format!("{name} tall {tall}\nvoid")).unwrap();
            let scene = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
            let top = scene.items.iter().flat_map(|i| i.shape.mesh.p.iter().map(|p| i.xf[0].point(*p).y)).fold(0.0, f32::max);
            assert!((0.97..1.1).contains(&(top / tall)), "{name} tall {tall} is {top} cm tall");
        }
    }
}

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
        for item in &scene.items {
            // Corner by corner: the box around a leaning box is too large.
            for p in &item.shape.mesh.p {
                b.grow(item.xf[0].point(*p));
            }
        }
        let triangles = triangles(&scene.items);
        let size = b.size().max_comp();
        if size > 1e5 {
            // Land to the horizon has hollows, and its price is per shot.
            return None;
        }
        // A flame hangs above its wick; a stone, a puddle or a soft loaf is let
        // into the ground.
        let stands = (-0.2 * size..0.03 * size).contains(&b.lo.y) || !scene.volumes.is_empty() || AIRBORNE.contains(&names[i]);
        (!stands || triangles > 400_000).then(|| format!("{}: from y {} up, {triangles} triangles", names[i], b.lo.y))
    });
    let faults: Vec<String> = faults.into_iter().flatten().collect();
    assert!(faults.is_empty(), "{faults:#?}");
}

/// Everybody sees through a bag of film: nothing in it may be further out than
/// that is on the same side and at the same height.
#[test]
fn what_is_in_a_bag_does_not_stick_out_of_it() {
    // Around which line each of them stands or lies, and along it.
    let upright: fn(V3) -> V3 = |p| p;
    let lying: fn(V3) -> V3 = |p| v3(p.z, p.x, p.y - 6.1);
    let bags = [("fruitbag", upright), ("fruitbag 12", upright), ("fruitbag 24", upright), ("breadbag 1", lying), ("breadbag", lying), ("breadbag 20", lying)];
    let faults = par::map(bags.len(), |i| {
        let (bag, along) = bags[i];
        let film = Film::compile(&format!("{bag} at 0,0\nvoid")).unwrap();
        let scene = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
        let side = |p: V3| ((p.x.atan2(p.z) * 24.0 / PI).round() as i32, p.y.round() as i32);
        let points = |item: &Item| -> Vec<V3> { item.shape.mesh.p.iter().map(|p| along(item.xf[0].point(*p))).collect() };
        let (skin, rest): (Vec<_>, Vec<_>) = scene.items.iter().partition(|i| i.materials[0].thin);
        let mut reach: HashMap<_, f32> = HashMap::new();
        for item in skin {
            let p = points(item);
            for t in &item.shape.mesh.tri {
                let [a, b, c] = t.map(|k| p[k as usize]);
                for (i, j) in (0..=8).flat_map(|i| (0..=8 - i).map(move |j| (i as f32 / 8.0, j as f32 / 8.0))) {
                    let q = a + (b - a) * i + (c - a) * j;
                    let r = reach.entry(side(q)).or_default();
                    *r = r.max(q.x.hypot(q.z));
                }
            }
        }
        let out = |p: V3| p.x.hypot(p.z) - reach.get(&side(p)).copied().unwrap_or(0.0);
        let most = rest.into_iter().flat_map(points).map(out).fold(0.0, f32::max);
        (most > 0.35).then(|| format!("{bag}: {most} cm"))
    });
    let faults: Vec<String> = faults.into_iter().flatten().collect();
    assert!(faults.is_empty(), "{faults:#?}");
}

/// An apron is cut out of its cloth by what it is made of. That must not take
/// its loop away, too, or it hangs in the air.
#[test]
fn an_apron_hangs_from_its_hook() {
    let scene = Film::compile("apron\nvoid").unwrap().stage(0, Cache::default()).unwrap().scene(0).unwrap();
    let mut high = 0.0f32;
    for (item, (k, cloth)) in scene.items.iter().flat_map(|i| i.materials.iter().enumerate().map(move |m| (i, m))) {
        let mesh = &item.shape.mesh;
        let left = cloth.program.eval(mesh.p.len(), |input, k| match input {
            Input::U => mesh.uv[k][0],
            Input::V => mesh.uv[k][1],
            _ => 0.0,
        });
        let cut = cloth.slots.iter().position(|s| *s == Slot::Opacity);
        for (t, _) in mesh.tri.iter().zip(&mesh.slot).filter(|(_, s)| cloth.name == "_aproncloth" && **s as usize == k) {
            let seen = t.iter().map(|p| *p as usize).filter(|p| cut.is_none_or(|c| left[c][*p] > 0.5));
            high = seen.map(|p| mesh.p[p].y).fold(high, f32::max);
        }
    }
    assert!(high > 101.0, "it ends at {high} cm");
}

/// Land and weather, which stay what they are.
const LAND: [&str; 12] =
    ["meadow", "forest", "stones", "bush", "tree", "ground", "fallingwater", "rainfall", "snowfall", "leaffall", "motes", "fireflies"];

#[test]
fn what_is_said_of_any_object_shows_on_it_or_is_refused() {
    let library = Film::compile("").unwrap();
    let [names, ..] = library.vocabulary();
    let names: Vec<&str> = names.into_iter().filter(|n| !LAND.contains(n)).collect();
    let faults = par::map(names.len(), |i| {
        // What its surfaces look like at a few points, whatever they are called.
        let looks = |words: &str| {
            let film = Film::compile(&format!("{} {words}\nvoid", names[i])).unwrap();
            let scene = film.stage(0, Cache::default())?.scene(0)?;
            let points = |input: em_field::Input, k: usize| (input as usize * 31 + k * 47) as f32 * 0.618 % 1.0 * 12.0 - 4.0;
            let look = |m: &Arc<Material>| {
                let inside = m.interior.map_or(Default::default(), |i| i.absorb);
                (m.slots.iter().map(|s| *s as usize).collect::<Vec<_>>(), m.program.eval(400, points), inside)
            };
            Ok::<_, Vec<em_lang::Error>>(scene.items.iter().flat_map(|i| i.materials.iter().map(look)).collect::<Vec<_>>())
        };
        let plain = looks("").unwrap();
        let blind = |words: &&str| match looks(words) {
            Ok(told) => told == plain,
            Err(e) => e.len() != 1 || e[0].span.file != 0 || e[0].span.col as usize != names[i].len() + 2 || !e[0].msg.contains("would change nothing"),
        };
        let vain: Vec<&str> = ["#d0208a", "copper", "wet", "misted"].into_iter().filter(blind).collect();
        (!vain.is_empty()).then(|| format!("{}: {vain:?}", names[i]))
    });
    let faults: Vec<String> = faults.into_iter().flatten().collect();
    assert!(faults.is_empty(), "{faults:#?}");
}

/// A name in a material that also is one of its properties sets that: a bright patch behind the letters must not be called `glow`.
#[test]
fn print_has_no_light_of_its_own() {
    for thing in ["tin", "packet", "cereal_box", "milk_carton", "jam_jar", "spice_jar", "newspaper", "leaflet", "receipt", "calendar", "postcard", "books 9"] {
        let film = Film::compile(&format!("{thing}\nvoid")).unwrap();
        let items = film.stage(0, Cache::default()).unwrap().scene(0).unwrap().items;
        assert!(!items.iter().flat_map(|i| &i.materials).any(|m| m.emits()), "{thing} shines");
    }
}

/// In no cupboard stand two tins of one print. What is said is what they are called.
#[test]
fn printed_things_differ_and_bear_the_name_they_are_given() {
    let named = ["tin", "packet", "cereal_box", "milk_carton", "jam_jar", "spice_jar", "newspaper", "leaflet", "receipt", "calendar", "postcard"];
    let size = |src: String| {
        let film = Film::compile(&format!("{src}\nvoid")).unwrap();
        triangles(&film.stage(0, Cache::default()).unwrap().scene(0).unwrap().items)
    };
    for thing in named {
        let called = |name: &str| size(format!("{thing} say \"{name}\""));
        assert!(called("COCOA") != called("I"), "{thing} does not say its name");
        // Two of one print would share all their shapes.
        let one = size(format!("{thing} at 0,0"));
        assert!(size(format!("for i 2\n  {thing} at i*60,0")) > one, "{thing} comes in one print only");
    }
}

#[test]
fn every_fixture_shines_from_where_it_is_asked_to_stand() {
    let library = Film::compile("").unwrap();
    let [.., names] = library.vocabulary();
    let faults = par::map(names.len(), |i| {
        let film = Film::compile(&format!("ball 3\nlight {} left\nvoid", names[i])).unwrap();
        let scene = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
        let triangles = triangles(&scene.items);
        let left = |l: &Light| match l.shape {
            LightShape::Rect { c, .. } | LightShape::Disc { c, .. } | LightShape::Sphere { c, .. } => c.x < 0.0,
            _ => false,
        };
        let lamps = scene.lamps();
        let good = !lamps.is_empty() && lamps.iter().all(left) && triangles < 700_000;
        (!good).then(|| format!("{}: {} lamps, {triangles} triangles", names[i], lamps.len()))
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

#[test]
fn every_place_offers_a_lit_table_and_is_mostly_a_picture() {
    let library = Film::compile("").unwrap();
    let [.., places, _] = library.vocabulary();
    let faults = par::map(places.len(), |i| {
        if places[i] == "void" {
            return None;
        }
        let film = Film::compile(&format!("mug\n{}", places[i])).unwrap();
        let near = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
        // A small room can be real as a whole.
        let far = match &near.env {
            Env::Backdrop(b) => &b.scene,
            _ => &near,
        };
        // The mug stands at the origin, on something larger than itself.
        let holds = |i: &Item| {
            let b = i.shape.bounds().transformed(&i.xf[0]);
            b.size().x > 30.0 && b.lo.max(-b.hi).max_comp() < 0.1
        };
        let triangles = triangles(&far.items);
        // Crumbs and such do not count.
        let things = |s: &Scene| s.items.iter().filter(|i| i.shape.bounds().size().max_comp() > 2.0).count();
        let (n, f) = (things(&near), things(far));
        let lit = !far.lights.is_empty() || matches!(far.env, Env::Sky(_));
        let good = near.items.iter().any(holds) && lit && (n < f || std::ptr::eq(far, &near)) && triangles < 1_200_000;
        (!good).then(|| format!("{}: {n} things near, {f} far with {triangles} triangles, lit: {lit}", places[i]))
    });
    let faults: Vec<String> = faults.into_iter().flatten().collect();
    assert!(faults.is_empty(), "{faults:#?}");
}

/// A candle sheds the light of one candela all around, some 12.6 lumens.
#[test]
fn a_candle_is_as_bright_as_a_candle() {
    let film = Film::compile("candle").unwrap();
    let mut stage = film.stage(0, Cache::default()).unwrap();
    let shed = |l: &Light| match l.shape {
        LightShape::Sphere { r, .. } => l.emit.luma() * 4.0 * (PI * r * 0.01).powi(2),
        _ => 0.0,
    };
    // Its flame comes after the lamps of the place it stands in.
    let flames = |s: em_scene::Scene| s.lamps().iter().skip(s.lights.len()).map(shed).sum();
    let lumens: Vec<f32> = [0, 5, 9].map(|f| flames(stage.scene(f).unwrap())).to_vec();
    assert!(lumens.iter().all(|l| (10.0..15.0).contains(l)), "{lumens:?} lumens");
}
