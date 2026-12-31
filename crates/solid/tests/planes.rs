//! Bodies whose faces lie in one plane, whose edges meet corners, and that stand in each other.

mod parts;

use em_base::hash::Rng;
use em_solid::{Fault, Net, Solid};
use parts::{any, filled, net, open, volume, Part, P3};

fn block(size: P3, at: P3) -> Solid {
    Part::block(size[0], size[1], size[2]).moved(at).solid(&net())
}

/// Volume, triangles and faces of what comes out, which is closed.
fn told(solid: &Solid) -> (f64, usize, usize) {
    let skin = solid.skin().unwrap();
    let mut faces = skin.of.clone();
    faces.sort_unstable();
    faces.dedup();
    ((1e9 * filled(solid)).round() / 1e9, skin.tri.len(), faces.len())
}

#[test]
fn faces_in_one_plane_are_joined_and_cut_without_a_crack() {
    let one = || block([2.0; 3], [0.0; 3]);
    let join = |size, at| told(&one().join(&block(size, at)).unwrap());
    // Beside it: the wall between them is gone, and one can still tell whose the others are.
    assert_eq!(join([2.0; 3], [2.0, 0.0, 0.0]), (16.0, 12, 6));
    assert_eq!(join([1.0; 3], [0.0, 2.0, 0.0]), (9.0, 28, 6));
    assert_eq!(join([1.0; 3], [0.5, 2.0, 0.0]), (9.0, 28, 6));
    assert_eq!(join([2.0; 3], [0.0; 3]), (8.0, 12, 6));
    // They share an edge, a corner, or nothing.
    assert_eq!(join([2.0; 3], [2.0, 2.0, 0.0]), (16.0, 24, 6));
    assert_eq!(join([2.0; 3], [2.0, 2.0, 2.0]), (16.0, 24, 6));
    assert_eq!(join([2.0; 3], [3.0, 0.0, 0.0]), (16.0, 24, 6));
    let cut = |size, at| told(&one().cut(&block(size, at)).unwrap());
    // A pocket up to the top and a slot from side to side.
    assert_eq!(cut([1.0; 3], [0.0, 1.0, 0.0]).0, 7.0);
    assert_eq!(cut([2.0, 1.0, 1.0], [0.0, 1.0, 0.0]).0, 6.0);
    assert_eq!(cut([2.0; 3], [2.0, 0.0, 0.0]), (8.0, 12, 6));
    assert!(one().cut(&one()).unwrap().is_empty());
    assert_eq!(told(&one().common(&one()).unwrap()), (8.0, 12, 6));
    assert!(one().common(&block([2.0; 3], [2.0, 0.0, 0.0])).unwrap().is_empty());
}

#[test]
fn what_was_cut_out_and_put_back_leaves_no_trace() {
    let (body, tool) = (Part::cyl(1.0, 2.0, 40).solid(&net()), Part::cyl(0.4, 2.0, 24).moved([0.3, 0.0, 0.1]).solid(&net()));
    let less = body.clone().cut(&tool).unwrap();
    let again = less.join(&tool).unwrap();
    assert!((filled(&again) / filled(&body) - 1.0).abs() < 1e-14);
    // Its sides are whole again; in its ends the seam can be told.
    let count = |s: &Solid, of: u32| s.skin().unwrap().of.iter().filter(|o| **o == of).count();
    assert!((2..42).all(|of| count(&again, of) == 2), "{:?}", told(&again));
}

#[test]
fn solids_of_one_body_that_stand_in_each_other_are_one() {
    let mut rng = Rng::new(5);
    for square in [true, false] {
        for _ in 0..40 {
            let (a, b, c) = (any(&mut rng, square), any(&mut rng, square), any(&mut rng, square));
            let whole = a.clone().and(&b).and(&c).solid(&net());
            let each = a.solid(&net()).join(&b.solid(&net())).unwrap().join(&c.solid(&net())).unwrap();
            assert!((filled(&whole) - filled(&each)).abs() < 1e-9);
            assert!(whole.cut(&each).unwrap().is_empty());
        }
    }
}

