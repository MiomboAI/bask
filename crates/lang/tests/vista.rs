//! Land to the horizon and what grows on it.

use em_lang::{Cache, Film};
use em_scene::Scene;

fn scenes(src: &str, times: &[f32]) -> Vec<Scene> {
    let film = Film::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
    let mut stage = film.stage(0, Cache::default()).unwrap_or_else(|e| panic!("{e:?}"));
    times.iter().map(|&t| stage.scene_between(t, t + 0.02).unwrap_or_else(|e| panic!("{e:?}"))).collect()
}

const VIEW: &str = "shot 4s 35mm from 0,160,400 to 0,20,0\n";

#[test]
fn things_stand_on_the_land() {
    let slope = format!("land p.x*.2+p.z*.1\nball 10 at 100,50\n{VIEW}");
    let s = &scenes(&slope, &[0.0])[0];
    let ball = s.items.iter().map(|i| i.xf[0].o).find(|o| (o.x - 100.0).abs() < 1.0).expect("the ball");
    // Its lowest point touches the plane beside it.
    assert!((ball.y - 25.0).abs() < 2.0, "{ball:?}");
    let level = &scenes(&format!("land 500+30*fbm(p*.01)\nball 10\n{VIEW}"), &[0.0])[0];
    let ball = level.items.iter().min_by(|a, b| a.xf[0].o.len().total_cmp(&b.xf[0].o.len())).unwrap();
    assert!(ball.xf[0].o.y.abs() < 12.0, "the subject stays at the height it was given");
}

#[test]
fn a_meadow_repeats_a_few_beds_and_never_pops() {
    let src = format!("def stalk crowd=1 h=12\n  blades 12 h width .5*crowd radius 4*crowd seed 0..999\nland\nsow stalk every 6\nball 30\n{VIEW}");
    let s = scenes(&src, &[0.0, 3.0]);
    let ids = |s: &Scene| s.items.iter().map(|i| i.id).collect::<Vec<_>>();
    assert_eq!(ids(&s[0]), ids(&s[1]));
    // Far more plants than geometry for them.
    let mut kept: Vec<_> = s[0].items.iter().map(|i| (std::sync::Arc::as_ptr(&i.shape), i.shape.mesh.tri.len())).collect();
    let shown: usize = kept.iter().map(|k| k.1).sum();
    kept.sort();
    kept.dedup();
    let held: usize = kept.iter().map(|k| k.1).sum();
    assert!(shown > 10_000_000 && held < 3_000_000, "{shown} shown, {held} held");
    // Wind moves them between the two instants of the shutter and over time.
    let moved = s[0].items.iter().filter(|i| i.xf[0].y != i.xf[1].y).count();
    assert!(moved * 2 > s[0].items.len());
}

#[test]
fn nothing_grows_through_things() {
    let src = format!("def stalk h=12\n  cyl .2 h\nland\nsow stalk every 5 to 6m sway 0\nbox 60,20,60\n{VIEW}");
    let s = &scenes(&src, &[0.0])[0];
    let stalks = s.items.iter().filter(|i| i.shape.mesh.bounds().size().y < 15.0 && i.shape.mesh.bounds().size().x < 1e3);
    let away: Vec<f32> = stalks.flat_map(|i| i.shape.mesh.p.iter().map(|p| i.xf[0].point(*p))).map(|p| p.x.abs().max(p.z.abs())).collect();
    let near = away.iter().fold(f32::INFINITY, |a, &b| a.min(b));
    assert!(near > 29.0 && near < 34.0, "{near}");
}

#[test]
fn the_sea_moves_with_the_clock_and_floats_things() {
    let s = scenes(&format!("sea fetch 80 swell 0 breeze 6\nball 30\n{VIEW}"), &[0.0, 1.0]);
    let sea = |s: &Scene| s.items.iter().find(|i| i.shape.mesh.bounds().size().x > 1e5).expect("the sea").shape.clone();
    let (a, b) = (sea(&s[0]), sea(&s[1]));
    // The same net, elsewhere, on its way while the shutter is open.
    assert_eq!(a.mesh.tri, b.mesh.tri);
    assert!(a.mesh.p.iter().zip(&b.mesh.p).any(|(a, b)| (*a - *b).len() > 2.0));
    assert_eq!(a.mesh.motion.len(), a.mesh.p.len());
    assert!(a.mesh.motion.iter().any(|m| m.len() > 0.1));
    // Things stand on its mean level.
    let ball = s[0].items.iter().find(|i| i.shape.mesh.bounds().size().x < 100.0).unwrap();
    assert!(ball.xf[0].o.y.abs() < 1.0, "{:?}", ball.xf[0].o);
}

#[test]
fn water_covers_the_land_below_it() {
    let src = format!("land p.x*.2 level -40\nsea swell 0 breeze 1\nbox 10 at -100,100\nbox 12 at 400,100\n{VIEW}");
    let s = &scenes(&src, &[0.0])[0];
    let stands = |x: f32| s.items.iter().map(|i| i.xf[0].o).find(|o| (o.x - x).abs() < 1.0 && (o.z - 100.0).abs() < 1.0).unwrap().y;
    assert!(stands(-100.0).abs() < 1.0, "on the water, {}", stands(-100.0));
    assert!((stands(400.0) - 40.0).abs() < 2.0, "on the shore, {}", stands(400.0));
}
