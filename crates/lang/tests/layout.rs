//! Where things end up when the author says little about it.

use em_base::Aabb;
use em_lang::{Cache, Film};
use std::collections::HashSet;
use std::sync::Arc;

/// Extents of everything in the first shot at `frame`, with nothing around it.
fn boxes(src: &str, frame: usize) -> Vec<Aabb> {
    let film = Film::compile(&format!("{src}\nvoid")).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    let mut stage = film.stage(0, Cache::default()).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    let scene = stage.scene(frame).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    // Corner by corner: the box around a leaning box is too large.
    let around = |i: &em_scene::Item| {
        let mut b = Aabb::EMPTY;
        i.shape.mesh.p.iter().for_each(|p| b.grow(i.xf[0].point(*p)));
        b
    };
    scene.items.iter().map(around).collect()
}

#[test]
fn things_without_a_place_stay_on_their_support() {
    // Ten boxes fill the table: none may hang in the air beside it.
    let b = boxes(&format!("box 40,2,40{}", "\n  box 12".repeat(10)), 0);
    let all = b.iter().fold(Aabb::EMPTY, |a, b| a.union(b));
    assert!(all.lo.x > -24.0 && all.hi.x < 24.0 && all.lo.z > -24.0 && all.hi.z < 24.0, "{all:?}");
}

#[test]
fn beside_is_the_side_where_there_is_room() {
    // Where the last of three stands as seen from the first.
    let last = |lines: &str| {
        let b = boxes(lines, 0);
        b.last().unwrap().center() - b[1].center()
    };
    let table = "box 80,2,60\n  a = box 10 at 0,0\n";
    let [free, taken] = ["", "  box 9 right a\n"].map(|other| last(&format!("{table}{other}  ball 3 beside a")));
    assert!(free.x > 8.0 && free.z.abs() < 0.1, "{free:?}");
    assert!(taken.x < -8.0 && taken.z.abs() < 0.1, "{taken:?}");
    let front = last(&format!("{table}  box 9 right a\n  box 9 left a\n  ball 3 beside a"));
    assert!(front.z > 8.0 && front.x.abs() < 0.1, "{front:?}");
    // At the edge of the table there is nothing to stand on to the right.
    let edge = last("box 80,2,60\n  a = box 10 at 34,0\n  ball 3 beside a");
    assert!(edge.x < -8.0, "{edge:?}");
    // It stays on that side while the other thing moves on.
    let src = "shot 2s\nbox 80,2,60\n  a = box 10 at 0,0\n  b = box 9 at 12+20*t,0\n  ball 3 beside a";
    let each = [0, 47].map(|frame| boxes(src, frame).last().unwrap().center().x);
    assert!(each.iter().all(|x| *x < -8.0), "{each:?}");
}

#[test]
fn rings_lie_inside_each_other() {
    let hoop = "def hoop r\n  lathe r,0 r+1,0 r+1,.5 r,.5 r,0\n";
    for b in boxes(&format!("{hoop}cyl 30 2\n  hoop 25\n  hoop 15"), 0) {
        assert!(b.center().x.abs() < 0.1 && b.center().z.abs() < 0.1, "{b:?}");
    }
}

#[test]
fn a_group_moves_as_one() {
    let b = boxes("shot 2s\ngroup turn t*90\n  box 1 at 10,0\n  ball 1 at 0,5,10", 24);
    let c: Vec<_> = b.iter().map(|b| b.center()).collect();
    // A quarter turn after one second.
    assert!(c.iter().any(|p| p.x.abs() < 0.2 && (p.z.abs() - 10.0).abs() < 0.2 && p.y < 1.0), "{c:?}");
    assert!(c.iter().any(|p| p.z.abs() < 0.2 && (p.x.abs() - 10.0).abs() < 0.2 && p.y > 5.0), "{c:?}");
}