#[test]
fn a_hollow_stays_one_and_can_be_opened() {
    let mut within = Part::ball(0.7, 16).moved([0.0, 1.0, 0.0]);
    within.tri.iter_mut().for_each(|t| t.swap(0, 1));
    let hollow = Part::block(2.0, 2.0, 2.0).and(&within).solid(&net());
    assert!((filled(&hollow) - 8.0 - volume(&within.p, &within.tri)).abs() < 1e-6);
    // Nothing is in it, so a peg there is a body of its own.
    let peg = Part::cyl(0.2, 0.5, 12).moved([0.0, 0.8, 0.0]);
    let two = hollow.clone().join(&peg.solid(&net())).unwrap();
    assert!((filled(&two) - filled(&hollow) - peg.volume()).abs() < 1e-6);
    // A shaft beside the peg, from within up through the top.
    let open = two.clone().cut(&block([0.4, 2.0, 0.25], [0.7, 1.0, 0.0])).unwrap();
    assert!(filled(&open) < filled(&two) - 0.03);
}

/// Tetrahedra on so coarse a grid that nearly everything falls together with something.
#[test]
fn what_falls_together_in_every_way_adds_up() {
    let net = net();
    let tet = |rng: &mut Rng| loop {
        let p: Vec<P3> = (0..4).map(|_| [0; 3].map(|_| (rng.u32() % 4) as f64)).collect();
        let mut tri = vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]];
        let v = volume(&p, &tri);
        if v != 0.0 {
            tri.iter_mut().filter(|_| v < 0.0).for_each(|t| t.swap(0, 1));
            return Part { p, tri, of: vec![0, 0, 1, 2] }.solid(&net);
        }
    };
    for seed in 0..40 {
        let mut rng = Rng::new(seed);
        let mut body = tet(&mut rng);
        for step in 0..8 {
            let tool = tet(&mut rng);
            let [join, cut, back] = [body.clone().join(&tool), body.clone().cut(&tool), tool.clone().cut(&body)].map(Result::unwrap);
            let both = filled(&body.clone().common(&tool).unwrap());
            for (a, b) in [(filled(&cut) + both, filled(&body)), (filled(&back) + both, filled(&tool)), (filled(&cut) + both + filled(&back), filled(&join))] {
                assert!((a - b).abs() < 1e-9, "seed {seed}, step {step}: {a} and not {b}");
            }
            body = if rng.f() < 0.5 || cut.is_empty() { join } else { cut };
        }
    }
}

#[test]
fn what_cannot_be_joined_is_refused_with_its_reason() {
    let whole = Part::block(2.0, 2.0, 2.0);
    let new = |part: &Part, net: &Net| Solid::new(net, &part.p, &part.tri, &part.of);
    let mut gap = whole.clone();
    (gap.tri.pop(), gap.of.pop());
    let Err(Fault::Open(p)) = new(&gap, &net()) else { panic!("it has a gap") };
    // It is on one of the sides of the triangle that is missing: that wall is the left one.
    assert!((p[0] + 1.0).abs() < 1e-6, "{p:?}");
    let small = Net::between([-1.0; 3], [1.0; 3]);
    assert_eq!(new(&Part::block(2.0, 3.0, 2.0), &small).err().unwrap(), Fault::Outside([-1.0, 3.0, -1.0]));
    assert_eq!(new(&whole, &net()).unwrap().join(&new(&whole.clone().moved([0.0, -1.0, 0.0]), &small).unwrap()).err().unwrap(), Fault::Nets);
    let mut nothing = whole;
    nothing.p[3][1] = f64::NAN;
    assert!(matches!(new(&nothing, &net()), Err(Fault::Outside(_))));
    // Nothing at all is a body too.
    let none = Solid::new(&net(), &[], &[], &[]).unwrap();
    assert!(none.is_empty() && none.bounds().is_none() && open(&none.skin().unwrap()) == 0);
}
