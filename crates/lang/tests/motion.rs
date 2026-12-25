//! Everything that moves can be drawn at every frame. A film is rendered for
//! hours: whatever fails only in frame 97 must fail here.

use em_lang::{Cache, Film};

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
