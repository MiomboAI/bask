//! A picture whose pixels share their paths has the light and the edges of one
//! whose pixels do not.

use em_base::V3;
use em_lang::{Cache, Film};
use em_post::{denoise, meter, Plate};
use em_render::{render, Settings, ShotCache};

const W: usize = 128;
const H: usize = 72;

/// A slab, dark on the left and pale on the right, and a ball that throws a
/// shadow on it.
const FILM: &str = "mat halves
  color = mix(rgb(.1,.1,.1),rgb(.7,.7,.7),step(0,p.x))
  rough = .8
box 60 1 60 halves at 0,-1,0
ball 5 white at 9,0
light left
camera 50mm f16 from 0,30,45 on 0,0,0
void
";

/// Root of the mean square of relative differences in some columns of the lower
/// third, where there is nothing but the two halves.
fn off(px: &[f32], truth: &[f32], columns: impl Fn(usize) -> bool) -> f32 {
    let below = (W * 2 * H / 3..W * H).filter(|i| columns(i % W));
    let all: Vec<f32> = below.map(|i| (px[i] / truth[i] - 1.0).powi(2)).collect();
    (all.iter().sum::<f32>() / all.len() as f32).sqrt()
}

#[test]
fn shared_paths_show_the_same_picture() {
    let film = Film::compile(FILM).unwrap_or_else(|e| panic!("{e:?}"));
    let mut stage = film.stage(0, Cache::default()).unwrap_or_else(|e| panic!("{e:?}"));
    let scene = stage.scene(0).unwrap_or_else(|e| panic!("{e:?}"));
    let mut cache = ShotCache::default();
    // As in a film, from three frames, and what a meter reads of the last.
    let mut picture = |paths: f32| -> (Vec<f32>, f32) {
        let set = |seed: u32| Settings { w: W, h: H, seed, ..Settings::default() }.with_paths(paths);
        let frames: Vec<_> = (0..3).map(|seed| render(&scene, &mut cache, &set(seed))).collect();
        let px: Vec<V3> = denoise(&frames.iter().map(Plate::new).collect::<Vec<_>>(), 1);
        (px.iter().map(|p| p.luma()).collect(), meter(&frames[2..], &scene.look).scale)
    };
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    let (truth, exposure) = picture(64.0);
    for paths in [0.25, 0.5, 0.75] {
        let (px, scale) = picture(paths);
        let (all, scale) = (mean(&px) / mean(&truth), scale / exposure);
        let apart = |x: usize| x.abs_diff(W / 2);
        let (flat, edge) = (off(&px, &truth, |x| apart(x) > 4), off(&px, &truth, |x| apart(x) <= 4 && apart(x) > 1));
        assert!((all - 1.0).abs() < 0.02, "{paths}: {all} times the light");
        assert!((scale - 1.0).abs() < 0.05, "{paths}: exposed {scale} times as long");
        assert!(flat < 0.02, "{paths}: even parts are off by {flat}");
        assert!(edge < 0.03, "{paths}: beside the edge it is off by {edge}");
    }
}
