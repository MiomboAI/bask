//! From traced frames to clean light, whether every pixel has a path of its own
//! or some have none.

use em_base::{hash::Rng, v3, Xf, V3};
use em_post::{denoise, Plate};
use em_render::{Frame, Projection, Squares};

const W: usize = 96;
const H: usize = 64;
/// Light that falls on body and gloss everywhere.
const FALLS: [f32; 2] = [1.0, 5.0];

/// Is there the board, or the wall behind it?
fn board(i: usize) -> bool {
    (W / 4..W * 3 / 4).contains(&(i % W)) && (H / 4..H * 3 / 4).contains(&(i / W))
}

/// Reflectances of a pale board with little gloss, and of a dark red wall with
/// much.
fn reflects(board: bool) -> [V3; 2] {
    if board { [v3(0.8, 0.75, 0.7), V3::splat(0.04)] } else { [v3(0.3, 0.05, 0.05), V3::splat(0.2)] }
}

/// The board before the wall. Every pixel is looked at twice; one of each
/// square of `side` pixels has a path, which brings half as much light again as
/// there is, or half as little.
fn frame(side: usize, seed: usize) -> Frame {
    let mut f = Frame { squares: Squares::new(W, H, side), ..Frame::new(W, H) };
    let view = Projection::new(&f.camera, W, H);
    let px = 1.0 / (view.of(v3(1.0, 0.0, -100.0)).unwrap().0 - view.of(v3(0.0, 0.0, -100.0)).unwrap().0);
    f.items = vec![(1, Xf::ID), (2, Xf::ID)];
    for i in 0..W * H {
        let (x, y, on) = (i % W, i / W, board(i));
        let met = reflects(on);
        f.item[i] = on as u32;
        f.pos[i] = v3((x as f32 + 0.5 - W as f32 * 0.5) * px, -(y as f32 + 0.5 - H as f32 * 0.5) * px, -100.0);
        f.air.light.count[i] = 2;
        [f.guides.body[i], f.guides.gloss[i]] = met;
        (f.guides.normal[i], f.guides.depth[i]) = if on { (V3::Z, 6.0) } else { (V3::X, 7.0) };
        if side == 1 || x % 2 + y % 2 * 2 == (seed + x / 2 + y / 2) % 4 {
            let mut r = Rng::new((seed * W * H + i) as u32);
            for (k, l) in f.lit.iter_mut().enumerate() {
                let light = met[k] * (FALLS[k] * (0.5 + r.f()));
                (l.light.count[i], l.light.mean[i], l.light.peak[0][i]) = (1, light, light);
                l.met[i] = met[k];
            }
        }
    }
    f
}

#[test]
fn clean_light_is_what_falls_there() {
    for side in [1, 2] {
        let window: Vec<Plate> = (0..5).map(|k| Plate::new(&frame(side, k))).collect();
        // By how much light on the wall and on the board is off, on average
        // and by pixel, away from the sides of the picture.
        let error = |frames: &[Plate], mid: usize| {
            let out = denoise(frames, mid);
            [false, true].map(|on| {
                let inner = (0..W * H).filter(|i| board(*i) == on && (6..W - 6).contains(&(i % W)) && (6..H - 6).contains(&(i / W)));
                let [body, gloss] = reflects(on);
                let truth = body * FALLS[0] + gloss * FALLS[1];
                let off: Vec<f32> = inner.map(|i| ((out[i] - truth) / truth).dot(V3::splat(1.0 / 3.0))).collect();
                let mean = |f: &dyn Fn(&f32) -> f32| off.iter().map(f).sum::<f32>() / off.len() as f32;
                [mean(&|o| *o), mean(&|o| o * o).sqrt()]
            })
        };
        let (alone, together) = (error(&window[2..3], 0), error(&window, 2));
        for [mean, far] in alone.into_iter().chain(together) {
            assert!(mean.abs() < 0.03 && far < 0.04, "side {side}: light is off by {mean} on average, by {far} at a pixel");
        }
        let [alone, together] = [alone, together].map(|e| e[0][1].hypot(e[1][1]));
        assert!(together < alone * 0.7, "side {side}: {alone} by itself, {together} with four other frames");
    }
}
