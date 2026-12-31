//! Functions of position, compiled.
//!
//! Textures, bump, displacement, signed distance fields, height fields and
//! smoke density are all scalar functions of a few inputs. `Graph` builds
//! them as a hash-consed expression graph (constant folding, common
//! subexpressions and symbolic gradients come for free), `Graph::compile`
//! lowers the graph to a register `Program`, and `Program::run` executes it
//! over batches of up to 64 points with 8-wide arithmetic. What cannot be
//! written down as an expression comes as a `Lattice` of values.

pub mod bounds;
mod edge;
mod erosion;
pub mod graph;
pub mod lattice;
pub mod noise;
pub mod parts;
pub mod program;
mod range;

pub use bounds::{Bounder, Bounds};
pub use graph::{Bin, Graph, Input, Pattern, Tex, Un, N};
pub use lattice::{Lattice, Spans};
pub use parts::Made;
pub use program::{at_point, Machine, Program, CHUNK};
