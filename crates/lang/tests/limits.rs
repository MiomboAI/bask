//! A film that asks for more than there is room for is told so at once.

use em_lang::{Cache, Film};
use std::time::Instant;

fn told(src: &str) -> Vec<(u32, String)> {
    let all = Film::compile(src).map_or_else(|e| e, |film| {
        let all = film.proofread();
        if !all.is_empty() {
            return all;
        }
        film.stage(0, Cache::default()).and_then(|mut stage| stage.scene(0)).err().unwrap_or_default()
    });
    all.into_iter().map(|e| (e.span.line, e.msg)).collect()
}

#[test]
fn more_than_there_is_room_for_is_refused_at_once() {
    let long = |n: usize, one: &str| [one].repeat(n).join("+");
    let films = [
        ("solid 10,10,10 len(p-(0,5,0))-3 res .0001", "res 0.0001 is too fine: 0.0199 is the finest for this size"),
        ("solid 10,10,10 len(p-(0,5,0))-3 res 1e-12", "is too fine"),
        ("height 100,100 fbm(p*.1)*5 res .001", "res 0.001 is too fine"),
        ("blades 1000000 6", "count 1000000: 100000 at most"),
        ("blades 100000 6 seg 64", "more than 4000000 triangles"),
        ("fronds 400 60 pairs 400 lobes 64", "more than 4000000 triangles"),
        ("grid 1000x1000 ball 1", "grid 1000000: 200000 at most"),
        ("scatter 1e30 ball 1", "count is 1e30: that is more than there can be"),
        ("pile 5000 ball 1", "pile 5000: 1000 at most"),
        ("drop 5000 ball 1", "drop 5000: 1000 at most"),
        ("stack 6000 ball 1", "stack 6000: 5000 at most"),
        ("for i 1e9\n  ball 1", "it goes from 0 to 200000 times"),
        ("for i 100000\n  for j 100000\n    x = i*j", "loops do so 2000000 times in one shot at most"),
        ("hang linen 9000,9000", "a cloth of 9000 x 9000 cm is too large"),
        ("hang linen 1500,1500", "55.6 m² and 2000 cm to a side at most"),
        ("table\n  drape linen 1500,1500 on table", "40 m² and 2000 cm to a side at most"),
        ("land stone\nsow tuft every .01", "too many of tuft"),
        ("rainfall thick 900", "rainfall cannot be made like this: too many of raindrop in the air"),
        (&format!("text \"{}\" 5", "A".repeat(3_000)), "2000 letters at most"),
        (&format!("ball {}", long(100_000, "1")), "2000 signs in a row at most"),
        (&format!("x = p.x+{}", long(100_000, "p.y")), "2000 signs in a row at most"),
        (&format!("ball {}1{}", "(".repeat(100_000), ")".repeat(100_000)), "200 deep at most"),
        (&format!("ball {}1", "-".repeat(100_000)), "200 deep at most"),
        (&format!("ball {}1{}", "abs(".repeat(100_000), ")".repeat(100_000)), "200 deep at most"),
    ];
    for (line, what) in films {
        let began = Instant::now();
        let e = told(&format!("void\n{line}\nshot 1s"));
        let short = &line[..line.len().min(60)];
        assert!(e.len() == 1 && e[0].0 >= 2 && e[0].1.contains(what), "{short}: {e:?}");
        assert!(began.elapsed().as_secs() < 20, "{short} took {:?}", began.elapsed());
    }
}

#[test]
fn a_loop_in_a_loop_ends_where_the_shot_is_full() {
    let e = told("void\nfor i 2000\n  for j 2000\n    ball 1 at i,0,j\nball 3\nshot 1s");
    assert!(e.len() == 1 && e[0].0 == 4 && e[0].1.contains("one shot holds 200000 things"), "{e:?}");
}

#[test]
fn blocks_and_branches_have_an_end() {
    let blocks: String = (0..3_000).map(|k| format!("{}group\n", " ".repeat(k))).collect();
    let e = told(&format!("{blocks}{}ball 1", " ".repeat(3_000)));
    assert!(e.len() == 1 && e[0].0 == 102 && e[0].1.contains("100 deep at most"), "{e:?}");
    let branches = format!("a = 1\nif a > 2\n  ball 1\n{}", "else if a > 3\n  ball 1\n".repeat(3_000));
    let e = told(&branches);
    assert!(!e.is_empty() && e[0].1.contains("200 else at most"), "{:?}", e.first());
}

#[test]
fn the_picture_has_a_size_and_a_rate_that_can_be_shown() {
    for (line, what) in [("film 100000x100000", "16 to 8192 pixels"), ("film 0x0", "16 to 8192 pixels"), ("film 1e9fps", "1 to 1000 pictures a second"), ("film .0001", "16 to 8192 pixels")] {
        let e = told(&format!("{line}\nball 1\nshot 1s"));
        assert!(e.len() == 1 && e[0].0 == 1 && e[0].1.contains(what), "{line}: {e:?}");
    }
    for line in ["film 7680x4320 60fps", "film 2.39", "film 1080x1920", "film 640x360 120fps"] {
        assert!(told(&format!("{line}\nball 1\nshot 1s")).is_empty(), "{line}");
    }
}

#[test]
fn a_long_film_of_many_lines_is_read_in_one_go() {
    let lines: String = (0..20_000).map(|k| format!("a{k} = ball .1 at {k},0,0\n")).collect();
    let began = Instant::now();
    assert!(Film::compile(&lines).is_ok());
    assert!(began.elapsed().as_secs() < 5, "{:?}", began.elapsed());
}