#[test]
fn parameters_are_handed_on_by_name() {
    let size = |line: &str| {
        let b = boxes(&format!("def knob r=2 h=3\n  {line}\nknob 1 5"), 0)[0].size();
        [b.x, b.y].map(|v| (v * 10.0).round() / 10.0)
    };
    for line in ["cyl r h", "cyl radius r height h", "cyl h h radius r", "cyl height h r"] {
        assert_eq!(size(line), [2.0, 5.0], "{line}");
    }
    assert_eq!(size("cyl r r*2"), [2.0, 2.0]);
    assert_eq!(size("cyl r 7"), [2.0, 7.0]);
    assert_eq!(boxes("cyl r 1 h 5", 0)[0].size().y.round(), 5.0);
    let own = |line: &str| boxes(&format!("def rod r=1 h=2\n  cyl r h\ndef two r=1 h=9\n  rod {line}\ntwo"), 0)[0].size().y;
    assert_eq!([own("r h"), own("h 7"), own("h h"), own("h"), own("r 2")].map(f32::round), [9.0, 7.0, 9.0, 9.0, 2.0]);
}

/// What is off until it is named may come with a number of its own. That is not
/// taken for the first thing that a number could be meant for.
#[test]
fn a_word_that_is_off_can_be_turned_on_by_so_much() {
    let high = |words: &str| {
        let all = boxes(&format!("def post h=3 cap=off|2 bare=off\n  box 1,h,1\n  if cap\n    ball cap at 0,h,0\npost {words}"), 0);
        all.iter().map(|b| b.hi.y).fold(0.0, f32::max)
    };
    for (words, want) in [("", 3.0), ("cap", 7.0), ("cap 1", 5.0), ("5 cap", 9.0), ("cap 1 5", 7.0), ("cap bare", 7.0), ("bare 5", 5.0)] {
        assert!((high(words) - want).abs() < 0.02, "post {words}: {} for {want}", high(words));
    }
}

#[test]
fn a_grid_takes_a_gap_each_way() {
    let b = boxes("grid 3x2 gap 10,20 box 4", 0);
    let all = b.iter().fold(Aabb::EMPTY, |a, b| a.union(b)).size();
    assert_eq!([all.x, all.z].map(f32::round), [32.0, 28.0]);
}

#[test]
fn traces_of_use_are_in_nobodys_way() {
    let desk = "def desk : oak\n  top = box 90,3,60 at 0,70,0\n  traces 300 ball .3 on top\n";
    let stand = |how: &str| boxes(&format!("{desk}shot 2s\ndesk {how}\n  box 20,9,20 glass at 5,0\n  plate\n  box 3 loose at -20,9,0"), 47);
    let (used, clean) = (stand(""), stand("clean"));
    let near = |a: &Aabb, b: &Aabb| (a.lo - b.lo).len() + (a.hi - b.hi).len() < 1e-3;
    let (things, traces): (Vec<&Aabb>, Vec<&Aabb>) = used.iter().partition(|b| clean.iter().any(|c| near(b, c)));
    // What stands and falls there does so as if they were not there.
    assert_eq!(things.len(), clean.len());
    // They lie on the top, and one sees none through the glass.
    assert!(traces.len() > 150, "{}", traces.len());
    assert!(traces.iter().all(|b| (b.lo.y - 73.0).abs() < 0.01 && b.size().y < 0.7), "{traces:?}");
    let under = |b: &&&Aabb| (b.center().x - 5.0).abs() < 10.0 && b.center().z.abs() < 10.0;
    assert_eq!(traces.iter().filter(under).count(), 0);
}

#[test]
fn a_leaf_on_the_table_sticks_into_nothing() {
    let desk = "def desk : oak\n  top = box 90,3,60 at 0,70,0\n  traces 200 box 2.6,.1,1 on top radius 12\n";
    let b = boxes(&format!("{desk}desk\n  box 9,8,9 at 0,0"), 0);
    let thing = b.iter().find(|b| (b.size().y - 8.0).abs() < 0.01).unwrap();
    let leaves: Vec<&Aabb> = b.iter().filter(|b| b.size().y < 0.2).collect();
    assert!(leaves.len() > 100, "{}", leaves.len());
    assert!(!leaves.iter().any(|l| l.meets(thing)));
}

