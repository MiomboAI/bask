//! Bodies that are cut again and again.

mod parts;

use em_base::hash::Rng;
use parts::{any, filled, net, Part};
use std::time::Instant;

/// Cuts and joins one after the other, each of what the last has left. What the two have in
/// common and what comes out have to add up to what they were.
fn chain(seed: u32, steps: usize) -> em_solid::Skin {
    let (net, mut rng) = (net(), Rng::new(seed));
    let mut body = Part::block(2.0, 2.0, 2.0).solid(&net);
    for step in 0..steps {
        let tool = any(&mut rng, seed % 2 == 1).solid(&net);
        let joins = rng.f() < 0.45;
        let (own, other) = (filled(&body), filled(&tool));
        let both = filled(&body.clone().common(&tool).unwrap_or_else(|f| panic!("seed {seed}, step {step}: {f}")));
        let next = if joins { body.join(&tool) } else { body.cut(&tool) }.unwrap_or_else(|f| panic!("seed {seed}, step {step}: {f}"));
        let want = own - both + if joins { other } else { 0.0 };
        let made = filled(&next);
        assert!((made - want).abs() < 1e-9 * (own + other), "seed {seed}, step {step}: {made} and not {want}");
        body = if next.is_empty() { Part::block(2.0, 2.0, 2.0).solid(&net) } else { next };
    }
    body.skin().unwrap()
}

#[test]
fn twelve_chains_of_fifteen_cuts_stay_closed_and_are_the_same_twice() {
    for seed in 0..12 {
        assert!(chain(seed, 15) == chain(seed, 15), "seed {seed}");
    }
}

/// Seconds that this thread has had of a processor, where the system tells, and otherwise those that
/// went by. How long one has to wait for others says nothing about the work.
fn spent(since: Instant) -> f64 {
    let told = std::fs::read_to_string("/proc/thread-self/schedstat").ok();
    let own = told.and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok());
    own.map_or_else(|| since.elapsed().as_secs_f64(), |ns| 1e-9 * ns)
}

/// What comes out, and how long it took.
fn timed<T>(make: impl FnOnce() -> T) -> (f64, T) {
    let start = Instant::now();
    let before = spent(start);
    let made = make();
    (spent(start) - before, made)
}

/// Holes in a plate one after the other, and all of them at once.
#[test]
fn a_hundred_holes_one_by_one_take_no_more_than_twice_the_time_of_all_at_once() {
    let net = em_solid::Net::between([-6.0; 3], [6.0; 3]);
    let hole = |k: usize| Part::cyl(0.3, 2.5, 32).moved([(k % 10) as f64 - 4.5, -1.0, (k / 10) as f64 - 4.5]);
    let plate = || Part::block(10.0, 0.5, 10.0);
    let want = plate().volume() - 100.0 * hole(0).volume() / 5.0;
    let once = || {
        let tools = (1..100).fold(hole(0), |all, k| all.and(&hole(k)));
        plate().solid(&net).cut(&tools.solid(&net)).unwrap().skin().unwrap()
    };
    let each = || (0..100).fold(plate().solid(&net), |body, k| body.cut(&hole(k).solid(&net)).unwrap()).skin().unwrap();
    let mut least = [f64::MAX; 2];
    for _ in 0..5 {
        for (least, (time, skin)) in least.iter_mut().zip([timed(once), timed(each)]) {
            assert_eq!((parts::open(&skin), skin.tri.len()), (0, 13_212));
            assert!((parts::volume(&skin.p, &skin.tri) / want - 1.0).abs() < 1e-6);
            *least = least.min(time);
        }
    }
    let [once, each] = least;
    println!("all at once {:.1} ms, one by one {:.1} ms", 1e3 * once, 1e3 * each);
    assert!(each < 2.0 * once, "{each} s and not {once}");
}
