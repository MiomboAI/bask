//! Land to the horizon and what grows on it.

use em_base::{v3, Fx8, V3x8};
use em_field::{at_point, Input};
use em_geo::ripples::RippleAt;
use em_geo::Mesh;
use em_lang::{Cache, Film};
use em_scene::{Env, Scene, Slot};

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
    let level = &scenes(&format!("land 500+30*sfbm(p*.01)\nball 10\n{VIEW}"), &[0.0])[0];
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
    assert!(shown > 15 * held && held < 3_000_000, "{shown} shown, {held} held");
    // Wind moves them between the two instants of the shutter and over time.
    let moved = s[0].items.iter().filter(|i| i.xf[0].y != i.xf[1].y).count();
    assert!(moved * 2 > s[0].items.len());
}

/// A thing of the author's own knows nothing of distance. Far away it is made
/// of less all the same, and keeps its colours.
#[test]
fn things_of_ones_own_fill_a_field() {
    let field = "def daisy h=14\n  cyl .12 h #3f6b22\n  ball .55 #e2b21c at 0,h,0\nland\n";
    let s = &scenes(&format!("{field}sow daisy every 7 where snoise(p*.01)*2\n{VIEW}"), &[0.0])[0];
    assert!(s.items.len() < 60_000, "{} pieces", s.items.len());
    let mut kept: Vec<_> = s.items.iter().skip(1).map(|i| (std::sync::Arc::as_ptr(&i.shape), i.shape.mesh.tri.len())).collect();
    kept.sort();
    kept.dedup();
    let held: usize = kept.iter().map(|k| k.1).sum();
    assert!(held < 2_000_000, "{held} triangles held");
    // Seen from the lens to the end, stalk and head share the area alike.
    let share = |far: bool| {
        let mut area = [0.0f32; 2];
        for i in s.items.iter().skip(1).filter(|i| (i.xf[0].o.len() > 15_000.0) == far) {
            let m = &i.shape.mesh;
            (0..m.tri.len()).for_each(|t| area[m.slot_of(t) as usize % 2] += m.face_normal(t, 0.0).len());
        }
        area[0] / (area[0] + area[1])
    };
    let (near, far) = (share(false), share(true));
    assert!((near - far).abs() < 0.12, "{near} near, {far} far");

    let film = Film::compile(&format!("{field}sow daisy every .2 to 900m\n{VIEW}")).unwrap();
    let told = film.stage(0, Cache::default()).unwrap().scene(0).err().expect("nobody can hold that many");
    assert!(told[0].msg.contains("too many of daisy"), "{told:?}");
}

