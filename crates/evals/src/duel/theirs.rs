//! A plan as a script for Jolteon: metres, z up, y away from the front.

use super::ours::short;
use super::plan::{Around, Lamp, Matter, Plan, Shape, Thing, P};
use std::fmt::Write;

/// Nits to one unit of its radiance.
const UNIT: f64 = 683.0;
/// What `void` shines with in our language.
const GLOW: P = [24.64, 21.56, 18.04];

/// What its `render` is told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setting {
    /// `realtime`, `fast` or `pt`.
    pub engine: &'static str,
    /// Whether it works at half the size and enlarges what comes out.
    pub half: bool,
    pub paths: u32,
    /// Its noise filter, `off` for none.
    pub filter: &'static str,
    pub seed: u32,
    pub size: [usize; 2],
    /// Its own check may refuse to write a picture.
    pub strict: bool,
}

pub fn script(p: &Plan, set: &Setting) -> String {
    let mut out = String::new();
    for (i, t) in p.things.iter().enumerate() {
        out += &thing(t, i);
    }
    match p.around {
        Around::Glow => {
            let _ = writeln!(out, "env(\"solid\", color={})", tuple(GLOW.map(|v| v / UNIT)));
        }
        Around::Sky([up, around]) => {
            let _ = writeln!(out, "env(\"clear_day_sky\", sun_el={up}, sun_az={around})");
            let _ = writeln!(out, "sun_light(\"sun\", az={around}, el={up}, power={}, temp=5600, angle=0.53)", p.theirs.sun);
        }
    }
    for (i, l) in p.lamps.iter().enumerate() {
        out += &lamp(l, i);
    }
    let c = &p.camera;
    let away = c.from.iter().zip(c.to).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt();
    let focus = short(c.focus.unwrap_or(away) / 100.0);
    let _ = writeln!(out, "camera(lens={}, sensor=36, fstop={}, focus={focus}, pos={}, target={})", c.lens, c.stop, place(c.from), place(c.to));
    let Setting { engine, half, paths, filter, seed, size: [w, h], strict } = *set;
    let ev = short(p.theirs.ev + c.stops);
    let _ = write!(out, "render(engine=\"{engine}\", res=({w}, {h}), tone=\"agx\", ev={ev}, bloom=0, strict={strict}");
    if engine == "pt" {
        let _ = write!(out, ", spp={paths}, denoise=\"{filter}\", adaptive=0, seed={seed}");
    }
    if half {
        out += ", rt_scale=0.5";
    }
    out + ")\n"
}

/// The camera of the scene as Sculta reads it, which draws shapes without lamps.
pub fn view(p: &Plan, [w, h]: [usize; 2]) -> String {
    let c = &p.camera;
    let list = |at: P| format!("[{}]", to(at).map(short).join(", "));
    let up = 2.0 * (18.0 / c.lens * h as f64 / w as f64).atan().to_degrees();
    format!("{{\"eye\": {}, \"target\": {}, \"up\": [0, 0, 1], \"width\": {w}, \"height\": {h}, \"fov_y_degrees\": {}}}\n", list(c.from), list(c.to), short(up))
}

/// Its shapes alone, as a script for Sculta, which can say more about them.
pub fn shapes(p: &Plan) -> String {
    let part = |t: &Thing| {
        let [x, y, z] = to(t.at).map(short);
        let of = match t.of {
            Matter::Matt(c) | Matter::Metal { color: c, .. } | Matter::Lacquer(c) => format!("color{}", tuple(c)),
            Matter::Glass => "mat(\"glass\", transmission=1)".into(),
        };
        format!("{} = {} | align(x,center,{x}) | align(y,center,{y}) | align_z0({z}) | {of}\n", t.name, shape(t))
    };
    p.things.iter().map(part).collect()
}

/// The shape of a thing, leant and turned.
fn shape(t: &Thing) -> String {
    let shape = match t.shape {
        Shape::Box([w, h, d]) => format!("box({})", metres(&[w, d, h])),
        Shape::Ball(r) => format!("sphere({}, segs=64)", metres(&[r])),
        Shape::Cylinder(r, h) => format!("cyl({}, segs=64)", metres(&[r, h])),
        Shape::Ring(large, small) => format!("torus({})", metres(&[large, small])),
    };
    let turned = if (t.tilt, t.turn) == (0.0, 0.0) { String::new() } else { format!(" | rot({}, 0, {})", short(t.tilt), short(-t.turn)) };
    shape + &turned
}

