//! A sketch shows what the traced picture shows, in the light that it shows.

use em_base::{par, V3};
use em_lang::{Cache, Film};
use em_post::{last, meter, still, Exposure};
use em_render::sketch::{glimpse, sketch, Lack};
use em_render::{render, Settings, ShotCache};
use em_scene::Scene;

const W: usize = 288;
const H: usize = 162;
/// Pictures are compared by what a screen this wide shows of them.
const FEW: usize = 96;

/// The middle of the first shot.
fn scene(film: &str, coarse: bool) -> Scene {
    let film = Film::compile(film).unwrap_or_else(|e| panic!("{film}\n{e:?}"));
    let mut cache = Cache::default();
    cache.coarse = coarse;
    let mut stage = film.stage(0, cache).unwrap_or_else(|e| panic!("{e:?}"));
    stage.scene(film.frames(0) / 2).unwrap_or_else(|e| panic!("{e:?}"))
}

fn set(w: usize) -> Settings {
    Settings { w, h: w * H / W, ..Settings::default() }
}

fn sketched(film: &str, w: usize) -> Vec<V3> {
    sketch(&scene(film, true), &mut ShotCache::default(), &set(w)).unwrap().px
}

/// The picture that takes many paths of light, and its exposure.
fn traced(film: &str, w: usize, paths: f32) -> (Vec<V3>, Exposure) {
    let scene = scene(film, false);
    let raw = render(&scene, &mut ShotCache::new(Some(still), 1 << 20), &set(w).with_paths(paths));
    let exposure = meter(std::slice::from_ref(&raw), &scene.look);
    (last(raw), exposure)
}

fn mean(px: &[V3]) -> V3 {
    px.iter().fold(V3::ZERO, |s, p| s + *p) * (1.0 / px.len() as f32)
}

/// How bright the small picture of one `w` wide is, as the eye counts it.
fn small(px: &[V3], w: usize, scale: f32) -> Vec<f32> {
    let side = w / FEW;
    let of = |i: usize| {
        let (x, y) = (i % FEW * side, i / FEW * side);
        let all: Vec<V3> = (y..y + side).flat_map(|y| px[y * w + x..][..side].iter().copied()).collect();
        (mean(&all).luma() * scale).min(1.0).powf(1.0 / 2.2)
    };
    (0..FEW * (px.len() / w / side)).map(of).collect()
}

/// How it changes from each place to the next one.
fn slopes(v: &[f32]) -> Vec<f32> {
    (FEW..v.len() - 1).flat_map(|i| [v[i + 1] - v[i], v[i] - v[i - FEW]]).collect()
}

fn correlation(a: &[f32], b: &[f32]) -> f32 {
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    let (ma, mb) = (mean(a), mean(b));
    let sum = |a: &[f32], ma: f32, b: &[f32], mb: f32| a.iter().zip(b).map(|(x, y)| (x - ma) * (y - mb)).sum::<f32>();
    sum(a, ma, b, mb) / (sum(a, ma, a, ma) * sum(b, mb, b, mb)).sqrt()
}

/// How two pictures of width `w` agree in brightness and in its changes, and how much
/// brighter the first is.
fn likeness(own: &[V3], truth: &[V3], w: usize, scale: f32) -> [f32; 3] {
    let [a, b] = [own, truth].map(|px| small(px, w, scale));
    [correlation(&a, &b), correlation(&slopes(&a), &slopes(&b)), a.iter().sum::<f32>() / b.iter().sum::<f32>()]
}

/// Lamps, a window, the sun, the sky, mirrors, glass and what is out of focus: behind, in
/// front, and lamps.
const FILMS: [&str; 7] = [
    "studio\nball 5 red\nball 4 chrome at 14,0,-3\nmug at -14,0\nshot 1s 50mm f8 still on ball up 20",
    "room\nball 9 white\nshot 1s 28mm f8 still from 60,120,170 on ball",
    "sky clear\nsun up 35 around 60\nground asphalt\nbox 20 oak\nball 9 white at 30,0,10\nshot 1s 35mm f8 still from 0,60,160 on 8,10,0",
    "void\ntable walnut\nball 4 white\ntumbler at 10,-16\nlight left warm\nlight back soft\nshot 1s 50mm f8 still on ball up 25",
    "table oak\nball 4 blue at -12,0,-14\nball 4 red\nshot 1s 85mm f2 still on ball",
    "table oak\nball 2 blue at 5,0,45\nball 4 red at 0,0,0\nshot 1s 85mm f1.4 still from 0,20,110 on ball",
    "void\ntable walnut\nfor i 7\n  bulb .3 lumens 20 at i*9-27,95+5*sin(i*2),-150\nball 4 white\nlight left soft\nshot 1s 85mm f1.4 still on ball",
];

