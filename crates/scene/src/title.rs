//! Lettering laid over the finished picture.

use em_base::V3;

#[derive(Clone, Debug, Default)]
pub struct Title {
    /// Closed outlines, solids counter-clockwise and holes clockwise, in
    /// picture heights from the anchor, y up.
    pub outlines: Vec<Vec<[f32; 2]>>,
    /// The point of the picture they hang from: -1 to 1 from left to right
    /// and from the bottom to the top.
    pub anchor: [f32; 2],
    /// Linear Rec.709, 1 being the white of the screen.
    pub color: V3,
    pub opacity: f32,
    /// How much of the picture behind has given way to black.
    pub black: f32,
    pub free: Free,
}

/// What nobody has decided about a title, so that it can go by the picture.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Free {
    /// How high it hangs.
    pub place: bool,
    /// Whether it is white or dark.
    pub tone: bool,
}

impl Title {
    /// Does nothing of the picture behind show?
    pub fn covers(&self) -> bool {
        self.black >= 1.0
    }

    /// Has nobody said where it hangs, or in which tone?
    pub fn is_free(&self) -> bool {
        self.free.place || self.free.tone
    }
}