fn thing(t: &Thing, i: usize) -> String {
    let [x, y, z] = to(t.at).map(short);
    let mut m = format!("mat(\"m{i}\", base=");
    m += &match t.of {
        Matter::Matt(c) => format!("{}, metallic=0, rough=0.9", tuple(c)),
        Matter::Metal { color, rough } => format!("{}, metallic=1, rough={rough}", tuple(color)),
        Matter::Lacquer(c) => format!("{}, metallic=0, rough=0.35, coat=1, coat_rough=0.03", tuple(c)),
        Matter::Glass => "(1, 1, 1), metallic=0, rough=0, trans=1, ior=1.56".into(),
    };
    let ground = if t.ground { " | hero(false)" } else { "" };
    format!("{} = {} | place(x={x}, y={y}, z={z}) | {m}){ground}\n", t.name, shape(t))
}

fn lamp(l: &Lamp, i: usize) -> String {
    match *l {
        Lamp::Panel { size: [w, h], at, to, nits, kelvin } => {
            let lumens = std::f64::consts::PI * nits * w * h * 1e-4;
            let (size, at, to) = (metres(&[w, h]), place(at), place(to));
            format!("area_light(\"panel{i}\", size=({size}), pos={at}, target={to}, lumens={}, temp={kelvin}, feather=0, spread=180)\n", short(lumens))
        }
        Lamp::Bulb { radius, at, lumens, kelvin } => {
            format!("point_light(\"bulb{i}\", pos={}, lumens={lumens}, temp={kelvin}, radius={})\n", place(at), short(radius / 100.0))
        }
    }
}

/// One of our points in its axes, in metres.
fn to([x, y, z]: P) -> P {
    [x / 100.0, -z / 100.0, y / 100.0]
}

fn place(p: P) -> String {
    format!("({})", to(p).map(short).join(", "))
}

fn metres(v: &[f64]) -> String {
    v.iter().map(|v| short(v / 100.0)).collect::<Vec<_>>().join(", ")
}

fn tuple(c: P) -> String {
    format!("({})", c.map(|v| format!("{}", (v * 1e5).round() / 1e5)).join(", "))
}

#[cfg(test)]
mod tests {
    use super::super::plan::tests::ALL;
    use super::*;

    #[test]
    fn a_plan_in_its_words() {
        let p = Plan::read("all", ALL).unwrap();
        let set = Setting { engine: "pt", half: false, paths: 4, filter: "atrous", seed: 3, size: [640, 360], strict: false };
        let text = script(&p, &set);
        assert!(script(&p, &Setting { engine: "realtime", half: true, ..set }).ends_with("bloom=0, strict=false, rt_scale=0.5)\n"));
        assert_eq!(view(&p, [640, 360]), "{\"eye\": [0.4, -2.6, 0.7], \"target\": [0, 0, 0.1], \"up\": [0, 0, 1], \"width\": 640, \"height\": 360, \"fov_y_degrees\": 22.895}\n");
        for line in [
            "floor = box(4, 3, 0.1) | place(x=0, y=0, z=-0.1) | mat(\"m0\", base=(0.5, 0.4, 0.3), metallic=0, rough=0.9) | hero(false)",
            "crate2 = box(0.3, 0.4, 0.2) | rot(0, 0, -30) | place(x=-0.5, y=-0.1, z=0.2) | mat(\"m2\", base=(0.5, 0.4, 0.3), metallic=0, rough=0.9)",
            "ring = torus(0.14, 0.045) | rot(28, 0, 15) | place(x=-0.1, y=-0.4, z=0) | mat(\"m3\", base=(0.7, 0.7, 0.8), metallic=1, rough=0.2)",
            "area_light(\"panel0\", size=(0.8, 0.5), pos=(1.2, -0.9, 1.5), target=(0, 0, 0.1), lumens=3769.911, temp=5500, feather=0, spread=180)",
            "camera(lens=50, sensor=36, fstop=8, focus=2.698, pos=(0.4, -2.6, 0.7), target=(0, 0, 0.1))",
            "render(engine=\"pt\", res=(640, 360), tone=\"agx\", ev=1.5, bloom=0, strict=false, spp=4, denoise=\"atrous\", adaptive=0, seed=3)",
        ] {
            assert!(text.lines().any(|l| l == line), "{line}\nis not in\n{text}");
        }
    }
}