/// Whole films as they stand in `scenes`: bodies of many kinds, by day, by a lamp and at sea.
const PUBLISHED: [&str; 5] = [
    include_str!("../../../scenes/coffee.em"),
    include_str!("../../../scenes/sushi.em"),
    include_str!("../../../scenes/evening.em"),
    include_str!("../../../scenes/parts.em"),
    include_str!("../../../scenes/glitter.em"),
];

#[test]
fn a_sketch_shows_what_the_traced_picture_shows() {
    for film in FILMS {
        let (truth, exposure) = traced(film, 576, 4.0);
        let [light, outlines, level] = likeness(&sketched(film, 576), &truth, 576, exposure.scale);
        println!("{light:.3} {outlines:.3} {level:.2}");
        assert!(light > 0.85 && outlines > 0.6 && (level - 1.0).abs() < 0.15, "{film}\nlight {light}, outlines {outlines}, level {level}");
    }
}

/// The limits are those of the board, on which this program stands beside others.
#[test]
fn films_look_as_when_they_are_traced() {
    par::for_each(PUBLISHED.len(), |i| {
        let film = PUBLISHED[i];
        let own = sketch(&scene(film, true), &mut ShotCache::default(), &set(576)).unwrap_or_else(|lack| panic!("{film}\nlacks {lack}"));
        let (truth, exposure) = traced(film, 576, 1.0);
        let [light, outlines, level] = likeness(&own.px, &truth, 576, exposure.scale);
        let stops = (meter(std::slice::from_ref(&own.small), &scene(film, true).look).scale / exposure.scale).log2();
        println!("{light:.3} {outlines:.3} {level:.2} {stops:.2} {}", film.lines().next().unwrap());
        assert!(light > 0.85 && outlines > 0.6 && (0.8..1.25).contains(&level), "{film}\nlight {light}, outlines {outlines}, level {level}");
        assert!(stops.abs() < 0.35, "{film}\n{stops} stops");
    });
}

/// It draws nothing then, and somebody has to trace.
#[test]
fn what_it_has_too_much_of_is_told() {
    let wall = "void\nbox 900,900,2 round 0 at 0,-450,-200 matte color=rgb(.8,.8,.8) clean\nlight front soft";
    for (film, lack) in [
        (format!("sky clear\nhaze 40m\nbox 900,900,2 round 0 at 0,-450,-3000 white\nshot 1s 35mm f8 still from 0,100,0 to 0,100,-1000"), Lack::Haze),
        ("void\ncandle\nshot 1s 85mm f4 still on candle".to_string(), Lack::Smoke),
        (format!("{wall}\nbox 300,300,1 round 0 at 0,-150,0 glass clean\nshot 1s 50mm f8 still from 0,0,200 to 0,0,0"), Lack::Clear),
        ("sky clear\nground grass\nshot 1s 35mm f8 still from 0,30,100 to 0,0,0".to_string(), Lack::Small),
    ] {
        let told = sketch(&scene(&film, true), &mut ShotCache::default(), &set(W)).err();
        assert_eq!(told, Some(lack), "{film}");
    }
}

/// So a meter reads about the same in both.
#[test]
fn a_sketch_is_exposed_like_the_traced_picture() {
    for film in FILMS {
        let scene = scene(film, true);
        let own = meter(&[glimpse(&scene, &mut ShotCache::default(), &set(384)).unwrap()], &scene.look);
        let truth = traced(film, W, 2.0).1;
        let (stops, white) = ((own.scale / truth.scale).log2(), own.balance / truth.balance);
        println!("{stops:.2} {white:.2?}");
        assert!(stops.abs() < 0.25, "{film}\n{stops} stops");
        assert!((white.x / white.z - 1.0).abs() < 0.1, "{film}\n{white:?} as white");
    }
}

#[test]
fn threads_make_no_difference_to_a_sketch() {
    let of = |threads: usize| {
        par::set_threads(threads);
        FILMS[..3].iter().map(|f| sketched(f, W)).collect::<Vec<_>>()
    };
    let (one, five) = (of(1), of(5));
    par::set_threads(0);
    assert!(one == five);
}

/// A closed box with a hole in one wall, and outside of it a wall of some colour in the
/// sun, with the sky above it. The floor inside gets the light of both.
#[test]
fn a_window_lets_in_the_light_of_what_stands_outside() {
    let matte = "matte color=rgb(.6,.6,.6) clean";
    let film = |wall: &str| {
        format!(
            "sky clear\nsun up 40 around 270\n\
             box 400,10,400 round 0 at 0,-10,0 {matte}\n\
             box 10,250,400 round 0 at -205,0,0 {matte}\n\
             box 420,250,10 round 0 at 0,0,-205 {matte}\n\
             box 420,250,10 round 0 at 0,0,205 {matte}\n\
             box 420,10,420 round 0 at 0,250,0 {matte}\n\
             box 10,80,400 round 0 at 205,0,0 {matte}\n\
             box 10,50,400 round 0 at 205,200,0 {matte}\n\
             box 10,420,1600 round 0 at 700,0,0 matte color={wall} clean\n\
             shot 1s 24mm f8 still from -150,150,0 to 100,0,0"
        )
    };
    // The lower third shows the floor.
    let floor = |px: &[V3]| mean(&px[W * H * 2 / 3..]);
    for wall in ["rgb(.8,.1,.1)", "rgb(.1,.1,.8)"] {
        let film = film(wall);
        let (own, truth) = (floor(&sketched(&film, W)), floor(&traced(&film, W, 16.0).0));
        println!("{own:?} {truth:?}");
        let off = (own / truth).map(|v| (v - 1.0).abs()).max_comp();
        assert!(off < 0.2, "{wall}: {own:?} instead of {truth:?}");
    }
}

