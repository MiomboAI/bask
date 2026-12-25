//! The Emulsion language: a few words per shot in, a `Scene` per frame out.

pub mod air;
pub mod ast;
pub mod error;
pub mod lexer;
pub mod parse;
pub mod pattern;
pub mod eval;
pub mod value;
pub mod args;
pub mod arrange;
pub mod build;
pub mod cover;
pub mod curve;
pub mod film;
pub mod group;
pub mod idiom;
pub mod lamps;
pub mod look;
pub mod material;
pub mod motion;
pub mod place;
pub mod plants;
pub mod prims;
pub mod scenery;
pub mod shape;
pub mod sims;
pub mod sound;
pub mod stage;
pub mod survey;
pub mod title;
pub mod view;
pub mod vista;

pub use build::Cache;
pub use error::Error;
pub use film::{Film, Stage, Survey};
pub use survey::Sight;