/// The two instants of the shutter pair things up by their numbers, and so do
/// the frames of a film: of two that share one, one leaps to where the other
/// is.
#[test]
fn no_two_things_share_a_number() {
    let s = &scenes("land\nsow litter every 7 sway 0 where snoise(p*.02)*2 to 30m\nshot 1s 35mm from 0,50,900 to 0,0,0\n", &[0.0])[0];
    let mut ids: Vec<u64> = s.items.iter().map(|i| i.id).collect();
    ids.sort();
    ids.dedup();
    assert!(s.items.len() > 5000 && ids.len() == s.items.len(), "{} things have {} numbers", s.items.len(), ids.len());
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

/// Lowest and highest point of a thing.
fn extent(i: &em_scene::Item) -> (f32, f32) {
    let y = i.shape.bounds().corners().map(|c| i.xf[0].point(c).y);
    (y.iter().copied().fold(f32::INFINITY, f32::min), y.iter().copied().fold(f32::NEG_INFINITY, f32::max))
}

#[test]
fn nothing_holds_on_to_a_steep_face() {
    // Heavy things are sown one by one, light ones in wide beds.
    for thing in ["ball 2", "sheet 3,3 at 0,1,0"] {
        // A step 3 m high and 20 cm deep, seen from above.
        let src = format!("def pebble\n  {thing}\nland 300*smooth(290,310,-p.z)\nsow pebble every 9 sway 0 to 12m\nshot 1s 24mm from 0,700,300 to 0,150,-300\n");
        let s = &scenes(&src, &[0.0])[0];
        let sown = s.items.iter().filter(|i| i.shape.bounds().size().x < 1e3);
        let high: Vec<f32> = sown.flat_map(|i| i.shape.mesh.p.iter().map(|p| i.xf[0].point(*p).y)).collect();
        // Over the edge, but not on the face.
        let [below, above] = [-12.0..12.0, 288.0..312.0].map(|r| high.iter().filter(|y| r.contains(*y)).count());
        assert!(below > 1000 && above > 1000 && below + above == high.len(), "{thing}: {below} below, {above} above of {}", high.len());
    }
}

#[test]
fn the_brook_falls_where_the_rock_ends() {
    // A grain in the groove, a step before the edge.
    let s = &scenes("ground moss waterfall\nball .1 at -122,-712\nshot 4s 35mm from 190,75,330 to -100,140,-690\n", &[0.0])[0];
    let sizes = |lo: f32, hi: f32| s.items.iter().filter(move |i| (lo..hi).contains(&i.shape.bounds().size().max_comp()));
    let grain = sizes(0.0, 1.0).next().expect("the grain");
    let fall = sizes(200.0, 400.0).map(extent).find(|e| e.1 - e.0 > 250.0).expect("the fall");
    assert!((fall.1 - grain.xf[0].o.y).abs() < 12.0 && fall.0 < -20.0, "from {} down to {}, rock at {}", fall.1, fall.0, grain.xf[0].o.y);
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

/// How far apart the points of a net are about each of them, seen from above.
fn gaps(mesh: &Mesh) -> Vec<f32> {
    let (mut sum, mut count) = (vec![0.0; mesh.p.len()], vec![0.0; mesh.p.len()]);
    for &[a, b, c] in &mesh.tri {
        for (i, j) in [(a, b), (b, c), (c, a)].map(|(i, j)| (i as usize, j as usize)) {
            let e = mesh.p[j] - mesh.p[i];
            for k in [i, j] {
                sum[k] += e.x.hypot(e.z);
                count[k] += 1.0;
            }
        }
    }
    sum.iter().zip(&count).map(|(s, n)| s / f32::max(*n, 1.0)).collect()
}

#[test]
fn water_is_as_steep_as_measured_near_and_far() {
    // Waves too short for the net are the ripples of its water, and those too
    // short for a pixel are in its roughness. Cox and Munk measured the sum.
    let measured = 0.003 + 0.00512 * 7.0;
    let eye = v3(0.0, 190.0, 0.0);
    let times = [2.0, 14.0, 26.0, 38.0];
    let moments = scenes("sea swell 0 breeze 7\nshot 50s 50mm from 0,190,0 to 0,190,-3000\n", &times);
    for near in [600.0, 2_400.0, 9_600.0, 38_400.0, 153_600.0] {
        // Close by, all of the water lies in one gust or between two. As much
        // more as the wind strikes there, by so much is it steeper.
        let (mut sum, mut struck, mut count) = (0.0, 0.0, 0);
        for (s, &t) in moments.iter().zip(&times) {
            let sea = s.items.iter().find(|i| i.shape.bounds().size().x > 1e5).expect("the sea");
            let (mesh, skin) = (&sea.shape.mesh, &sea.materials[0]);
            let there = |i: &usize| (near..1.5 * near).contains(&(mesh.p[*i] - eye).len()) && -mesh.p[*i].z > 3.2 * mesh.p[*i].x.abs();
            let all: Vec<usize> = (0..mesh.p.len()).filter(there).collect();
            let some: Vec<usize> = all.iter().copied().step_by(all.len() / 2000 + 1).collect();
            let gaps = gaps(mesh);
            let ripples = skin.ripples.as_ref().expect("the ripples of open water");
            let got = skin.program.eval(some.len(), |input, k| {
                let (p, n, uv) = (mesh.p[some[k]], mesh.n[some[k]], mesh.uv[some[k]]);
                match input {
                    Input::Nx => n.x,
                    Input::Ny => n.y,
                    Input::Nz => n.z,
                    Input::U => uv[0],
                    Input::V => uv[1],
                    // Half a pixel in a picture 1000 wide.
                    Input::Foot => 0.36e-3 * (p - eye).len(),
                    _ => at_point(input, p, t),
                }
            });
            let slot = |s: Slot, k: usize| skin.slots.iter().position(|&o| o == s).map_or(0.0, |o| got[o][k]);
            for (k, &i) in some.iter().enumerate() {
                let (p, n, way) = (mesh.p[i], mesh.n[i], mesh.p[i] - eye);
                let (off, flat) = (way.len(), way.x.hypot(way.z));
                // Half a pixel in a picture 1000 wide, drawn out along the view.
                let foot = 0.36e-3 * off;
                let at = RippleAt {
                    p: V3x8::splat(p),
                    n: V3x8::splat(n),
                    uv: mesh.uv[i].map(Fx8::splat),
                    gap: Fx8::splat(gaps[i]),
                    foot: [foot, foot / (way.y.abs() / off).max(0.06)].map(Fx8::splat),
                    view: [way.x / flat, way.z / flat].map(Fx8::splat),
                };
                let fine = ripples.eval8(&at, Fx8::splat(t));
                let up = v3(slot(Slot::ReliefX, k), slot(Slot::ReliefY, k), slot(Slot::ReliefZ, k)) + fine.grad.lane(0);
                let n = (n - (up - n * up.dot(n))).norm();
                sum += 1.0 / (n.y * n.y) - 1.0 + slot(Slot::Rough, k).powi(4) + fine.lost().to_array()[0];
                struck += mesh.uv[i][1].powi(2);
            }
            count += some.len();
        }
        let share = sum / struck / measured;
        assert!(count > 500 && (share - 1.0).abs() < 0.25, "{share} of the slopes at {near} cm");
    }
}

/// The sky begins at the height of the eye. Land and water reach up to there, and end as far
/// off as they do on a round earth.
#[test]
fn land_and_water_end_where_the_sky_begins() {
    for (ground, high) in [("sea swell 0 breeze 1", 170.0f32), ("sea swell 0 breeze 1", 3500.0), ("land", 3500.0)] {
        let s = &scenes(&format!("{ground}\nshot 1s 35mm from 0,{high},0 to 0,{high},-1000\n"), &[0.0])[0];
        for net in s.items.iter().filter(|i| i.shape.bounds().size().x > 1e5) {
            let end = (1.274e9 * high).sqrt();
            let (mut near, mut far) = (0, 0);
            for p in net.shape.mesh.p.iter().map(|p| net.xf[0].point(*p)) {
                let off = p.x.hypot(p.z);
                if off < 0.45 * end {
                    near += 1;
                    assert!(p.y.abs() < 10.0, "{ground} from {high}: {p:?}");
                } else if off > end {
                    far += 1;
                    let up = (p.y - high) / off;
                    assert!((-1e-4..1e-4).contains(&up), "{ground} from {high}: {p:?}");
                }
            }
            assert!(near > 100 && far > 10, "{ground} from {high}: {near} near, {far} far");
        }
    }
}

#[test]
fn water_covers_the_land_below_it() {
    let src = format!("land p.x*.2\nsea swell 0 breeze 1 at 0,40,0\nbox 10 at -100,100\nbox 12 at 400,100\n{VIEW}");
    let s = &scenes(&src, &[0.0])[0];
    let stands = |x: f32| s.items.iter().map(|i| i.xf[0].o).find(|o| (o.x - x).abs() < 1.0 && (o.z - 100.0).abs() < 1.0).unwrap().y;
    assert!((stands(-100.0) - 40.0).abs() < 1.0, "on the water, {}", stands(-100.0));
    assert!((stands(400.0) - 80.0).abs() < 2.0, "on the shore, {}", stands(400.0));
}

#[test]
fn stones_lie_in_shallow_water_where_nothing_grows() {
    let lowest = |thing: &str| {
        let src = format!("def stalk h=40\n  cyl .3 h\ndef stone h=40\n  ball h/2\nland p.x*.1\nsea swell 0 breeze 1\n{thing} every 40 to 8m\n{VIEW}");
        let s = &scenes(&src, &[0.0])[0];
        let sown = s.items.iter().filter(|i| i.shape.mesh.bounds().size().x < 1e3);
        sown.flat_map(|i| i.shape.mesh.p.iter().map(|p| i.xf[0].point(*p).y)).fold(f32::INFINITY, f32::min)
    };
    let (stalk, stone) = (lowest("sow stalk"), lowest("sow stone sway 0"));
    assert!((-1.0..5.0).contains(&stalk) && (-13.0..-8.0).contains(&stone), "{stalk} {stone}");
}

/// Where every thing of a `fall` is, those in blocks too.
fn aloft(s: &Scene) -> Vec<em_base::V3> {
    let balls = s.items.iter().filter(|i| i.shape.mesh.bounds().size().x < 2e3);
    // Each is a blade of two triangles, whose first corner stands for it.
    balls.flat_map(|i| i.shape.mesh.tri.iter().step_by(2).map(|t| i.xf[0].point(i.shape.mesh.p[t[0] as usize]))).collect()
}

const AIR: &str = "def bit s=2\n  blades 1 s width s radius 0 lean 0 curl 0 seg 1\n";

#[test]
fn what_falls_keeps_its_way_and_its_neighbours() {
    let src = format!("{AIR}void\nfall bit every 40 speed 200 flutter 0 spin 0 to 8m\nwind 0 left\nshot 9s 35mm from 0,900,400 to 0,900,0 on 0,900,-900\n");
    let (dt, s) = (0.25, scenes(&src, &[3.0, 3.25]));
    // The shutter shows each one a little further down.
    let small = |i: &&em_scene::Item| i.shape.mesh.bounds().size().x < 2e3 && !i.no_shadow;
    assert!(s[0].items.iter().filter(small).count() > 300);
    for i in s[0].items.iter().filter(small) {
        let way = i.xf[0].o - i.xf[1].o;
        assert!(way.y > 0.02 * 200.0 * 0.8 && way.y < 0.02 * 200.0 * 1.25 && way.x.hypot(way.z) < 1e-2, "{way:?}");
    }
    // So does the next frame, whether they are drawn alone or in blocks.
    let (a, b) = (aloft(&s[0]), aloft(&s[1]));
    let inner = |p: &em_base::V3| (*p - em_base::v3(0.0, 900.0, -100.0)).len() < 220.0;
    let gone = a.iter().filter(|p| inner(p)).filter(|p| {
        ![0.82, 1.0, 1.22].iter().any(|k| b.iter().any(|q| (**p - *q - em_base::v3(0.0, 200.0 * k * dt, 0.0)).len() < 0.5))
    });
    let all = a.iter().filter(|p| inner(p)).count();
    assert!(all > 200 && gone.count() * 50 < all, "{all}");
    // As many as was asked for.
    let share = all as f32 / (4.0 / 3.0 * std::f32::consts::PI * 220f32.powi(3) / 40f32.powi(3));
    assert!((share - 1.0).abs() < 0.15, "{share}");
}

/// A ball of glass shows what is behind the camera: fireflies are there too, but no snow,
/// which nobody would miss.
#[test]
fn what_glows_is_there_behind_the_camera() {
    let behind = |air: &str| {
        let s = &scenes(&format!("ground grass\nsky night\n{air}\nshot 4s 35mm from 0,160,0 to 0,130,-400\n"), &[1.0])[0];
        s.items.iter().filter(|i| i.no_shadow && i.xf[0].o.z > 300.0 && i.xf[0].o.z < 1500.0).count()
    };
    let (flies, flakes) = (behind("fireflies thick 3"), behind("snowfall"));
    assert!(flies > 20 && flakes == 0, "{flies} fireflies, {flakes} flakes");
}

#[test]
fn nothing_falls_through_the_ground() {
    let src = format!("{AIR}land p.x*.5\nfall bit every 50 to 9m\nshot 4s 35mm from 0,160,400 to 0,130,0\n");
    let low = scenes(&src, &[1.0]).iter().flat_map(aloft).map(|p| p.y - 0.5 * p.x).fold(f32::INFINITY, f32::min);
    assert!(low > -450.0 && low < 20.0, "{low}");
}

/// Who looks at shapes only finds every stone and every flake where the film has it, however coarse the rest may be. Only
/// where a stone all but touches what stands there can it be that one of the two has it and the other has not.
#[test]
fn what_grows_and_falls_is_the_same_without_light() {
    let src = format!("{AIR}def stone h=9\n  ball h/2\nland p.x*.1\nsow stone every 20 to 12m sway 0\nfall bit every 50 to 5m\nball 10 at -24,0\n{VIEW}");
    let (film, t) = (Film::compile(&src).unwrap(), 1.0);
    let lit = film.stage(0, Cache::default()).unwrap().scene_between(t, t).unwrap();
    let plain = film.shapes(0, t, &mut Cache::default(), |_: &Scene| |_: &em_base::Aabb| 1.0).unwrap().scene;
    assert!(lit.items.len() > 200 && lit.items.len() == plain.items.len(), "{} and {} things", lit.items.len(), plain.items.len());
    for (a, b) in lit.items.iter().zip(&plain.items) {
        // Only the ball may lie a little lower, being no longer quite round.
        assert!(a.id == b.id && (a.xf[0].o - b.xf[0].o).len() < 0.2, "{:?} and {:?}", a.xf[0].o, b.xf[0].o);
    }
}

/// Fog in which one sees no more than a few steps still has daylight in it.
#[test]
fn the_sun_gets_through_any_fog() {
    for fog in ["haze 5m", "haze thick", "haze 80m", "haze"] {
        let h = scenes(&format!("ground grass\nsun 32 left\n{fog}\n{VIEW}"), &[0.0])[0].haze.unwrap();
        // Straight up it thins out with height; the sun shines through it aslant.
        let deep = (h.scatter.x + h.absorb.x) * h.half_height / std::f32::consts::LN_2;
        let sun = (-deep / 32f32.to_radians().sin()).exp();
        assert!(sun > 0.2, "{fog}: {sun}");
    }
    let depth = |fog: &str| scenes(&format!("ground grass\nsun 32\n{fog}\n{VIEW}"), &[0.0])[0].haze.unwrap().half_height;
    assert_eq!(depth("haze 80m"), depth("haze 800m"));
    // Or as somebody says it does.
    assert_eq!(depth("haze 80m high 25m"), 2500.0);
    assert!(depth("haze 80m low") < depth("haze 80m high 25m"));
}

/// Fog is droplets, which make a glow around the sun. What takes the view of
/// far mountains is dust, and so is what hangs in a room.
#[test]
fn only_fog_is_made_of_droplets() {
    let round = |place: &str, fog: &str| scenes(&format!("{place}\nsun 20\n{fog}\n{VIEW}"), &[0.0])[0].haze.unwrap().round;
    assert!(round("ground grass", "haze 80m") > 0.4 && round("ground grass", "haze 20km") == 0.0);
    let some = round("ground grass", "haze 800m");
    assert!(some > 0.05 && some < 0.3, "{some}");
    assert_eq!(round("room", "haze 8m"), 0.0);
}

/// `woods 60m` begin there, and `woods` alone where they always have.
#[test]
fn woods_stand_as_far_off_as_told() {
    let nearest = |words: &str| {
        let s = &scenes(&format!("ground grass {words}\nshot 2s 35mm from 0,160,400 to 0,160,-3000\n"), &[0.0])[0];
        // Nothing else reaches as high as that.
        let points = s.items.iter().flat_map(|i| i.shape.mesh.p.iter().map(|p| i.xf[0].point(*p)));
        points.filter(|p| p.y > 400.0).map(|p| p.x.hypot(p.z)).fold(f32::INFINITY, f32::min)
    };
    let (near, far) = (nearest("woods 60m"), nearest("woods"));
    assert!((3000.0..8000.0).contains(&near) && (12_000.0..32_000.0).contains(&far), "{near} {far}");
}

/// Mist hangs in wisps, and goes where the wind goes. If nobody speaks of wind
/// the air stirs all the same.
#[test]
fn wind_carries_the_mist_along() {
    let pace = |wind: &str| {
        let s = scenes(&format!("ball 9\nsun 20\nhaze 35m\n{wind}\n{VIEW}"), &[0.0, 2.0]);
        let [now, later] = [&s[0], &s[1]].map(|s| s.haze.unwrap());
        assert!(now.wisps > 0.0 && now.scatter == later.scatter);
        (later.drift - now.drift) / 2.0
    };
    let (windy, still) = (pace("wind 2 left"), pace(""));
    // Slower than it blows higher up, and to the other side.
    assert!((60.0..200.0).contains(&windy.len()) && windy.x > 0.8 * windy.len(), "{windy:?}");
    assert!((3.0..40.0).contains(&still.len()), "{still:?}");
}

#[test]
fn rain_falls_the_way_the_wind_drives_it() {
    let s = &scenes("sky overcast\nwind 4 left\nrainfall\nshot 4s 35mm from 0,160,400 to 0,130,0\n", &[1.0])[0];
    let ways: Vec<_> = s.items.iter().filter(|i| i.no_shadow).map(|i| i.xf[1].o - i.xf[0].o).collect();
    let mean = ways.iter().fold(em_base::V3::ZERO, |sum, w| sum + *w).norm();
    assert!(ways.len() > 1000 && ways.iter().all(|w| w.norm().dot(mean) > 0.995), "drops go in all directions");
    // To the side, but down above all.
    assert!((-0.98..-0.6).contains(&mean.y), "{mean:?}");
}

#[test]
fn waves_foam_where_the_land_comes_up() {
    let foam = |src: &str| -> (f32, f32) {
        let s = &scenes(&format!("land p.z*.05\n{src}\n{VIEW}"), &[1.0])[0];
        let sea = &s.items.iter().find(|i| !i.shape.mesh.uv.is_empty() && i.shape.mesh.motion.len() == i.shape.mesh.p.len()).expect("the sea").shape.mesh;
        let mean = |near: bool| {
            let at = |p: &em_base::V3| if near { (-900.0..-100.0).contains(&p.z) } else { (-9000.0..-6000.0).contains(&p.z) };
            let all: Vec<f32> = sea.p.iter().zip(&sea.uv).filter(|(p, _)| at(p) && p.x.abs() < 2000.0).map(|(_, uv)| uv[0]).collect();
            all.iter().sum::<f32>() / all.len() as f32
        };
        (mean(true), mean(false))
    };
    let (shore, open) = foam("sea swell .6 breeze 3");
    assert!(shore > 0.4 && open < 0.05, "{shore} {open}");
    let (shore, _) = foam("sea fetch .5 swell 0 breeze 2");
    assert!(shore < 0.01, "a lake only laps: {shore}");
}

/// Highest thing over the horizon in each of 18 directions across a view 54
/// degrees wide, in degrees.
fn skyline(ground: &str) -> Vec<f32> {
    let s = &scenes(&format!("{ground}\nshot 1s 35mm from 0,160,0 to 0,160,-1000\n"), &[0.0])[0];
    let mut high = vec![0.0f32; 18];
    for i in s.items.iter().filter(|i| i.shape.bounds().size().y > 100.0) {
        for p in i.shape.mesh.p.iter().map(|p| i.xf[0].point(*p) - v3(0.0, 160.0, 0.0)) {
            let (across, up) = ((p.x / -p.z).atan().to_degrees(), (p.y / p.x.hypot(p.z)).atan().to_degrees());
            if p.z < 0.0 && across.abs() < 27.0 {
                let k = ((across + 27.0) / 3.0) as usize;
                high[k.min(17)] = high[k.min(17)].max(up);
            }
        }
    }
    high
}

#[test]
fn trees_close_the_view_over_open_ground() {
    let far = skyline("ground soil");
    let seen = far.iter().filter(|h| (0.3..5.0).contains(*h)).count();
    assert!(seen > 12 && far.iter().all(|h| *h < 5.0), "{far:?}");
    assert!(skyline("ground soil bare").iter().all(|h| *h < 0.3));
}

#[test]
fn mountains_rise_ahead_of_an_open_valley() {
    let high = skyline("ground sand mountains");
    let top = high.iter().copied().fold(0.0, f32::max);
    assert!(top > 8.0 && top < 30.0, "{high:?}");
}

/// Over a night without a moon they would cost much and show nothing.
#[test]
fn a_dark_night_has_clouds_only_if_asked_for() {
    let cover = |sky: &str| match &scenes(&format!("{sky}\nball 5\n{VIEW}"), &[0.0])[0].env {
        Env::Sky(s) => s.cumulus + s.broken + s.torn + s.cirrus + s.overcast,
        _ => panic!("{sky}: no sky"),
    };
    assert_eq!(cover("sky night\nmoon -20"), 0.0);
    for lit in ["sky night", "sky night\nmoon 20", "sky night torn\nmoon -20", "sun up -10"] {
        assert!(cover(lit) > 0.0, "{lit}");
    }
}
