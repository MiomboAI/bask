//! A scene with its measures, which belongs to neither tool: centimetres, y
//! up, x to the right, and z towards whoever looks from the front.

use crate::args;
use crate::json::Json;
use std::path::Path;

pub type P = [f64; 3];

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Width, height and depth.
    Box(P),
    /// Its radius.
    Ball(f64),
    /// Radius and height, upright.
    Cylinder(f64, f64),
    /// Radius of the ring and of its section, lying flat.
    Ring(f64, f64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Matter {
    /// Dull and plain. Colours are linear.
    Matt(P),
    Metal { color: P, rough: f64 },
    /// Paint under a clear coat.
    Lacquer(P),
    Glass,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub name: String,
    pub shape: Shape,
    pub of: Matter,
    /// The middle of its lowest level.
    pub at: P,
    /// Degrees: leant back, then turned clockwise as seen from above.
    pub tilt: f64,
    pub turn: f64,
    /// Floors and walls are not what the picture is about.
    pub ground: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Lamp {
    /// A flat square light, equally bright from everywhere in front of it.
    Panel { size: [f64; 2], at: P, to: P, nits: f64, kelvin: f64 },
    Bulb { radius: f64, at: P, lumens: f64, kelvin: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Around {
    /// A dim glow from everywhere.
    Glow,
    /// A clear sky and a sun so many degrees up, and around from the front.
    Sky([f64; 2]),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    pub from: P,
    pub to: P,
    /// Focal length in mm before a film 36 mm wide, and the stop.
    pub lens: f64,
    pub stop: f64,
    /// Distance that is sharp, if it is not that of `to`.
    pub focus: Option<f64>,
    /// Stops brighter than the light asks for.
    pub stops: f64,
    /// Where it stands after a second.
    pub goes: Option<P>,
}

/// How to make the rival's picture as bright as ours, which its own exposure
/// does not do: stops, and the strength of its sun beside its sky.
#[derive(Clone, Debug, PartialEq)]
pub struct Theirs {
    pub ev: f64,
    pub sun: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub name: String,
    pub things: Vec<Thing>,
    pub around: Around,
    pub lamps: Vec<Lamp>,
    pub camera: Camera,
    pub theirs: Theirs,
}

impl Thing {
    /// How high it is as it stands there.
    pub fn height(&self) -> f64 {
        let (sin, cos) = self.tilt.to_radians().sin_cos();
        let (sin, cos) = (sin.abs(), cos.abs());
        match self.shape {
            Shape::Box([_, h, d]) => h * cos + d * sin,
            Shape::Ball(r) => 2.0 * r,
            Shape::Cylinder(r, h) => h * cos + 2.0 * r * sin,
            Shape::Ring(large, small) => 2.0 * (large * sin + small),
        }
    }

    pub fn middle(&self) -> P {
        [self.at[0], self.at[1] + 0.5 * self.height(), self.at[2]]
    }

    /// Half of its largest measure.
    pub fn reach(&self) -> f64 {
        match self.shape {
            Shape::Box([w, h, d]) => 0.5 * w.max(h).max(d),
            Shape::Ball(r) => r,
            Shape::Cylinder(r, h) => r.max(0.5 * h),
            Shape::Ring(large, small) => large + small,
        }
    }
}

impl Plan {
    /// A plan from its file, by whose name it is known.
    pub fn open(path: &str) -> Result<Plan, String> {
        let name = Path::new(path).file_stem().map_or("plan".into(), |n| n.to_string_lossy());
        Plan::read(&name, &args::read(path)?).map_err(|e| format!("{path}: {e}"))
    }

    pub fn read(name: &str, text: &str) -> Result<Plan, String> {
        let all = Json::read(text)?;
        let matter = part(&all, "matter")?.object().ok_or("matter takes names")?;
        let matter = matter.iter().map(|(n, m)| Ok((n.as_str(), stuff(m).map_err(|e| format!("{n}: {e}"))?))).collect::<Result<Vec<_>, String>>()?;
        let mut things = vec![];
        for (i, t) in list(&all, "things")?.iter().enumerate() {
            let one = thing(t, &matter).map_err(|e| format!("thing {}: {e}", i + 1))?;
            // Several alike, each a step further on.
            let (count, step) = (num(t, "times", 1.0)?, if t.get("step").is_some() { point(t, "step")? } else { [0.0; 3] });
            for k in 0..count as usize {
                let name = if count > 1.0 { format!("{}{}", one.name, k + 1) } else { one.name.clone() };
                things.push(Thing { name, at: std::array::from_fn(|a| one.at[a] + k as f64 * step[a]), ..one.clone() });
            }
        }
        let around = match all.get("sun") {
            Some(_) => Around::Sky(numbers(&all, "sun")?),
            None => Around::Glow,
        };
        let lamps = if all.get("lamps").is_some() { list(&all, "lamps")?.iter().map(lamp).collect::<Result<_, _>>()? } else { vec![] };
        let (c, t) = (part(&all, "camera")?, part(&all, "theirs")?);
        let goes = if c.get("goes").is_some() { Some(point(c, "goes")?) } else { None };
        let camera = Camera { from: point(c, "from")?, to: point(c, "to")?, lens: need(c, "lens")?, stop: need(c, "stop")?, focus: None, stops: 0.0, goes };
        Ok(Plan { name: name.into(), things, around, lamps, camera, theirs: Theirs { ev: need(t, "ev")?, sun: num(t, "sun", 0.0)? } })
    }

    /// The things that the picture is about.
    pub fn subjects(&self) -> impl Iterator<Item = &Thing> {
        self.things.iter().filter(|t| !t.ground)
    }
}

fn thing(t: &Json, matter: &[(&str, Matter)]) -> Result<Thing, String> {
    let text = |k: &str| part(t, k)?.text().map(String::from).ok_or(format!("{k} is no word"));
    let shape = if t.get("box").is_some() {
        Shape::Box(point(t, "box")?)
    } else if t.get("ball").is_some() {
        Shape::Ball(need(t, "ball")?)
    } else if t.get("cylinder").is_some() {
        let [r, h] = numbers(t, "cylinder")?;
        Shape::Cylinder(r, h)
    } else {
        let [large, small] = numbers(t, "ring").map_err(|_| "it is a box, a ball, a cylinder or a ring")?;
        Shape::Ring(large, small)
    };
    let of = text("of")?;
    let of = matter.iter().find(|m| m.0 == of).ok_or(format!("there is no matter {of}"))?.1.clone();
    let ground = matches!(t.get("ground"), Some(Json::Bool(true)));
    Ok(Thing { name: text("name")?, shape, of, at: point(t, "at")?, tilt: num(t, "tilt", 0.0)?, turn: num(t, "turn", 0.0)?, ground })
}

fn stuff(m: &Json) -> Result<Matter, String> {
    Ok(match part(m, "is")?.text() {
        Some("matt") => Matter::Matt(point(m, "color")?),
        Some("metal") => Matter::Metal { color: point(m, "color")?, rough: need(m, "rough")? },
        Some("lacquer") => Matter::Lacquer(point(m, "color")?),
        Some("glass") => Matter::Glass,
        _ => return Err("it is matt, metal, lacquer or glass".into()),
    })
}

fn lamp(l: &Json) -> Result<Lamp, String> {
    let (at, kelvin) = (point(l, "at")?, need(l, "kelvin")?);
    Ok(match l.get("panel") {
        Some(_) => Lamp::Panel { size: numbers(l, "panel")?, at, to: point(l, "to")?, nits: need(l, "nits")?, kelvin },
        None => Lamp::Bulb { radius: need(l, "bulb")?, at, lumens: need(l, "lumens")?, kelvin },
    })
}

fn part<'a>(j: &'a Json, name: &str) -> Result<&'a Json, String> {
    j.get(name).ok_or(format!("{name} is missing"))
}

fn list<'a>(j: &'a Json, name: &str) -> Result<&'a [Json], String> {
    part(j, name)?.list().ok_or(format!("{name} is no list"))
}

