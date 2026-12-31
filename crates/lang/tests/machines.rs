//! Do the parts of machines fit into each other? The distance between them is
//! measured as the simulations do, in eight positions of a turn.

use em_base::{Aabb, V3};
use em_geo::Mesh;
use em_lang::{Cache, Film};
use em_scene::Item;
use em_sim::sdf::distance;

fn items(src: &str) -> Vec<Item> {
    let film = Film::compile(&format!("void\n{src}\nshot 1s")).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    film.stage(0, Cache::default()).and_then(|mut s| s.scene(0)).unwrap_or_else(|e| panic!("{src}: {e:?}")).items
}

/// The least distance between two bodies within a box, less than nothing where
/// one is in the other.
fn gap(a: &Item, b: &Item, room: Aabb) -> f32 {
    let field = distance(&[(&a.shape.mesh, a.xf[0])], room, 0.004, 0.06);
    let m: &Mesh = &b.shape.mesh;
    let mut least = f32::INFINITY;
    for t in 0..m.tri.len() {
        let [p, q, r] = m.corners(t, 0.0).map(|c| b.xf[0].point(c));
        for i in 0..=12 {
            for j in 0..=12 - i {
                let at = (p * i as f32 + q * j as f32 + r * (12 - i - j) as f32) / 12.0;
                if room.holds(at) {
                    least = least.min(field.sample(at).0);
                }
            }
        }
    }
    least
}

fn around(at: V3, half: V3) -> Aabb {
    Aabb::new(at - half, at + half)
}

#[test]
fn gears_run_in_each_other_and_in_a_ring() {
    let there = |g: f32, what: &str| assert!(g > 0.3 * 0.04 && g < 0.7 * 0.04, "{what}: {g} cm between teeth with a play of .04");
    for k in 0..8 {
        // Eight steps from one tooth to the next.
        let turn = 18.0 * k as f32 / 8.0;
        for n in [20, 21] {
            let r = 0.1 * n as f32;
            let pair = items(&format!("gear {n} {r} .8 play .04 turn {turn}\ngear 30 3 .8 play .04 beside {n} at {},0 turn {}", r + 3.0, -turn * r / 3.0));
            there(gap(&pair[0], &pair[1], around(V3::new(r, 0.4, 0.0), V3::new(0.3, 0.05, 0.6))), &format!("{n} and 30 teeth turned by {turn}"));
        }
        let ring = items(&format!("gear 20 2 .8 play .04 at 0,4 turn {turn}\nringgear 60 6 .8 mate 20 play .04 at 0,0 turn {}", turn * 20.0 / 60.0));
        there(gap(&ring[0], &ring[1], around(V3::new(0.0, 0.4, 6.0), V3::new(0.6, 0.05, 0.4))), &format!("ring turned by {turn}"));
    }
}

/// The hub ends where the spokes are, or as far out as its hole needs.
#[test]
fn the_hub_of_a_gear_is_a_wall_round_its_hole() {
    for bore in [0.05, 0.12, 0.3, 0.39, 0.4, 0.41, 0.6, 0.9, 1.2] {
        let gear = &items(&format!("gear n 20 r 2 bore {bore}"))[0];
        // Nothing else ends as high as the hub: the axle is taller, the wheel lower.
        let mesh: &Mesh = &gear.shape.mesh;
        let out = mesh.p.iter().filter(|p| (p.y - 0.625).abs() < 0.01).map(|p| p.x.hypot(p.z)).fold(0.0, f32::max);
        assert!(out > bore + 0.1 && out < 1.8, "bore {bore}: the hub ends {out} cm from the middle");
    }
}

#[test]
fn a_nut_turns_on_its_bolt() {
    for k in 0..8 {
        let (pitch, share) = (0.15, k as f32 / 8.0);
        // Up by a turn and a part of one.
        let y = 1.0 + pitch * share;
        let on = |turn: f32| {
            let i = items(&format!("bolt .5 3 pitch {pitch} at 0,0\nnut bore .5 pitch {pitch} play .02 at 0,{y},0 turn {turn}"));
            gap(&i[0], &i[1], around(V3::new(0.0, y + 0.3, 0.45), V3::new(0.1, 0.15, 0.15)))
        };
        let g = on(-360.0 * y / pitch);
        assert!(g > 0.8 * 0.02 && g < 1.2 * 0.02, "{share} of a turn: {g} cm between the threads with a play of .02");
        // Half a turn off, the threads are in each other.
        assert!(on(180.0 - 360.0 * y / pitch) < -0.01);
    }
}

#[test]
fn what_cannot_turn_is_told() {
    let told = |s: &str| Film::compile(&format!("void\n{s}\nshot 1s")).expect("compiles").proofread().iter().map(|e| e.msg.clone()).collect::<Vec<_>>().join("; ");
    for (line, what) in [
        ("cog 4 2 .5", "a wheel that turns another has 6 to 240 teeth, not 4"),
        ("cog 60 6 .5 mate 3", "6 to 240 teeth, not 3"),
        // With fewer teeth than it should have it would not fit what it runs in.
        ("gear 300 30", "gear cannot be made like this: a wheel that turns another has 6 to 240 teeth, not 300"),
        ("ringgear 60 6 mate 5", "6 to 240 teeth, not 5"),
        ("cog 20 2 .5 hole 1.9", "hole 1.9 reaches the teeth: 1.73 is the most there"),
        ("cog 20 2 .5 mate 20", "a wheel of 20 teeth does not turn in a ring of 20"),
        ("ringgear 30 3 mate 40", "ringgear cannot be made like this: a wheel of 40 teeth does not turn in a ring of 30"),
        ("thread .5 3 pitch .6", "pitch 0.6 is too steep for a thread 0.5 wide"),
        ("bolt pitch .001", "a thread makes 500 turns at most"),
    ] {
        assert!(told(line).contains(what), "{line}: {:?}", told(line));
    }
}