#[test]
fn cover_takes_the_object_before_it() {
    let b = boxes("box 40,10,40 at 90,0\ncover 30 ball 1 where p.y-9", 0);
    let all = b.iter().filter(|b| b.size().x < 10.0).fold(Aabb::EMPTY, |a, b| a.union(b));
    assert!(all.lo.x > 60.0 && all.hi.x < 120.0 && all.lo.y > 8.0, "{all:?}");
}

#[test]
fn a_free_camera_focuses_on_the_point_it_is_given() {
    // A wide field must not pull the focus towards the lens.
    let film = Film::compile("sheet 6000,6000\nshot 1s still from 0,100,300 to 0,100,-600").unwrap();
    let cam = film.stage(0, Cache::default()).unwrap().scene(0).unwrap().camera;
    assert!((cam.focus[0] - 900.0).abs() < 1.0, "{:?}", cam.focus);
}

/// A point read as a distance once focused the lens on its own glass.
#[test]
fn focus_takes_a_thing_a_point_or_a_distance() {
    let far = |focus: &str| {
        let film = Film::compile(&format!("sheet 6000,6000\npost = box 4,200,4 at 0,-202\nshot 1s still from 0,100,300 to 0,100,-600 {focus}")).unwrap();
        film.stage(0, Cache::default()).unwrap().scene(0).unwrap().camera.focus
    };
    for (focus, cm) in [("focus 30,80,100", 200.0), ("focus 250", 250.0), ("focus post", 500.0)] {
        assert!((far(focus)[0] - cm).abs() < 1.0, "{focus}: {:?}", far(focus));
    }
    let pulled = Film::compile("sheet 6000,6000\nshot 3s still from 0,100,300 to 0,100,-600 rack 0,100,0 800 1..2").unwrap();
    let at = |frame| pulled.stage(0, Cache::default()).unwrap().scene(frame).unwrap().camera.focus[0];
    assert!((at(0) - 300.0).abs() < 1.0 && (at(70) - 800.0).abs() < 1.0, "{} {}", at(0), at(70));
}

#[test]
fn hanging_things_swing_from_their_origin() {
    let b = boxes("def lamp\n  ball 5 at 0,-40,0\nrow 1 at 0,100,0\n  lamp tilt 10", 0)[0];
    assert!(b.hi.y < 80.0 && b.center().x.abs() > 4.0, "{b:?}");
    let b = boxes("box 10 tilt 10", 0)[0];
    assert!(b.lo.y.abs() < 0.01, "{b:?}");
}

#[test]
fn settings_behind_the_repeated_object_are_for_each_copy() {
    // Two bars side by side: each turned, or the row as a whole.
    let each = boxes("row 2 gap 10 box 20,1,2 turn 90 at 0,0,0", 0);
    assert!(each.iter().all(|b| (b.size().z - 20.0).abs() < 0.1 && b.center().z.abs() < 0.1), "{each:?}");
    let whole = boxes("row 2 gap 10 turn 90 box 20,1,2 at 0,0,0", 0);
    assert!(whole.iter().all(|b| (b.size().z - 20.0).abs() < 0.1 && b.center().z.abs() > 10.0), "{whole:?}");
}

