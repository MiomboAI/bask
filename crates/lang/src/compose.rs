//! What a camera operator decides without being told: how high and from which
//! side to look, with which lens and stop, and where in the picture the
//! subject goes. Nobody looks at things square on and puts them in the middle.

use em_base::{hash, V3};

/// Degrees by which one steps to the side of a thing. Table edges, floor
/// boards and walls then run askew, as they do in every photograph.
const ASKEW: f32 = 13.0;

/// Degrees above the horizon from which a subject of this size shows best:
/// flat things are looked down on, tall ones met at their own height. In front
/// of what is larger than people one stands on the ground.
pub fn height(size: V3) -> f32 {
    let slim = size.y / size.x.max(size.z).max(1e-3);
    let handy = 7.0 + 33.0 * (-1.3 * slim).exp();
    let large = ((size.max_comp() - 80.0) / 170.0).clamp(0.0, 1.0);
    handy + (4.0 - handy) * large
}

/// The lens for a framing: close things from some way off, wide ones from
/// near by. In mm, by the share of the picture that the subject fills.
pub fn lens(fill: f32) -> f32 {
    match fill {
        f if f > 1.2 => 100.0,
        f if f > 0.7 => 85.0,
        f if f > 0.35 => 50.0,
        _ => 35.0,
    }
}

/// The stop at which something `deep` cm behind the focus is still sharp
/// enough to be read, for a lens of so many mm focused at `far` cm.
pub fn stop(focal: f32, far: f32, deep: f32) -> f32 {
    /// Largest blur, as a share of the picture's width.
    const SOFT: f32 = 1.0 / 220.0;
    let f = focal * 0.1;
    let blur = f * f * deep / ((far - f).max(f) * (far + deep));
    (blur / (3.6 * SOFT)).clamp(1.8, 8.0)
}

/// Something in the picture: where it begins and ends, in half widths from the
/// middle, and how much it matters.
#[derive(Copy, Clone, Debug)]
pub struct Mass {
    pub from: f32,
    pub to: f32,
    pub weight: f32,
}

impl Mass {
    fn middle(&self) -> f32 {
        0.5 * (self.from + self.to)
    }

    /// Share of it that is in a picture moved by `s`.
    fn shown(&self, s: f32) -> f32 {
        let inside = (self.to + s).min(1.0) - (self.from + s).max(-1.0);
        (inside / (self.to - self.from).max(1e-4)).clamp(0.0, 1.0)
    }

    /// How much it hurts to cut it there. A thing is in the picture, or out of
    /// it, or runs clearly out of it; slivers and grazed edges look like
    /// mistakes.
    fn cut(&self, s: f32) -> f32 {
        let v = self.shown(s);
        if v <= 0.0 || v >= 1.0 { 0.0 } else { self.weight * (0.35 + 2.6 * (v - 0.5).powi(2)) }
    }
}

/// Which way the rest lies: what stands around the subject, or else what
/// sticks out of it (a spout, a handle), or else as it happens. -1 or 1.
pub fn side(rest: &[Mass], faces: f32, seed: u32) -> f32 {
    let pull: f32 = rest.iter().map(|m| m.weight * m.middle().clamp(-1.5, 1.5)).sum();
    if pull.abs() > 0.02 {
        pull.signum()
    } else if faces.abs() > 0.04 {
        faces.signum()
    } else if hash::unit(hash::combine(seed, 0x7369)) < 0.5 {
        -1.0
    } else {
        1.0
    }
}

/// How far the camera goes around the subject, in degrees: away from the rest,
/// which so comes to lie behind it instead of beside it.
pub fn around(side: f32, seed: u32) -> f32 {
    -side * ASKEW * (0.8 + 0.4 * hash::unit(hash::combine(seed, 0x6172)))
}

/// Degrees by which one steps aside if two outlines touch, and none.
pub const ASIDE: [f32; 7] = [0.0, 5.0, -5.0, 10.0, -10.0, 15.0, -15.0];

/// What such a step costs, measured in how far outlines may touch instead, as
/// a share of the picture's width.
pub fn strain(aside: f32) -> f32 {
    0.002 * aside.abs()
}

/// Where the subject goes, in half widths to the right of the middle: off
/// centre, with the wider part of the picture on the `side` where the rest
/// is, and so that nothing else is cut in an ugly way.
pub fn offset(subject: Mass, rest: &[Mass], side: f32) -> f32 {
    let wide = subject.to - subject.from;
    let room = (2.0 - wide).max(0.0);
    // A third of the way across for something small, less if it needs room.
    let wanted = -side * 0.2 * room;
    let most = (0.92 - 0.5 * wide).max(0.0);
    let cost = |s: f32| {
        let away = (s - wanted) / (0.2 * room).max(1e-3);
        0.5 * away * away + rest.iter().map(|m| m.cut(s)).sum::<f32>()
    };
    let tries = (-20..=20).map(|k| k as f32 / 20.0 * 0.4 * room).filter(|s| s.abs() <= most);
    tries.min_by(|a, b| cost(*a).total_cmp(&cost(*b))).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    fn mass(middle: f32, wide: f32, weight: f32) -> Mass {
        Mass { from: middle - 0.5 * wide, to: middle + 0.5 * wide, weight }
    }

    #[test]
    fn flat_things_are_looked_down_on_and_tall_ones_met() {
        let up = |x: f32, y: f32| height(v3(x, y, x));
        assert!(up(30.0, 0.3) > 36.0 && up(8.0, 22.0) < 11.0);
        assert!((14.0..24.0).contains(&up(12.0, 10.0)));
        assert!(up(400.0, 700.0) < 5.0);
    }

    #[test]
    fn a_small_thing_goes_to_a_third_and_a_large_one_stays() {
        assert!((offset(mass(0.0, 0.3, 1.0), &[], 1.0) + 0.34).abs() < 0.03);
        assert!(offset(mass(0.0, 1.9, 1.0), &[], 1.0).abs() < 0.03);
    }

    #[test]
    fn the_rest_gets_the_wider_part_and_is_not_grazed() {
        let subject = mass(0.0, 0.5, 1.0);
        let book = [mass(0.95, 0.5, 0.6)];
        let side = side(&book, 0.0, 1);
        let s = offset(subject, &book, side);
        assert!(side > 0.0 && s < -0.15 && book[0].shown(s) > 0.999, "{s}");
        assert!(around(side, 1) < -9.0);
    }

    #[test]
    fn deeper_things_are_stopped_down_for() {
        assert!(stop(85.0, 60.0, 8.0) > stop(85.0, 60.0, 2.0));
        assert_eq!((stop(35.0, 500.0, 1.0), stop(100.0, 40.0, 20.0)), (1.8, 8.0));
    }
}
