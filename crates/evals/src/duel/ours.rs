//! A plan as a film.

use super::plan::{Around, Lamp, Matter, Plan, Shape, Thing, P};
use std::fmt::Write;

/// Nothing random is laid over the picture, on neither side: with grain no
/// picture could come near another.
const LOOK: &str = "look digital grain 0";

pub fn film(p: &Plan) -> String {
    let mut out = String::from(LOOK);
    if p.camera.stops != 0.0 {
        let _ = write!(out, " ev {}", p.camera.stops);
    }
    match p.around {
        Around::Glow => out += "\nvoid\n",
        Around::Sky([up, around]) => {
            let _ = writeln!(out, "\nsun up {up} around {around}\nsky clear");
        }
    }
    p.things.iter().for_each(|t| out += &thing(t));
    p.lamps.iter().for_each(|l| out += &lamp(l));
    let c = &p.camera;
    let _ = write!(out, "shot 1s {}mm f{} still from {} to {}", c.lens, c.stop, point(c.from), point(c.to));
    if let Some(d) = c.focus {
        let _ = write!(out, " focus {}", short(d));
    }
    out + "\n"
}

fn thing(t: &Thing) -> String {
    // How far above its foot, by which it is put down, the middle is.
    let (shape, half) = match t.shape {
        Shape::Box(size) => (format!("box {} round 0", point(size)), 0.5 * size[1]),
        Shape::Ball(r) => (format!("ball {r}"), r),
        Shape::Cylinder(r, h) => (format!("cyl {r} {h} round 0"), 0.5 * h),
        Shape::Ring(large, small) => (format!("tube {large}*cos(u*2*pi),{small},{large}*sin(u*2*pi) radius {small}"), small),
    };
    // The foot of what leans is behind its middle and above its lowest level.
    let (sin, cos) = t.tilt.to_radians().sin_cos();
    let foot = turned([0.0, 0.5 * t.height() - half * cos, -half * sin], t.turn);
    let mut out = format!("{} = {shape} at {}", t.name, point(std::array::from_fn(|k| t.at[k] + foot[k])));
    // One number alone would lean it to the side.
    let words = [(t.tilt, format!(" tilt {},0", t.tilt)), (t.turn, format!(" turn {}", t.turn))];
    words.iter().filter(|(by, _)| *by != 0.0).for_each(|(_, word)| out += word);
    // Without the traces of use that things of ours have by themselves.
    out + &match t.of {
        Matter::Matt(c) => format!(" matte color={} clean\n", rgb(c)),
        Matter::Metal { color, rough } => format!(" metal color={} gloss={rough} clean\n", rgb(color)),
        Matter::Lacquer(c) => format!(" lacquer color={} clean\n", rgb(c)),
        Matter::Glass => " crystal clean\n".into(),
    }
}

/// The rival's lamps cannot be seen themselves, so neither can ours.
fn lamp(l: &Lamp) -> String {
    match *l {
        Lamp::Bulb { radius, at: [x, y, z], lumens, kelvin } => {
            format!("bulb {radius} lumens {lumens} kelvin {kelvin} hidden at {}\n", point([x, y - radius, z]))
        }
        Lamp::Panel { size: [w, h], at, to, nits, kelvin } => {
            let d: P = std::array::from_fn(|k| to[k] - at[k]);
            let (turn, tilt) = ((-d[0]).atan2(d[2]), (-d[1]).atan2(d[0].hypot(d[2])));
            let (sin, cos) = tilt.sin_cos();
            // It is laid down by the middle of its lower edge.
            let up = turned([0.0, 0.5 * h * cos, 0.5 * h * sin], turn.to_degrees());
            let foot = std::array::from_fn(|k| at[k] - up[k]);
            format!("panel {w},{h} nits {nits} kelvin {kelvin} hidden at {} tilt {},0 turn {}\n", point(foot), short(tilt.to_degrees()), short(turn.to_degrees()))
        }
    }
}

/// Turned clockwise, as seen from above.
fn turned([x, y, z]: P, degrees: f64) -> P {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [x * cos - z * sin, y, x * sin + z * cos]
}

fn point(p: P) -> String {
    p.map(short).join(",")
}

fn rgb(c: P) -> String {
    format!("rgb({})", point(c))
}

/// A number with no more digits than it takes.
pub fn short(v: f64) -> String {
    let v = (v * 1000.0).round() / 1000.0;
    // No minus before nothing.
    format!("{}", if v == 0.0 { 0.0 } else { v })
}

#[cfg(test)]
mod tests {
    use super::super::plan::tests::ALL;
    use super::*;
    use em_base::{v3, Aabb, V3};
    use em_lang::{Cache, Film};
    use em_scene::LightShape;

    fn close(a: V3, b: P) -> bool {
        (a - v3(b[0] as f32, b[1] as f32, b[2] as f32)).len() < 0.05
    }

    #[test]
    fn everything_is_where_the_plan_has_it() {
        let p = Plan::read("all", ALL).unwrap();
        let film = Film::compile(&film(&p)).unwrap_or_else(|e| panic!("{e:?}\n{}", film(&p)));
        assert!(film.proofread().is_empty(), "{:?}", film.proofread());
        let scene = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
        // Lamps can be seen too.
        assert_eq!(scene.items.len(), p.things.len() + p.lamps.len());
        for (t, i) in p.things.iter().zip(&scene.items) {
            let mut b = Aabb::EMPTY;
            i.shape.mesh.p.iter().for_each(|q| b.grow(i.xf[0].point(*q)));
            assert!(close(b.center(), t.middle()) && (b.size().y as f64 - t.height()).abs() < 0.1, "{}: {b:?} {:?}", t.name, t.middle());
        }
        for l in &p.lamps {
            let found = scene.lights.iter().any(|s| match (l, &s.shape) {
                (Lamp::Panel { size: [w, h], at, to, .. }, LightShape::Rect { c, u, v }) => {
                    let way = v3((to[0] - at[0]) as f32, (to[1] - at[1]) as f32, (to[2] - at[2]) as f32).norm();
                    close(*c, *at) && u.cross(*v).norm().dot(way) > 0.9999 && (u.len() * v.len() * 4.0 - (w * h) as f32).abs() < 1.0
                }
                (Lamp::Bulb { at, radius, .. }, LightShape::Sphere { c, r }) => close(*c, *at) && (*r as f64 - radius).abs() < 1e-3,
                _ => false,
            });
            assert!(found, "{l:?} in {:?}", scene.lights);
        }
        assert!(close(scene.camera.xf[0].o, p.camera.from));
    }

    #[test]
    fn a_sky_and_a_dark_picture_out_of_focus() {
        let mut p = Plan::read("all", &ALL.replace("\"camera\"", "\"sun\": [40, 60], \"camera\"")).unwrap();
        (p.camera.stops, p.camera.focus) = (-6.0, Some(30.0));
        let text = film(&p);
        assert!(text.starts_with("look digital grain 0 ev -6\nsun up 40 around 60\nsky clear\n") && text.ends_with(" focus 30\n"), "{text}");
        assert!(Film::compile(&text).is_ok_and(|f| f.proofread().is_empty()));
    }
}
