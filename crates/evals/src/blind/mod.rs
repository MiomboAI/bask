//! Can a judge tell a render from a photograph? Pictures of both kinds are
//! mixed under neutral names, somebody who has not seen the key says of each
//! how likely it is to be rendered, and the answers are counted.

mod key;
mod mix;
pub mod odds;
mod score;
mod verdict;

pub use mix::mix;
pub use score::score;
