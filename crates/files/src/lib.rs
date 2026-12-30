//! Model files: what stands in a scene, for other programs.
//!
//! A `Model` is plain data: bodies, each of them once however many copies of it
//! stand there, what they are made of, and a tree of named parts that says
//! where they are. Every format has a file of its own here, which makes the
//! bytes of a model. In a `Model` lengths are centimetres and y is up; each
//! format turns and scales that into what its readers expect.

mod amf;
mod body;
mod curve;
mod cut;
mod dae;
mod dxf;
mod exact;
mod glb;
mod groups;
mod lines;
mod mend;
mod model;
mod obj;
mod off;
mod overlap;
mod pack;
mod ply;
#[cfg(test)]
mod read;
mod sides;
mod space;
mod step;
mod stl;
mod stuff;
mod svg;
mod text;
mod threemf;
mod unite;
mod usd;
mod vox;
mod voxels;
mod wide;
mod x3d;
mod zip;

pub use body::Body;
pub use curve::Curve;
pub use cut::{Cut, Section};
pub use exact::Exact;
pub use model::{Model, Part};
pub use overlap::Overlap;
pub use step::step;
pub use stuff::Stuff;

/// A format, by the ending of its files.
pub struct Format {
    pub ending: &'static str,
    pub write: fn(&Model) -> Vec<u8>,
    /// What a one in it is, in words.
    pub unit: fn(&Model) -> String,
    /// Is a body that several parts have in it only once?
    pub shares: bool,
    /// Does it make one of solids that stand in each other?
    pub joins: bool,
    /// What belongs beside it: a file of the same name with this ending.
    pub beside: Option<(&'static str, fn(&Model) -> Vec<u8>)>,
}

impl Format {
    /// One that has every part with a body of its own.
    const fn apart(ending: &'static str, unit: fn(&Model) -> String, write: fn(&Model) -> Vec<u8>) -> Format {
        Format { ending, write, unit, shares: false, joins: false, beside: None }
    }

    const fn sharing(ending: &'static str, unit: fn(&Model) -> String, write: fn(&Model) -> Vec<u8>) -> Format {
        Format { shares: true, ..Format::apart(ending, unit, write) }
    }

    /// How many triangles of `model` it has to write.
    pub fn triangles(&self, model: &Model) -> usize {
        if self.shares { model.bodies.iter().map(|b| b.tri.len()).sum() } else { model.triangles() }
    }
}

fn metres(_: &Model) -> String {
    "metres".into()
}

fn centimetres(_: &Model) -> String {
    "cm".into()
}

fn millimetres(_: &Model) -> String {
    "mm".into()
}

fn voxels(model: &Model) -> String {
    format!("voxels of {}", space::length(voxels::grain(model)))
}

pub const FORMATS: &[Format] = &[
    Format::sharing("glb", metres, glb::glb),
    Format::sharing("gltf", metres, glb::gltf),
    Format::apart("stl", millimetres, stl::stl),
    Format::sharing("3mf", millimetres, threemf::threemf),
    Format { beside: Some(("mtl", obj::mtl)), ..Format::apart("obj", metres, obj::obj) },
    Format::apart("ply", metres, ply::ply),
    Format::apart("off", metres, off::off),
    Format::sharing("usda", centimetres, usd::usda),
    Format::sharing("usdz", centimetres, usd::usdz),
    Format::sharing("dae", centimetres, dae::dae),
    Format::apart("amf", millimetres, amf::amf),
    Format::sharing("x3d", metres, x3d::x3d),
    Format::sharing("wrl", metres, x3d::wrl),
    Format { joins: true, ..Format::apart("vox", voxels, vox::vox) },
];

/// The ending of a model by its true faces.
pub const TRUE_FACES: &str = "step";

/// A format for the outlines of a cut, in millimetres.
pub struct Drawing {
    pub ending: &'static str,
    pub write: fn(&Cut) -> Vec<u8>,
}

pub const DRAWINGS: &[Drawing] = &[Drawing { ending: "svg", write: svg::svg }, Drawing { ending: "dxf", write: dxf::dxf }];
