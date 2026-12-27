//! Everything that moves can be drawn at every frame. A film is rendered for
//! hours: whatever fails only in frame 97 must fail here.

use em_lang::{Cache, Film};
use std::sync::Arc;

fn every_frame(src: &str) {
    let film = Film::compile(&format!("{src}\nvoid")).unwrap_or_else(|e| panic!("{e:?}"));
    let mut stage = film.stage(0, Cache::default()).unwrap_or_else(|e| panic!("{e:?}"));
    for f in 0..film.frames(0) {
        stage.scene(f).unwrap_or_else(|e| panic!("frame {f}: {e:?}"));
    }
}

#[test]
fn a_vessel_fills_with_a_cloud_in_it() {
    every_frame("shot 2.5s\n  table\n    mug\n      pour coffee in mug after -.3 for 1.5 rate 90 from 0,16,0\n      pour milk in mug after 1.6 for .5 rate 20\n      steam on mug");
}

#[test]
fn a_glass_is_poured_with_ice_in_it() {
    every_frame("shot 2s\n  table\n    w = wineglass\n      pour wine in w for 1.5 rate 60 from 1,14,0\n    tumbler with water 60%\n      drop 2 ice_cube over .5 from 9");
}

#[test]
fn syrup_runs_down_a_stack() {
    every_frame("shot 2s\n  plate\n    stack 3 pancake\n      butter\n      pour syrup on butter from 12 rate 20");
}

#[test]
fn things_fall_and_are_pushed_over() {
    every_frame("shot 2s\n  table\n    bowl glass\n      drop 8 blueberry over 1 from 18\n    box 2,6,1 loose push 60,0,0 at 20,0");
}

/// Whatever has the time in its shape moves while the shutter is open, and
/// past shapes are forgotten: there are hundreds of thousands in a long film.
#[test]
fn shapes_that_follow_the_clock_blur_and_are_not_hoarded() {
    let film = Film::compile("ball 3+t seg 64\nball 2 at 9,0,0\nvoid\nshot 4s from 0,5,60 to 0,5,50").unwrap();
    let mut stage = film.stage(0, Cache::default()).unwrap();
    let mut held = vec![];
    for f in 0..8 {
        let scene = stage.scene(f).unwrap();
        let [grows, stays] = [0, 1].map(|i| scene.items[i].shape.clone());
        // Half a frame's time is its growth.
        let most = grows.mesh.motion.iter().map(|m| m.len()).fold(0.0, f32::max);
        assert!((0.015..0.05).contains(&most), "{most} cm in frame {f}");
        assert!(stays.mesh.motion.is_empty());
        held.push(Arc::downgrade(&grows));
        held.push(Arc::downgrade(&stays));
    }
    let left = held.iter().step_by(2).filter(|s| s.upgrade().is_some()).count();
    assert!(left <= 1, "{left} of the shapes it had are still there");
    assert!(held.iter().skip(1).step_by(2).all(|s| s.ptr_eq(&held[1])), "what stays the same is built once");
}

/// A surface that is given by a formula is made anew for every instant.
#[test]
fn formulas_for_shapes_follow_the_clock() {
    let film = Film::compile("height 10,10 .4*t*p.x res 1\nvoid\nshot 2s from 0,5,60").unwrap();
    let mut stage = film.stage(0, Cache::default()).unwrap();
    for f in [0, 24, 36] {
        let mesh = stage.scene(f).unwrap().items[0].shape.mesh.clone();
        let (high, rise) = mesh.p.iter().zip(&mesh.motion).fold((0.0f32, 0.0f32), |(h, r), (p, m)| (h.max(p.y), r.max(m.y)));
        assert!((high - 2.0 * f as f32 / 24.0).abs() < 1e-3, "{high} cm in frame {f}");
        assert!((rise - 2.0 / 48.0).abs() < 1e-3, "it rises by {rise} cm while the shutter is open");
    }
}
