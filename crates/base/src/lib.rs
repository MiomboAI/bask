//! Foundation types shared by every crate: scalar and 8-wide vectors, affine
//! transforms, hashing, low-discrepancy sampling, images, colour and threads.
//!
//! Conventions used throughout the engine:
//! - lengths are centimetres, angles in code are radians, time is seconds;
//! - y is up, the frame is right-handed;
//! - colours are linear with Rec.709 primaries unless a name says otherwise.

pub mod color;
mod deflate;
pub mod fft;
pub mod hash;
pub mod img;
pub mod par;
pub mod png;
pub mod power;
pub mod sampler;
pub mod simd;
pub mod spare;
pub mod vec;

pub use img::Image;
pub use power::power;
pub use simd::{Fx8, Ix8, Mx8, V3x8, Xf8, LANES};
pub use vec::{v3, Aabb, Xf, V3};
