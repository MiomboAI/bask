//! Bodies: what a mesh for pictures is as a thing.
//!
//! A `Body` has the triangles of a mesh, closed all around and facing outwards. A
//! `Solid` has its true faces: a hole there is one round face and not a row of
//! flat pieces, with circles around its ends. `Overlap` tells how much of a body
//! is there more than once, and `making` what about it cannot be made or will break.
//! Lengths are centimetres.

mod body;
pub mod curve;
mod groups;
pub mod lines;
pub mod making;
mod mend;
mod overlap;
mod sides;
pub mod solid;
pub mod wide;

pub use body::{Body, CRACK};
pub use curve::Curve;
pub use overlap::Overlap;
pub use solid::Solid;