/// Stripes far behind the plane of focus, and a small pane in it before some of them.
#[test]
fn what_a_pane_shows_is_blurred_as_without_it() {
    let film = |stop: &str| {
        let film = format!(
            "void\nmat stripes : matte\n  color = if(step(.5,fract(p.x*.1)),rgb(.8,.8,.8),rgb(.05,.05,.05))\n\
             box 600,400,2 round 0 at 0,-200,-300 stripes clean\nbox 10,8,.3 round 0 at 13,-11,0 glass clean\nlight front soft\n\
             shot 1s 85mm {stop} still from 0,0,100 to 0,0,0 focus 100"
        );
        sketched(&film, W)
    };
    // How much brightness changes along the lines where the pane is, and as far to the left
    // of the middle as that is to the right.
    let change = |px: &[V3], from: usize| {
        let v: Vec<f32> = (106..152).flat_map(|y| px[y * W + from..][..58].iter().map(|p| p.luma())).collect();
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        (v.iter().map(|l| (l / mean - 1.0).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
    };
    let [open, closed] = ["f2", "f32"].map(film);
    let [bare, pane] = [27, W - 85].map(|x| (change(&open, x), change(&closed, x)));
    println!("{bare:?} {pane:?}");
    assert!(bare.0 < 0.3 * bare.1 && pane.0 < 0.3 * pane.1, "{bare:?} {pane:?}");
}

/// A dark board before a bright wall, a little turned: its edge moves on evenly from line to
/// line, and not by a pixel once in a while.
#[test]
fn edges_have_no_steps() {
    let px = sketched(
        "void\nbox 900,900,2 round 0 at 0,-450,-200 matte color=rgb(.8,.8,.8) clean\n\
         box 60,300,2 round 0 at -30,-150,0 matte color=rgb(.02,.02,.02) clean\nlight front soft\n\
         shot 1s 50mm f22 still from 0,0,200 to 0,0,0 roll 4",
        W,
    );
    // Where it is in each line: there half of all is dark.
    let edge = |y: usize| {
        let line: Vec<f32> = px[y * W + W / 3..(y + 1) * W].iter().map(|p| p.luma()).collect();
        let half = (line[0] + line[line.len() - 1]) * 0.5;
        let x = line.iter().position(|l| *l > half).expect("the wall is bright");
        x as f32 - (line[x] - half) / (line[x] - line[x - 1])
    };
    let steps: Vec<f32> = (20..H - 20).map(|y| edge(y + 1) - edge(y)).collect();
    let mean = steps.iter().sum::<f32>() / steps.len() as f32;
    let off = (steps.iter().map(|s| (s - mean).powi(2)).sum::<f32>() / steps.len() as f32).sqrt();
    println!("{mean} {off}");
    // By whole pixels it would be a quarter.
    assert!((mean.abs() - 0.07).abs() < 0.01 && off < 0.15, "moves by {mean} a line, give or take {off}");
}

/// A thin ring has few places on it that could tell of its light. It is lit about as evenly
/// as it should be all the same.
#[test]
fn thin_things_are_lit_evenly() {
    let film = "void\nlathe 6,-.35 6.25,-.25 6.35,0 6.25,.25 6,.35 5.75,.25 5.65,0 5.75,-.25 6,-.35 matte color=rgb(.7,.7,.7) clean at 0,0,0\n\
                light left soft\nlight right soft\nshot 1s 85mm f16 still from 0,40,60 to 0,0,0";
    let (px, (truth, _)) = (sketched(film, W), traced(film, W, 32.0));
    let level = mean(&truth).luma() * 2.0;
    let ratio: Vec<f32> = px.iter().zip(&truth).filter(|(_, t)| t.luma() > level).map(|(p, t)| p.luma() / t.luma()).collect();
    let mean = ratio.iter().sum::<f32>() / ratio.len() as f32;
    let off = (ratio.iter().map(|r| (r / mean - 1.0).powi(2)).sum::<f32>() / ratio.len() as f32).sqrt();
    println!("{} pixels, {mean} of the light, give or take {off}", ratio.len());
    assert!(ratio.len() > 300 && (mean - 1.0).abs() < 0.2 && off < 0.3, "{} pixels, {mean} {off}", ratio.len());
}