/// Nobody means the floor beside the table, or the one between its legs.
#[test]
fn small_things_go_on_the_table_that_is_there() {
    // The lowest point of what was made last.
    let foot = |table: &str, lines: &str| {
        let film = Film::compile(&format!("{table}\n{lines}\nvoid")).unwrap_or_else(|e| panic!("{lines}: {e:?}"));
        let scene = film.stage(0, Cache::default()).unwrap().scene(0).unwrap_or_else(|e| panic!("{lines}: {e:?}"));
        let i = scene.items.last().unwrap();
        i.shape.mesh.p.iter().map(|p| i.xf[0].point(*p)).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap()
    };
    let on = [
        "ball 3",
        "ball 3 at 20,5",
        "for i 2\n  ball 3",
        "row 3 ball 3",
        "row 5 gap 20 ball 3",
        "stack 2 ball 3",
        "pile 3 ball 2",
        "scatter 5 ball 1",
        "scatter 5 ball 1 at 10,0",
        "mug\nball 3 left mug",
        "chair at 0,-90\nball 3",
        "group turn 20\n  ball 3",
    ];
    for lines in on {
        let y = foot("table oak", lines).y;
        assert!((73.9..90.0).contains(&y), "{lines}: {y}");
    }
    let off = ["ball 3 at 120,0", "ball 60", "ball 3 at 0,20,0", "row 3 ball 40", "row 9 gap 30 ball 3", "mug at 0,150\nball 3 left mug"];
    for lines in off {
        let y = foot("table oak", lines).y;
        assert!(y < 30.0, "{lines}: {y}");
    }
    // Places are those of the room, wherever the table stands in it.
    let there = foot("table oak at 100,20", "ball 3 at 60,0");
    assert!((there.x - 60.0).abs() < 0.1 && there.z.abs() < 0.1 && there.y > 73.9, "{there:?}");
    assert!(foot("table oak at 100,20", "ball 3 at 5,0").y < 1.0);
    // What is dropped starts above it.
    assert!(foot("table oak", "drop 1 ball 3").y > 80.0);
    // A larger one takes over, a smaller one does not.
    let two = |lines: &str| foot("table 80 80 60 oak at -100,0", lines).x;
    assert!(two("table 150 90 74 oak at 100,0\nball 3") > 90.0);
    assert!(two("table 50 50 45 oak at 100,0\nball 3") < -90.0);
}

#[test]
fn a_foot_ring_stands_on_the_table_not_in_it() {
    // A thin foot that a coarse look at the underside misses.
    let dish = "def dish\n  lathe 0,.25 6,.25 6.4,0 7,0 7.3,.4 12,2 shell .3 smooth\n";
    let b = boxes(&format!("{dish}box 100,5,100\n  dish at 3,2"), 0);
    let low = b.iter().map(|b| b.lo.y).fold(f32::NEG_INFINITY, f32::max);
    // The curve through the foot swings half a millimetre below y = 0.
    assert!((low - 5.0).abs() < 0.06, "{b:?}");
}

#[test]
fn a_cup_stands_with_its_axis_in_the_middle_of_the_saucer() {
    let cup = "def cup\n  cyl 4 7\n  box 3,4,1 at 5,1,0\n";
    let b = boxes(&format!("{cup}cyl 8 1\n  cup\n    box 1"), 0);
    let spoon = b.iter().find(|b| b.size().max_comp() < 1.1).unwrap();
    assert!(spoon.center().x.abs() < 0.1, "{b:?}");
}

/// Roots, puddles and nails are modelled below y = 0.
#[test]
fn what_lies_below_an_objects_ground_is_let_into_the_support() {
    let post = "def post\n  box 2,5,2 at 0,-1,0\nslab = box 20,3,20\n";
    let low = |how: &str| boxes(&format!("{post}post on slab {how}\ncamera on slab"), 0)[1].lo.y;
    assert!((low("") - 2.0).abs() < 0.01);
    // A leaning thing has no ground of its own: it lies on its lowest corner.
    assert!((low("tilt 40") - 3.0).abs() < 0.05);
}

#[test]
fn a_long_row_begins_again_after_a_hundred() {
    let film = Film::compile("def chip\n  box .5..1.5\nvoid\nrow 130 chip").unwrap();
    let scene = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
    let shapes: HashSet<_> = scene.items.iter().map(|i| Arc::as_ptr(&i.shape)).collect();
    assert_eq!((scene.items.len(), shapes.len()), (130, 100));
}

