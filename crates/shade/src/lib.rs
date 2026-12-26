//! Light-surface interaction: the layered surface model and its parts.

pub mod bsdf;
pub mod diffuse;
pub mod fresnel;
pub mod fuzz;
pub mod microfacet;
pub mod tables;

pub use bsdf::{Bsdf, Eval, Outline, Sample, Surface};
pub use tables::Tables;
