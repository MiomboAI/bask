//! Model files: what stands in a scene, for other programs.
//!
//! A `Model` is plain data: bodies, each of them once however many copies of it
//! stand there, what they are made of, and a tree of named parts that says
//! where they are. Every format has a file of its own here, which makes the
//! bytes of a model. In a `Model` lengths are centimetres and y is up; each
//! format turns and scales that into what its readers expect.

mod body;
mod glb;
mod mend;
mod model;
mod obj;
mod off;
mod pack;
mod ply;
#[cfg(test)]
mod read;
mod sides;
mod space;
mod stl;
mod stuff;
mod text;
mod threemf;
mod wide;
mod zip;

pub use body::Body;
pub use model::{Model, Part};
pub use stuff::Stuff;

/// A format, by the ending of its files.
pub struct Format {
    pub ending: &'static str,
    pub write: fn(&Model) -> Vec<u8>,
    /// What belongs beside it: a file of the same name with this ending.
    pub beside: Option<(&'static str, fn(&Model) -> Vec<u8>)>,
}

const fn alone(ending: &'static str, write: fn(&Model) -> Vec<u8>) -> Format {
    Format { ending, write, beside: None }
}

pub const FORMATS: &[Format] = &[
    alone("glb", glb::glb),
    alone("gltf", glb::gltf),
    alone("stl", stl::stl),
    alone("3mf", threemf::threemf),
    Format { ending: "obj", write: obj::obj, beside: Some(("mtl", obj::mtl)) },
    alone("ply", ply::ply),
    alone("off", off::off),
];