#[test]
fn a_block_under_a_stack_stands_on_top_and_under_a_row_on_each() {
    let of = |src: &str| boxes(src, 0);
    let stack = of("stack 4 box 6,2,6\n  box 1");
    assert_eq!(stack.len(), 5);
    // With a little air in every joint: no two faces may lie in one plane.
    let gaps: Vec<f32> = stack.windows(2).map(|b| b[1].lo.y - b[0].hi.y).collect();
    assert!(gaps.iter().all(|g| (0.002..0.01).contains(g)), "{gaps:?}");
    assert!((stack[4].lo.y - 8.0).abs() < 0.03, "{:?}", stack[4]);
    let row = of("row 3 gap 4 box 6,2,6\n  box 1");
    assert_eq!(row.len(), 6);
    assert!(row.iter().skip(1).step_by(2).all(|b| (b.lo.y - 2.0).abs() < 0.01), "{row:?}");
    // What stands on the whole can be spoken of.
    let named = "it = stack 2 box 6,2,6\n  top = box 1\nball 1 right of top\nshot 1s on top close";
    assert!(Film::compile(named).unwrap().stage(0, Cache::default()).is_ok());
}

#[test]
fn a_heap_stays_inside_the_bowl_it_fell_into() {
    let film = Film::compile("table\n  b = bowl\n    pile 5 ball 3.6").unwrap();
    let mut stage = film.stage(0, Cache::default()).unwrap();
    let v = stage.survey().unwrap();
    assert!(v.collisions.is_empty(), "{:?}", v.collisions);
}

#[test]
fn heaps_and_scatterings_lie_where_they_are_told() {
    let middle = |b: &[Aabb]| b.iter().map(|b| b.center()).fold(em_base::V3::ZERO, |a, p| a + p) / b.len() as f32;
    // On a level place, in a hollow and around a point.
    for src in ["box 60,2,60\n  pile 5 ball 1 at 20,10", "box 60,2,60\n  scatter 6 box 1 at 20,10"] {
        let b = boxes(src, 0);
        let m = middle(&b[1..]);
        assert!((m.x - 20.0).abs() < 1.5 && (m.z - 10.0).abs() < 1.5, "{src}: {m:?}");
        assert!(b[1..].iter().all(|b| b.center().y > 2.45), "{src}: {b:?}");
    }
    // Around what fills the circle, and none is lost.
    let b = boxes("box 60,2,60\n  box 8,3,8 at 0,0\n  scatter 6 box 1 radius 4", 0);
    assert!(b.len() == 8 && b[2..].iter().all(|b| b.center().x.hypot(b.center().z) < 12.0), "{b:?}");
    // Next to something, not on it.
    let b = boxes("box 60,2,60\n  cyl 4 9 at 0,0\n  scatter 6 box 1 left of cyl", 0);
    assert!(b[2..].iter().all(|b| b.hi.x < -4.0 && (b.lo.y - 2.0).abs() < 0.01), "{b:?}");
    // Where there is room.
    let b = boxes("box 60,2,60\n  cyl 4 9 at 0,0\n  pile 4 ball 2", 0);
    assert!(b[2..].iter().all(|b| b.center().x.hypot(b.center().z) > 5.0), "{b:?}");
}

