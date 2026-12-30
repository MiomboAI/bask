//! Light on its way: how much of it a shot shows.

/// A shot in which one second shows only some nanoseconds. All its lamps go on,
/// or off, at one moment, and the lens sees it at `after` of the nearest of them:
/// what is further away, or looked at in a mirror, follows as light arrives.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Flight {
    /// Nanoseconds that a second shows.
    pub pace: f32,
    /// Seconds from the start of the shot.
    pub after: f32,
    /// They have been burning, and go out.
    pub off: bool,
}
