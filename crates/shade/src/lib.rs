//! Light-surface interaction: the layered BSDF and its energy tables.

pub mod bsdf;
pub mod tables;

pub use bsdf::{Bsdf, Eval, Sample, Surface};
pub use tables::Tables;