/// One mug finds a place of its own on the ground, but each of many has been given one.
#[test]
fn things_of_the_library_stay_in_line() {
    let wide = |src: &str| {
        let b = boxes(src, 0);
        let thing = if src.starts_with("dish") { 1 } else { 0 };
        let size = b[thing..].iter().fold(Aabb::EMPTY, |a, b| a.union(b)).size();
        size.x.max(size.z)
    };
    for (src, most) in [
        ("stack 4 plate", 30.0),
        ("pile 12 orange", 45.0),
        ("ring 9 radius 8 blueberry", 18.5),
        ("grid 3x3 blueberry", 8.0),
        ("scatter 9 radius 5 blueberry", 12.0),
        ("dish = plate\nscatter 9 blueberry on dish", 27.5),
        // Wherever the radius stands, if it is not one that the thing has.
        ("dish = plate\nscatter 9 radius 4 blueberry on dish", 10.0),
        ("dish = plate\nscatter 9 blueberry radius 4 on dish", 10.0),
        ("dish = plate\nscatter 9 blueberry on dish radius 4", 10.0),
    ] {
        assert!(wide(src) < most, "{src}: {} cm", wide(src));
    }
    let row = boxes("row 5 mug", 0);
    let deep = row.iter().fold(Aabb::EMPTY, |a, b| a.union(b)).size().z;
    assert!(deep < 16.0, "{deep}");
}

/// Around a pat of butter there is little room, some of it in its puddle.
#[test]
fn what_finds_no_room_in_its_circle_lies_around_it_and_on_firm_ground() {
    let b = boxes("a = cyl 12 2\nbutter on a\nscatter 5 box 1.5 radius 2.6 on a", 0);
    let boxes: Vec<&Aabb> = b.iter().filter(|b| (b.size().y - 1.5).abs() < 0.02).collect();
    assert_eq!(boxes.len(), 5);
    for b in boxes {
        let far = b.center().x.hypot(b.center().z);
        assert!(far > 1.5 && far < 11.0 && (b.lo.y - 2.0).abs() < 0.1, "{b:?}");
    }
}

#[test]
fn what_cannot_be_followed_is_told() {
    let told = |src: &str| {
        let film = Film::compile(src).unwrap();
        let r = film.stage(0, Cache::default()).map(|_| ());
        r.err().map(|e| format!("{e:?}")).unwrap_or_default()
    };
    assert!(told("bowl\n  scatter 6 turn 20 ball 1").contains("behind the object"));
    assert!(told("pile 9 walnut").contains("walnut is a material"));
    assert!(told("ring 5").contains("ring of what?") && told("drop 5").contains("drop of what?"));
    assert!(told("pile 3 steam").contains("nothing of steam that could lie on a heap"));
    assert!(told("ball 9\n  cover 20 ball 1 at 2,3").contains("where"));
    assert!(told("box 40,2,40\n  cyl 3 9\n  box 9,1,9 at 12,0\n    ball 1 right of cyl").contains("no cyl in this block"));
}

#[test]
fn a_block_can_speak_of_what_it_stands_on() {
    // One bowl, not a second one inside it.
    for src in ["bowl\n  ball 1 in bowl", "it = bowl\n  ball 1 in it", "box 60,2,60\n  bowl\n    pile 3 ball 1 in bowl"] {
        let film = Film::compile(&format!("{src}\nvoid")).unwrap();
        let v = film.stage(0, Cache::default()).unwrap().survey().unwrap();
        assert_eq!(v.sights.iter().filter(|s| s.size.x > 14.0 && s.size.x < 18.0).count(), 1, "{src}: {:?}", v.sights);
    }
}

/// Only what the library knows as a thing one puts down, and only if it can lie
/// one way or another.
#[test]
fn things_lie_as_they_were_put_down() {
    let size = |line: &str| boxes(&format!("box 60,2,60\n  {line}"), 0)[1..].iter().fold(Aabb::EMPTY, |a, b| a.union(b));
    let (loose, straight) = (size("notebook").size(), size("notebook turn 0").size());
    assert!(loose.x > straight.x + 0.3 && loose.x < straight.x + 5.0, "{loose:?} {straight:?}");
    assert!((size("notebook at 0,0").size() - straight).len() < 0.01);
    let brick = "def brick\n  box 20,5,10\nbrick";
    assert!((boxes(brick, 0)[0].size().x - 20.0).abs() < 0.01);
}

/// Vertices of the first shot, one list for each piece.
fn points(src: &str) -> Vec<Vec<em_base::V3>> {
    let film = Film::compile(&format!("{src}\nvoid")).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    let mut stage = film.stage(0, Cache::default()).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    let scene = stage.scene(0).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    scene.items.iter().map(|i| i.shape.mesh.p.iter().map(|p| i.xf[0].point(*p)).collect()).collect()
}

