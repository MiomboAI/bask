//! What the language card shows works as written.

use em_lang::Film;

#[test]
fn every_example_on_the_card_is_a_film() {
    let card = include_str!("../../../docs/LANGUAGE.md");
    let examples: Vec<&str> = card.split("```").skip(1).step_by(2).collect();
    assert!(examples.len() >= 3);
    for e in examples {
        let film = Film::compile(e).unwrap_or_else(|x| panic!("{e}\n{x:?}"));
        assert_eq!(film.proofread(), [], "{e}");
    }
}

/// Statements the card mentions in passing, each in surroundings that suit it.
#[test]
fn what_it_mentions_in_passing_works_too() {
    let things = [
        "mug glass", "cup = mug blue", "mug at 3,(2 * 4) turn 30 tilt 10 scale 1.2", "mug at 3,1,2 tall 20", "mug wide 30",
        "row 5 gap 3 cup turn 40", "row 5 gap 3,1 turn 40 cup", "grid 4x3 cup", "ring 8 radius 20 cup", "stack 4 cup",
        "scatter 30 blueberry", "pile 12 blueberry", "ball 6\n    cover 90 press .05 spiral cyl .1 .4",
        "group turn t*20\n    box 3 at 5,0", "for i 3\n    ball 1 at i*3,0", "if 2>1\n    ball 1\n  else\n    ball 2",
        "mug loose after 1s", "drop 12 blueberry on table from 20", "ball 2 loose push 90,0,0 bounce .6",
        "pour honey on it", "pour honey on it from 0,20,0 rate 8 after 1s for 3s", "pour paint visc 5 on it after -2s", "text \"OPEN\" 12 depth 2 serif bold flat",
        "box 9 oak color #a97 rough .3", "box 90,3,60 oak board 20 piece 90", "ball rnd(2,5) at rnd()*9,0", "tree birch 12m crowd .6", "tree birch 12m", "tree bare", "tree fir bare", "bush bare", "trunk", "bush", "fern", "tuft h 18 beads", "flower", "litter", "poppy", "tulip yellow", "sunflower", "vase\n    bunch 5 rose", "bunch 3 spoon in mug", "rock 30 mossy .5", "rock 24 granite", "rock 24 basalt", "rock 24 slate", "rock 24 limestone", "rock 24 sandstone", "stones", "stones basalt", "stones red", "box 9 basalt", "tumbler glass tint #3a7", "box 9 steel worn dusty .4", "box 9 stone wet",
        "tumbler with water 70%", "tumbler with soda 70%", "box 9,3,4 round .5", "cyl 3 5 top 2 hole 1", "lathe 0,0 3,0 3,1 0,2 round .5", "cog 20 2 .5 hole 1", "cog 60 6 .5 mate 20 rim .5", "thread .4 3 pitch .1", "thread .4 1 pitch .1 wall .1 play .01", "disc 4 hole 1", "sheet 20,20",
        "extrude 0,0 4,0 4,3 height 2", "sweep 0,0 2,0 2,1 0,0,0 9,0,0,.5 9,5,0 corner .1 smooth", "loft 0,0,0 4,0,0 4,0,4 2,5,1 corner .3", "hull\n    ball 1\n    ball 1 at 5,0", "join\n    ball 1\n    ball 1 at 1,0", "cut oak at 9,0\n    box 4\n    cyl 1 4 round .1", "join hollow 3mm\n    cyl 2 1 round 0\n    cyl 1 4 round 0", "mug twist 20 bend 45 taper .5", "box 9 hollow 3mm open", "mug hollow .5mm", "mug halved turn 20", "mug halved 90", "mug mirrored", "cyl 20 4 hole 5 hole 0,16,1.5 ring 5", "box 9 hole 2,1,.4 hole -3,1,-2,1,.4 hole 0,0 1,0 1,-2",
        "box 9 hole .4 ring 6 radius 3", "box 9 hole 2,1,.4 sunk .8,.5", "box 9 hole .4 sunk .8 row 3 every 2", "box 12 hole .4 row 5 every 2", "box 12 hole .4 grid 4x3 every 2,3", "tube 0,0,0 3,4,0,.5 5,5,5 radius .2 flat 1", "band 0,0 3,2 6,0 width 4 thick .2", "bead .4,.3,.2 water", "bead .4,.3,.2 slope 60 tail .5 uneven .2 water at 0,12,0 tilt 0,0,60",
        "tube cos(u*50),u*9,sin(u*50) radius .2", "height 20,20 noise(p)", "height 20,20 noise(p+t)", "solid 9,9,9 len(p)-4 cut p.x-1 inner oak", "solid 9,9,9 len(p.x,p.z)-4 p.y-3 cut p.x-1 p.z inner oak", "solid 9,9,9 len(p)-4-t", "solid 9,9,9 rmax(len(p.x,p.z)-4,p.y-3,.2)", "solid 9,9,9 rmin(len(p.x,p.z)-1,p.y-1,.2)",
        "box 9 warp (p.x,p.y+.1*p.x,p.z)", "bulb 3 lumens 400 kelvin 2700", "panel 5,5 nits 4000", "vapor 5,9,5 noise(p+t)", "vapor 5,9,5 noise(p+t) nits 9000",
        "ball 3 at 0,ease(1,3)*4,0", "ball key(0,1, 1,2, 2,1)", "ball 2 at osc(1),0", "ball 2..5", "ball 4 scale .9..1.1,1,.9..1.1",
        "mug with coffee\n    steam on mug", "drop 12 blueberry over 2 from 20", "pour coffee in mug after 1 for 3", "vase\n    bunch 9 tulip",
        "traces 20 breadcrumb on table", "traces 9 blueberry on table", "traces 5 waterdrop on table at 30,-10 radius 6",
        "candle red", "candle\n    smoke on candle", "tin say \"Marlow\"", "tin kind 1", "books 9", "calendar kind 4", "text \"OPEN\" 12 within 40",
        "text pick(rnd(3),\"A\",\"B\",\"C\") 5", "drape linen on table", "tree oak 12m", "stack 4 pancake\n    butter",
        "drape linen 20,30 net 1 held 9,34,-14 on table", "drape linen 20,30 net 1 held 0,20,0 dropped on table", "drape linen 20,30 net 1 gathered 14 on table",
        "sheet 21,30 paper crumpled 1.4 soft 6 seed 3", "sheet 21,30 paper folded long 30", "droppedtowel", "railtowel denim", "hungtowel", "apron", "crumpledpaper",
        "letter", "wastepaper", "paperbag", "breadbag", "fruitbag", "sponge", "seatcushion",
    ];
    let around = [
        "sun 17:30", "sun dawn", "sun golden", "sun dusk", "sun 7", "sun low back left", "sun up 35 around -110", "moon low", "sky night\nmoon -20", "sky broken hazy", "haze 80m", "haze 80m high 25m",
        "light window left", "light left high soft warm -1", "light at -40,120,60 on it", "room", "den", "void",
        "ground grass", "ground grass lush high 40", "ground grass dewy", "ground grass woods 60m", "ground sand dunes", "ground grass hills\nwind fresh left", "ground soil mountains", "ground grass lake", "ground leaves brook", "ground sand beach", "ground grass cliffs", "ground asphalt puddles .5 rained", "sea rained", "pool 900 800 stir 2", "pool 900 800 swept", "meadow", "forest birch", "haze 80m low",
        "snowfall thick 2\nwind 4", "rainfall", "leaffall", "rainpane 60 40 thick 1.5", "rainpane 60 40 runs 0 wind 30 greasy 1 drawn .5 smeared", "motes", "fireflies", "fall ball 1 gold every 40 speed 300 flutter 5 spin 1 to 9m where p.y-20",
        "land 9000*eroded(p/40000) stone\nsow rock 12 every 90 vary .6 to 30m", "sea fetch 5 swell 0", "land 9*noise(p*.01) snow\nsow tuft every 6 where p.x>0 to 50m sway 0\nwind 5",
        "title \"MORNING\" \"a film about coffee\" low left size 8% serif 1..3s fade .5 on black",
        "look moody ev -.5 grain 1", "look white 5600K ev100 12", "look contrast 1.2 saturation .8 grain 1 bloom 1 halation 1 ghost 1 vignette 1",
        "mod bent\n  for i 5\n    warp = warp+(0,.1*sin(p.x+i),0)\nbox 9 oak bent",
        "mat tinted : glossy\n  color = rgb(.9,.2,.05)*rnd(.5,1)+hsv(.1,.5,.4)*noise(p)+kelvin(2700)*smooth(2,5,p.x)\nball 2 tinted", "fade in 1s", "sound rain 40%",
        "sound clink glass 1.2s 3s", "sound pour 1..3s", "sound drip every .8s", "sound none", "sound birds\nsound wind", "sound clock tempo 120 soft left",
        "light candle right", "sow poppy every 20\nground grass", "wind 3 left", "music piano strings calm tempo 72", "music piano sad tempo 80 \"Dm9 G13 Cmaj9\"",
        "flight 1ns", "flight 1ns off after 1s", "flight 20us",
    ];
    let shots = [
        "85mm f2 on it close low push 10%", "macro on it", "fill 70% up 25 around 40 on it", "on it truck left 30cm orbit 40",
        "on it focus it shift .2,0 handheld", "on it rack it mug 1..1.5 anamorphic", "50mm f2 lens 7 on it", "from 0,90,80 on it follow",
        "from 0,90,80 to 20,90,80 on it", "from 0,90,80 to 0,80,0", "on it side back kodak ev -1 fade out 1s", "on it zoom 85mm still",
        "on it.ear", "on it wide high left orbit 20", "on it top", "on it cinestill warm", "on it digital", "on it tip 5 rise 10cm",
    ];
    let film = |thing: &str, around: &str, shot: &str| format!("def toy\n  ball 3\n  ear = ball 1 at 2,5,0\n{around}\nshot 2s {shot}\n  table\n    mug\n    it = toy\n    {}", thing.replace("\n", "\n  "));
    let all = things.iter().map(|t| film(t, "", "on it")).chain(around.iter().map(|a| film("", a, "on it"))).chain(shots.iter().map(|s| film("", "", s)));
    let faults: Vec<String> = all
        .filter_map(|src| match Film::compile(&src) {
            Ok(f) => (!f.proofread().is_empty()).then(|| format!("{src}\n{:?}", f.proofread())),
            Err(e) => Some(format!("{src}\n{e:?}")),
        })
        .collect();
    assert!(faults.is_empty(), "{}", faults.join("\n\n"));
}
