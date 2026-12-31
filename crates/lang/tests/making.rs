//! The details for makers have the sizes of what they are made for.

mod measure;

use em_base::{v3, V3};
use em_geo::Mesh;
use measure::{closed, volume, whole};
use std::f32::consts::PI;

const MM: f32 = 0.1;

/// No side of a triangle lies just here.
const OFF: f32 = 0.0017;

/// Where a line goes into a body and out of it again, by how far that is from
/// where it begins.
fn walls(m: &Mesh, from: V3, way: V3) -> Vec<f32> {
    let hit = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| m.p[i as usize] - from);
        let sides = [a.cross(b), b.cross(c), c.cross(a)].map(|n| n.dot(way));
        let n = (b - a).cross(c - a);
        (sides.iter().all(|s| *s > 0.0) || sides.iter().all(|s| *s < 0.0)).then(|| n.dot(a) / n.dot(way))
    };
    let mut at: Vec<f32> = m.tri.iter().filter_map(hit).filter(|t| *t > 0.0).collect();
    at.sort_by(f32::total_cmp);
    at
}

/// How far each of them is from the next.
fn between(at: &[f32]) -> Vec<f32> {
    at.windows(2).map(|w| w[1] - w[0]).collect()
}

fn near(a: f32, b: f32, by: f32) -> bool {
    (a - b).abs() < by
}

/// What a line of the source makes, which is closed, just as it is defined: nobody has put
/// it down a little askew.
fn made(line: &str) -> Mesh {
    let m = whole(&format!("{line} at 0,0,0 turn 0"));
    assert!(closed(&m), "{line} has a gap");
    m
}

/// Screws from M3 to M10: how wide the medium holes of ISO 273 are for them, and
/// how wide their heads by ISO 4762, in millimetres. A head is as high as the
/// screw is thick.
const SCREWS: [[f32; 3]; 6] = [[3.0, 3.4, 5.5], [4.0, 4.5, 7.0], [5.0, 5.5, 8.5], [6.0, 6.6, 10.0], [8.0, 9.0, 13.0], [10.0, 11.0, 16.0]];

#[test]
fn a_lug_lets_a_screw_through_and_takes_its_head() {
    for [d, hole, head] in SCREWS {
        let m = made(&format!("lug {d}mm"));
        let h = 1.6 * d * MM;
        let across = |y: f32| between(&walls(&m, v3(-9.0, y, OFF), V3::X))[1] / MM;
        let (low, high) = (across(0.3 * d * MM), across(h - 0.5 * d * MM));
        assert!(near(low, hole, 0.2), "M{d}: a hole of {low} mm");
        assert!(near(high, head + 1.0, 0.2), "M{d}: a seat of {high} mm");
        let deep = walls(&m, v3(0.25 * (hole + head) * MM, h + 1.0, OFF), -V3::Y)[0] - 1.0;
        assert!(near(deep, d * MM, 1e-3), "M{d}: a seat {deep} deep");
        assert!(near(m.bounds().lo.z, -2.0 * d * MM, 1e-3), "{:?}", m.bounds());
    }
    // Half a disc and what is behind it, less the hole and the seat.
    let all = (PI * 0.52 * 0.26 + 1.04 * 0.8) * 0.64 - PI * (0.225f32.powi(2) * 0.24 + 0.16 * 0.4);
    assert!(near(volume(&made("lug 4mm")) / all, 1.0, 0.01));
}

#[test]
fn a_boss_has_a_wall_and_room_for_its_thread() {
    for (words, d, bore) in [("3mm", 3.0, 4.05), ("4mm", 4.0, 5.4), ("4mm bore 5.6mm", 4.0, 5.6), ("6mm h 2", 6.0, 8.1)] {
        let m = made(&format!("boss {words}"));
        let h = m.bounds().hi.y;
        let wide = between(&walls(&m, v3(-9.0, 0.6 * h, OFF), V3::X));
        // Wall, hole and wall.
        let right = |k: usize, mm: f32| near(wide[k], mm * MM, 6e-3);
        assert!(right(0, 0.5 * bore) && right(1, bore) && right(2, 0.5 * bore), "boss {words}: {wide:?}");
        let deep = walls(&m, v3(OFF, h + 1.0, OFF), -V3::Y)[0] - 1.0;
        assert!(near(deep, (2.0 * d + 0.5) * MM, 1e-3), "boss {words}: {deep} deep");
    }
    let post = PI * 0.54f32.powi(2) * (1.0 - 0.25 * 0.85);
    assert!(near(volume(&made("boss 4mm")) / post, 1.0, 0.015));
}

/// By the formula for a beam that is held at one end, of what its skin is drawn
/// out by when the other end gives way.
#[test]
fn a_hook_bears_being_pushed_aside() {
    for (words, give, t, strain) in [("", 0.1, 0.2, 0.02), ("give 1.5mm t 2.5mm strain .04", 0.15, 0.25, 0.04)] {
        let m = made(&format!("snaphook {words}"));
        let long = 0.3 + walls(&m, v3(0.5 * (t + give), 0.3, OFF), V3::Y)[0];
        assert!(near(1.5 * t * give / (long * long), strain, 1e-4), "snaphook {words}: {long} long");
        let wide = |y: f32| between(&walls(&m, v3(-9.0, y, OFF), V3::X));
        assert!(near(wide(0.5 * long)[0], t, 1e-3) && near(wide(long + 1e-3)[0], t + give, 1e-3), "{:?}", wide(long + 1e-3));
    }
}