#[test]
fn a_bunch_stays_inside_its_vessel_and_spreads_above_it() {
    // A jar with walls 4 from its axis, and one with a neck.
    let jar = "lathe 0,0 4,0 4,14 3.7,14 3.7,.3 0,.3";
    let flask = "lathe 0,0 6,0 6,8 2.5,14 2.5,18 2.2,18 2.2,14 5.7,8 5.7,.3 0,.3";
    let reed = "def reed h=20 cut=0\n  tube 0,0,0 0,max(h,cut*2),0 radius .15\n  ball 2 at 0,max(h,cut*2)-2,0\n";
    for (vessel, thing, high) in [(jar, "reed", 14.0), (flask, "reed", 18.0), (jar, "cyl .2 22", 14.0)] {
        let all = points(&format!("{reed}{vessel}\n  bunch 7 {thing}"));
        let stems = &all[1..];
        let below = stems.iter().flatten().filter(|p| p.y < high);
        let wall = |y: f32| if vessel == jar { 3.7 } else { (5.7 - (y - 8.0).max(0.0) * 0.5834).max(2.2) };
        for p in below {
            assert!(p.x.hypot(p.z) < wall(p.y) + 0.05 && p.y > 0.25, "{thing}: {p:?}");
        }
        let top = stems.iter().flatten().filter(|p| p.y > high + 4.0).map(|p| p.x.hypot(p.z)).fold(0.0, f32::max);
        assert!(top > 4.0, "{thing} reaches out {top}");
    }
}

#[test]
fn what_lies_is_stood_up_in_a_bunch() {
    let spoon = "def dipper\n  cyl .3 16 tilt 90,0 at 0,.3,-8\n  ball 1.2 at 0,.3,8\n";
    let all = points(&format!("{spoon}lathe 0,0 4,0 4,9 3.7,9 3.7,.3 0,.3\n  bunch 4 dipper"));
    assert_eq!(all.len(), 5);
    for p in &all[1..] {
        let high = p.iter().map(|p| p.y).fold(0.0, f32::max);
        // The thick end is on top.
        let wide = |from: f32, to: f32| {
            let end = p.iter().filter(|p| (from..to).contains(&p.y)).fold(Aabb::EMPTY, |mut b, p| {
                b.grow(*p);
                b
            });
            end.size().x
        };
        assert!(high > 14.0 && wide(high - 2.5, high + 1.0) > 2.0 && wide(0.0, 1.5) < 1.6, "{high}");
    }
}

/// A ring drawn around its own middle hangs from nothing: tilted, it lies on
/// what is under it wherever it goes.
#[test]
fn a_tilted_ring_lies_on_the_ground() {
    for (around, ground) in [("void", 0.0), ("studio", 0.0), ("table\n", 74.0)] {
        let inside = if ground > 0.0 { "  " } else { "" };
        let f = Film::compile(&format!("{around}\n{inside}r = tube 14*cos(u*2*pi),0,14*sin(u*2*pi) radius 4.5 steel tilt 28\nshot 1s")).unwrap();
        let mut stage = f.stage(0, Cache::default()).unwrap();
        let v = stage.survey().unwrap();
        let r = v.sights.iter().find(|s| s.name == "r").unwrap();
        let scene = &v.scene;
        // The ring is the only thing of steel.
        let ring = scene.items.iter().find(|i| i.materials.iter().any(|m| m.name == "steel")).unwrap();
        let low = ring.shape.mesh.p.iter().map(|p| ring.xf[0].point(*p).y).fold(f32::INFINITY, f32::min);
        assert!((low - ground).abs() < 0.1, "{around}: {low} {r:?}");
        assert!(v.adrift.is_empty(), "{around}: {:?}", v.adrift);
    }
}
