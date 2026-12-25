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
    let stalks: Vec<_> = s.items.iter().filter(|i| i.shape.mesh.bounds().size().x < 1.0).collect();
    assert!(stalks.len() > 50, "{}", stalks.len());
    assert!(stalks.iter().all(|i| i.xf[0].o.x.abs() > 29.0 || i.xf[0].o.z.abs() > 29.0));
}
