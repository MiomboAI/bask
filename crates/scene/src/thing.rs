//! What an author has a name for: a part of a scene that other programs, and
//! not only the renderer, can make something of.

use crate::Item;
use em_base::V3;

#[derive(Clone)]
pub struct Thing {
    pub name: String,
    /// Which of all things it stands on or belongs to.
    pub on: Option<usize>,
    /// The point that it is modelled around.
    pub origin: V3,
    /// What it consists of, without what stands on it.
    pub items: Vec<Item>,
}