#[test]
fn a_rib_is_thinner_than_its_wall() {
    for wall in [0.2, 0.3, 0.5] {
        let m = made(&format!("rib h 2 l 1.2 wall {wall}"));
        let thick = between(&walls(&m, v3(0.4, 0.8, -9.0), V3::Z));
        assert!(thick.len() == 1 && near(thick[0], 0.6 * wall, 1e-3), "{thick:?}");
        let long = between(&walls(&m, v3(-9.0, 0.8, OFF), V3::X));
        assert!(near(long[0], 1.2 * (1.0 - 0.8 / 2.0), 1e-3), "{long:?}");
    }
}

#[test]
fn a_shaft_has_a_flat_side_where_it_is_gripped() {
    let m = made("dshaft 5mm 2.4");
    let wide = |y: f32| between(&walls(&m, v3(-9.0, y, OFF), V3::X))[0] / MM;
    assert!(near(wide(1.7), 4.5, 0.03) && near(wide(0.5), 5.0, 0.03), "{} {}", wide(1.7), wide(0.5));
}

/// The five thicknesses of ISO 3601. A ring that does not move is pressed by a
/// fifth to a third, and has to have room for all of it.
#[test]
fn a_seal_is_pressed_and_has_room() {
    for d in [1.78, 2.62, 3.53, 5.33, 6.99] {
        let (bare, m) = (made(&format!("sealgroove 4 {d}mm")), made(&format!("sealgroove 4 {d}mm seal")));
        let top = bare.bounds().hi.y;
        let deep = walls(&bare, v3(4.0, top + 1.0, OFF), -V3::Y)[0] - 1.0;
        let wide = between(&walls(&bare, v3(OFF, top - 0.3 * d * MM, OFF), V3::X))[1];
        let pressed = (m.bounds().hi.y - top) / (d * MM);
        assert!((0.2..0.33).contains(&pressed) && near(deep, (1.0 - pressed) * d * MM, 2e-3), "{d}: {deep} deep, {pressed} pressed");
        let full = PI * 0.25 * (d * MM).powi(2) / (deep * wide);
        assert!((0.7..0.85).contains(&full), "{d}: {full} full");
    }
}

/// Its leaves go around the pin by turns, clear of each other however it is
/// folded, and folded up they lie side by side with the pin between them.
#[test]
fn a_hinge_turns_about_its_pin() {
    let rolled = 0.52 * 0.3 + 0.2;
    for fold in [0, 90, 180] {
        let m = made(&format!("hinge fold {fold}"));
        // Under the pin, where the knuckles are.
        let along = between(&walls(&m, v3(-9.0, rolled - 0.25, OFF), V3::X));
        assert!(along.len() == 9 && along.iter().step_by(2).all(|v| near(*v, 0.768, 2e-3)), "fold {fold}: {along:?}");
        assert!(along.iter().skip(1).step_by(2).all(|v| near(*v, 0.032, 2e-3)), "fold {fold}: {along:?}");
    }
    let shut = between(&walls(&made("hinge fold 180"), v3(0.4, -1.0, -1.5), V3::Y));
    assert!(shut.len() == 3 && near(shut[0], 0.2, 2e-3) && near(shut[1], 0.312, 2e-3) && near(shut[2], 0.2, 2e-3), "{shut:?}");
    // Three holes for an M3, and its flat head.
    let flat = made("hinge");
    for (y, wide) in [(0.03, 0.34), (0.199, 0.6)] {
        let row = between(&walls(&flat, v3(-9.0, y, -0.994), V3::X));
        assert!(row.len() == 7 && row.iter().skip(1).step_by(2).all(|v| near(*v, wide, 0.012)), "{row:?}");
    }
}

/// Flat, half shut or shut, it is the same plates, and the web between them is as
/// long as before. Shut, the plates lie on each other with a slit between them.
#[test]
fn a_web_folds_without_being_drawn_out() {
    let flat = made("livinghinge");
    let web = between(&walls(&flat, v3(OFF, -1.0, OFF), V3::Y));
    assert!(web.len() == 1 && near(web[0], 0.04, 1e-3), "{web:?}");
    for fold in [30, 90, 180] {
        let m = made(&format!("livinghinge fold {fold}"));
        assert!(near(volume(&m) / volume(&flat), 1.0, 3e-3), "fold {fold}: {} of {}", volume(&m), volume(&flat));
    }
    let shut = made("livinghinge fold 180");
    let plates = between(&walls(&shut, v3(OFF, -1.0, -1.0), V3::Y));
    assert!(plates.len() == 3 && near(plates[0], 0.25, 2e-3) && near(plates[1], 0.04, 2e-3) && near(plates[2], 0.25, 2e-3), "{plates:?}");
}
