//! What a hand lets go of moves as thrown things do, measured body by body.

use em_base::V3;
use em_lang::{Cache, Film};
use em_scene::sound::Voice;

const RATE: f32 = 60.0;

/// Where every thing of a material is, tick by tick, and when two of a density
/// knocked together.
fn thrown(src: &str, material: &str, density: f32) -> (Vec<Vec<V3>>, Vec<f32>) {
    let film = Film::compile(&format!("shot 4s\n  {src}")).unwrap_or_else(|e| panic!("{e:?}"));
    let mut stage = film.stage(0, Cache::default()).unwrap_or_else(|e| panic!("{e:?}"));
    let mut paths: Vec<(usize, Vec<V3>)> = vec![];
    for k in 0..240 {
        let s = stage.scene_between(k as f32 / RATE, k as f32 / RATE).unwrap();
        for i in s.items.iter().filter(|i| i.materials[0].name == material) {
            let at = i.shape.bounds().transformed(&i.xf[0]).center();
            match paths.iter_mut().find(|p| p.0 == i.id as usize) {
                Some(p) => p.1.push(at),
                None => paths.push((i.id as usize, vec![at])),
            }
        }
    }
    let met = stage.sounds().into_iter().filter_map(|c| match c.voice {
        Voice::Knock(k) if k.solids.iter().all(|s| s.stock.density == density) => Some(c.from),
        _ => None,
    });
    (paths.into_iter().map(|p| p.1).collect(), met.collect())
}

/// Tick from which something is no farther than half a millimetre from its end.
fn rest(path: &[V3]) -> usize {
    let end = path[path.len() - 1];
    path.iter().rposition(|p| (*p - end).len() > 0.05).map_or(0, |k| k + 1)
}

#[test]
fn dice_come_as_one_bunch_hit_each_other_and_settle_one_by_one() {
    // What a single die does is chance.
    let throws = std::thread::scope(|all| {
        let each = [8, 10, 12, 14, 16].map(|high| all.spawn(move || (high, thrown(&format!("cardtable\n    drop 5 dice from {high}"), "_ivory", 1.1))));
        each.map(|t| t.join().unwrap())
    });
    let (mut meetings, mut rolls, mut apart) = (0, vec![], 0);
    for (high, (dice, met)) in &throws {
        assert_eq!(dice.len(), 5);
        meetings += met.len();
        let speed = |p: &[V3], k: usize| (p[k] - p[k - 1]) * RATE;
        // They are there from the tick in which they leave the hand.
        let gone: Vec<usize> = dice.iter().map(|p| 240 - p.len()).collect();
        let lands: Vec<usize> = dice.iter().map(|p| (2..p.len()).find(|&k| speed(p, k).y > speed(p, k - 1).y + 3.0).unwrap()).collect();
        let (first, last) = (0..5).map(|i| gone[i] + lands[i]).fold((999, 0), |m, t| (m.0.min(t), m.1.max(t)));
        assert!(last - first <= 18, "from {high} they land {} ticks apart", last - first);
        for (p, &land) in dice.iter().zip(&lands) {
            let v = speed(p, 1);
            assert!(v.x > 40.0 && v.x > 2.0 * v.z.abs(), "thrown at {v:?}");
            // No more energy than it left with, the share in its spin aside.
            let all = |k: usize| 0.5 * speed(p, k).len2() + 981.0 * p[k].y;
            let least = p.iter().map(|q| q.y).fold(f32::MAX, f32::min);
            let most = (1..p.len()).map(all).fold(0.0, f32::max) - 981.0 * least;
            assert!(most < 1.12 * (all(1) - 981.0 * least), "{most} of {}", all(1) - 981.0 * least);
            rolls.push(rest(p) - land);
        }
        let mut ends: Vec<usize> = dice.iter().zip(&gone).map(|(p, g)| g + rest(p)).collect();
        ends.sort_unstable();
        assert!(ends[4] - ends[3] < 60, "from {high} they come to rest at {ends:?}");
        apart += ends[4] - ends[0];
    }
    rolls.sort_unstable();
    assert!(rolls[3] > 12 && rolls[12] > 16, "they lie dead so many ticks after they land: {rolls:?}");
    assert!(apart > 5 * 9, "they stop within {} ticks of each other", apart / 5);
    assert!(meetings > 0, "no die ever touches another");
}

#[test]
fn a_struck_stack_moves_when_it_is_hit_and_comes_to_rest() {
    let src = "cardtable\n    drop 5 dice from 9 after .6\n    stack 6 coin loose at -4.9,-1.6";
    let (coins, _) = thrown(src, "minted", 8.5);
    assert_eq!(coins.len(), 6);
    let moves = |p: &Vec<V3>| (1..240).filter(|&k| (p[k] - p[k - 1]).len() > 0.004).collect::<Vec<_>>();
    let all: Vec<usize> = coins.iter().flat_map(moves).collect();
    let (first, last) = (all.iter().min().unwrap(), all.iter().max().unwrap());
    assert!((50..90).contains(first) && *last < first + 120, "coins move from tick {first} to {last}");
    let most = coins.iter().map(|p| (p[239] - p[0]).len()).fold(0.0, f32::max);
    assert!((0.1..6.0).contains(&most), "the farthest gets {most} cm");
    // They are a fifth of a centimetre thick, and rims go into the fields of
    // others: no coin is ever driven into the next.
    for k in 0..240 {
        for (i, a) in coins.iter().enumerate() {
            for b in &coins[..i] {
                let d = a[k] - b[k];
                assert!(d.x.hypot(d.z) > 0.6 || d.y.abs() > 0.14, "two lie {} cm apart in tick {k}", d.y);
            }
        }
    }
}

#[test]
fn one_thing_falls_straight_down_and_a_crowd_comes_in_handfuls() {
    let (one, _) = thrown("table\n    drop ball 1 plastic from 20", "plastic", 0.9);
    assert!((0..12).all(|k| one[0][k].x.hypot(one[0][k].z) < 1e-3), "{:?}", &one[0][..12]);

    let (many, _) = thrown("table\n    bowl\n    drop 24 ball 1.6 plastic on bowl over 2.4", "plastic", 0.9);
    let mut gone: Vec<usize> = many.iter().map(|p| 240 - p.len()).collect();
    gone.sort_unstable();
    let pauses = gone.windows(2).filter(|w| w[1] - w[0] > 12).count();
    assert!((1..=2).contains(&pauses), "they leave at {gone:?}");
    let inside = many.iter().filter(|p| p[p.len() - 1].x.hypot(p[p.len() - 1].z) < 9.0).count();
    assert!(inside >= 18, "only {inside} of 24 are in the bowl");
}