fn need(j: &Json, name: &str) -> Result<f64, String> {
    part(j, name)?.num().ok_or(format!("{name} is no number"))
}

fn num(j: &Json, name: &str, usual: f64) -> Result<f64, String> {
    if j.get(name).is_some() { need(j, name) } else { Ok(usual) }
}

fn numbers<const N: usize>(j: &Json, name: &str) -> Result<[f64; N], String> {
    let all: Option<Vec<f64>> = list(j, name)?.iter().map(Json::num).collect();
    all.and_then(|v| v.try_into().ok()).ok_or(format!("{name} takes {N} numbers"))
}

fn point(j: &Json, name: &str) -> Result<P, String> {
    numbers(j, name)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Every kind of thing once, and every kind of matter.
    pub const ALL: &str = r#"{
        "matter": {"wall": {"is": "matt", "color": [0.5, 0.4, 0.3]}, "steel": {"is": "metal", "color": [0.7, 0.7, 0.8], "rough": 0.2},
                   "red": {"is": "lacquer", "color": [0.6, 0.06, 0.08]}, "clear": {"is": "glass"}},
        "things": [
            {"name": "floor", "box": [400, 10, 300], "at": [0, -10, 0], "of": "wall", "ground": true},
            {"name": "crate", "box": [30, 20, 40], "at": [-50, 0, 10], "turn": 30, "of": "wall", "times": 2, "step": [0, 20, 0]},
            {"name": "ring", "ring": [14, 4.5], "at": [-10, 0, 40], "tilt": 28, "turn": -15, "of": "steel"},
            {"name": "ball", "ball": 11, "at": [30, 0, -20], "of": "red"},
            {"name": "post", "cylinder": [7, 21], "at": [60, 0, 20], "of": "clear"}],
        "lamps": [{"panel": [80, 50], "at": [120, 150, 90], "to": [0, 10, 0], "nits": 3000, "kelvin": 5500},
                  {"bulb": 3, "at": [-90, 120, 30], "lumens": 700, "kelvin": 2700}],
        "camera": {"from": [40, 70, 260], "to": [0, 10, 0], "lens": 50, "stop": 8},
        "theirs": {"ev": 1.5}
    }"#;

    #[test]
    fn a_plan_is_read_with_all_it_has() {
        let p = Plan::read("all", ALL).unwrap();
        let names: Vec<_> = p.things.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["floor", "crate1", "crate2", "ring", "ball", "post"]);
        assert_eq!((p.things[2].at, p.subjects().count(), p.lamps.len()), ([-50.0, 20.0, 10.0], 5, 2));
        assert!((p.things[3].height() - 2.0 * (14.0 * 28f64.to_radians().sin() + 4.5)).abs() < 1e-9);
        assert_eq!(p.around, Around::Glow);
    }

    #[test]
    fn what_is_wrong_in_a_plan_is_told() {
        let e = |from: &str, to: &str| Plan::read("p", &ALL.replace(from, to)).unwrap_err();
        assert_eq!(e("\"of\": \"red\"", "\"of\": \"blue\""), "thing 4: there is no matter blue");
        assert_eq!(e("\"ball\": 11", "\"egg\": 11"), "thing 4: it is a box, a ball, a cylinder or a ring");
        assert_eq!(e("\"is\": \"glass\"", "\"is\": \"jelly\""), "clear: it is matt, metal, lacquer or glass");
        assert_eq!(e("\"theirs\": {\"ev\": 1.5}", "\"theirs\": {}"), "ev is missing");
    }

    #[test]
    fn every_plan_in_the_folder_can_be_read() {
        for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../evals/duel/plans")).unwrap() {
            let f = f.unwrap().path();
            let text = std::fs::read_to_string(&f).unwrap();
            Plan::read("p", &text).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        }
    }
}
