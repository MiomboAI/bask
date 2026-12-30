//! From rendered light to a finished picture: noise filtering, exposure and
//! the response of lens and film, titles.

pub mod denoise;
pub mod develop;
pub mod expose;
pub mod metric;
pub mod page;
pub mod photo;
pub mod title;

pub use denoise::{denoise, last, still, Plate, Sieve};
pub use develop::{develop, fade, to_bytes, to_words};
pub use expose::{meter, Exposure};
pub use page::Page;
pub use title::titles;
