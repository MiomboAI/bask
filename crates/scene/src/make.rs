//! What sets one lens apart from another.
//!
//! In focus all good lenses show the same. But the disc of a lamp far out of focus
//! is a picture of the lens itself: one has rings like a cut onion, another is
//! mottled, a third shows its iris or draws a green line around everything. No two
//! photographers have the same.

use em_base::hash::{combine, Rng};

/// How a lens is made. What an ordinary one has as well counts in multiples of that.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Make {
    /// Its ridges, marks and specks are its own.
    pub seed: u32,
    /// How deep the ridges are that a mould left on one of its glasses, 0 without any,
    /// how many there are to the radius of the pupil at f/2, and how far their middle is
    /// from that of light for the side of the picture, outwards or inwards.
    pub ridges: f32,
    pub feed: f32,
    pub moulded: f32,
    /// How far these rings are broken into pieces, 0 where every one is whole.
    pub broken: f32,
    /// How clear the zones are that polishing left on it or on another glass, 0 without
    /// any, how many there are to the same radius, and whether all of them are higher in
    /// the middle, so that there is a dot as well as rings.
    pub zones: f32,
    pub wide: f32,
    pub dot: bool,
    /// The grain that polishing left, and how much more there is of what is half as large,
    /// in doublings.
    pub polish: f32,
    pub fine: f32,
    pub dust: f32,
    /// Its widest stop, where nothing else is said the usual one for its focal length.
    pub widest: Option<f32>,
    pub iris: Iris,
    /// Light through the outer parts of the glass, and what is done against that at
    /// the rim.
    pub spherical: f32,
    pub zonal: f32,
    /// What is left of the first of these beyond that, half-widths of the picture at the
    /// widest stop. The discs behind the focus are domes with more, bowls with less.
    pub bent: f32,
    /// How much less light comes through the rim of its pupil than through the middle, at f/1. With
    /// the iris closed it is less, by the square of the stop.
    pub fade: f32,
    /// How much more light it gathers on the outer side of a disc at the side of the
    /// picture, and on one side of all of them, as a share at the rim.
    pub coma: f32,
    pub slanted: [f32; 2],
    /// What is left of both near the rim of the pupil: per half-width of the picture that a
    /// disc is further out, and everywhere to the right and up.
    pub edged: [f32; 3],
    /// And how much more light there is at the very rim of discs behind the focus, all around, and less
    /// before it: what the outermost zone of the glass bends too much, or with a number below 0 too little.
    pub zone: f32,
    /// How much more or less than usual the lamps that it is used for differ in what they
    /// shine to one side and to the other, how many of them gather light into a crescent, and how
    /// many throw a thin bright line across their disc.
    pub uneven: f32,
    pub crescents: f32,
    pub lines: f32,
    /// How strongly the camera that it is on sharpens its pictures, 1 as most do.
    pub crisp: f32,
    /// Red and blue: how far behind green they meet, how much larger their image is,
    /// and how far it is aside, in half-widths of the picture.
    pub axial: [f32; 2],
    pub lateral: [f32; 2],
    pub aside: [[f32; 2]; 2],
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Iris {
    /// Where its first corner is, in blades.
    pub turn: f32,
    /// The stop from which on it is no longer a circle, and how many stops later the
    /// blades are straight.
    pub from: f32,
    pub over: f32,
    /// How round it is at last: 0 with straight sides, less if they bend inwards.
    pub least: f32,
    /// By what share of the radius its blades differ, two out of three of them.
    pub uneven: f32,
}

impl Default for Make {
    fn default() -> Make {
        Make {
            seed: 0,
            ridges: 0.0,
            feed: 12.0,
            moulded: 0.15,
            broken: 0.0,
            zones: 0.0,
            wide: 6.0,
            dot: true,
            polish: 1.0,
            fine: 0.0,
            dust: 1.0,
            widest: None,
            iris: Iris { turn: 0.2, from: 2.8, over: 2.7, least: 0.0, uneven: 0.0 },
            spherical: 1.0,
            zonal: 1.0,
            bent: 0.0,
            fade: SPREAD + SLANT,
            coma: 0.05,
            slanted: [0.02, -0.03],
            edged: [0.0; 3],
            zone: 0.0,
            uneven: 1.0,
            crisp: 1.0,
            crescents: 0.0,
            lines: 0.0,
            axial: [1.0; 2],
            lateral: [1.0; 2],
            aside: [[0.0; 2]; 2],
        }
    }
}

/// By how many stops the iris is closed: who wants large discs opens a lens as far as
/// it goes, or nearly. In nine of ten photographs of lamps the discs at the sides are cut by
/// the barrel. In one of three they are not quite round, and in one of fourteen they have
/// corners that nobody can miss.
const CLOSED: [f32; 8] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.7];
const BLADES: [u32; 8] = [5, 6, 7, 7, 7, 8, 9, 9];
/// Lamps with a line of their own across their disc: in 70 photographs one can see one in 4 of 642
/// discs, each in another photograph, and of those that are drawn here one sees somewhat less than half.
const LINES: f32 = 0.015;
/// Rings to the radius of the pupil at f/2 that what works them out (`lens/ridges`) can still tell apart.
const MOST_RINGS: f32 = 40.0;
/// The errors of `MAKES` in the renderer are those of lenses that open to this. Slower ones
/// have smaller errors on the film: a zoom that opens to f/8, in terms of a large sensor, a
/// good third of them.
const FAST: f32 = 1.8;
/// Lamps out of focus have discs that are darker towards the rim, behind the focus and before it: in
/// the middle one of 77 photographs the light at four fifths of the radius is .87 of that near the
/// middle, in one of ten .71, in another as much. It is so in large discs as in small ones, while
/// what is left of spherical aberration is the less of a disc the larger that is. So it is a share
/// of the light, and there are two that grow with the square of how far out it comes through. A
/// lens that is sharp beside the middle of the picture as well sends light to its focus at an angle
/// whose sine, not its tangent, goes with that (Abbe). Beyond the focus such light parts the more,
/// and the place r of a disc has (1 - (r / 2N)^2)^2 of what its middle has.
const SPREAD: f32 = 0.5;
/// And light at a slant is lost: at every coated glass, and in the pixels, which lie at the bottom of
/// a well. So much is what those photographs have more than the first, at the stops that lamps are
/// taken with: a tenth of all light at f/1.4.
const SLANT: f32 = 0.4;
/// The stop is told as on a large sensor. Seven in ten of the cameras with which lamps are taken have
/// a smaller one, and a lens that is in truth as much wider open; one in twelve has a tiny one. But
/// hardly anybody has a lens that opens further than this.
const SMALLER: [f32; 2] = [1.55, 4.7];
const WIDEST: f32 = 1.25;

impl Make {
    /// What its glasses have on them is told in radii of the pupil at f/2. A lens that does
    /// not open as far has smaller ones and as much on them, so that it shows as much in
    /// its discs: by this factor the pupil that it is told by is smaller.
    pub fn slow(&self) -> f32 {
        self.widest.map_or(1.0, |stop| stop / 2.8)
    }

    /// Lens number `n` of all that are used at this stop, 0 being the ordinary one; how
    /// many blades its iris has, and how far its barrel reaches over it at the side of the
    /// picture.
    pub fn number(n: u32, stop: f32) -> (Make, Option<(u32, f32)>) {
        if n == 0 {
            return (Make::default(), None);
        }
        let mut r = Rng::new(combine(0x6c65_6e73, n));
        // Two out of three are within a factor of `wide`.
        let mut about = |usual: f32, wide: f32, most: f32| (usual * wide.powf(r.gauss())).clamp(usual / most, usual * most);
        let (ridges, polish, dust) = (about(1.6, 1.8, 2.0), about(1.0, 2.2, 2.8), about(1.0, 2.2, 5.0));
        let (spherical, zonal) = (about(1.0, 1.6, 3.0), about(1.0, 1.6, 3.0));
        // Discs at the sides are cut by a third of their radius, in some pictures by most of it.
        let (fringe, barrel) = (about(1.7, 1.7, 2.4), about(0.33, 1.8, 2.6));
        // Rings lie around the middle of a disc at the side of the picture as well, or as far from it as
        // three quarters of its radius: that was so in eight photographs, per half-width of the picture.
        let moulded = about(0.25, 2.2, 3.5);
        let (zones, wide) = (about(6.5, 1.8, 3.0), about(4.2, 1.3, 1.6));
        // Out of 74 photographs of lamps seven have rings in their discs that one sees at once,
        // broad and uneven, two to four of them to the radius, and in five of the seven there is
        // a dot in the middle. In three more they are faint. In 45 newer photographs
        // describers find rings in 19 and clear ones in 10, and most of these are fine, six and more to
        // the radius: many newer lenses have a glass from a mould. Lamps are not points, though. Where
        // the image of one is a twentieth of the disc, little is left of fine rings.
        let (ridges, zones) = match r.f() {
            f if f < 0.03 => (ridges, 0.0),
            f if f < 0.13 => (0.0, zones),
            f if f < 0.45 => (ridges, 0.0),
            _ => (0.0, 0.0),
        };
        // In three of ten such photographs the circles are whole or nearly so, in the others they are
        // in pieces.
        let mut pieces = Rng::new(combine(0x7069_6563, n));
        let broken = if pieces.f() < 0.33 { 0.1 + 0.3 * pieces.f() } else { 0.7 + 0.5 * pieces.f() };
        let dot = Rng::new(combine(0x646f_7421, n)).f() < 0.5;
        // Seven to seventeen rings to the radius of a lens that is wide open, as photographs have them.
        // Finer ones are lost in all but the largest discs.
        let feed = 10.0 * 2.4f32.powf(r.f());
        let pick = |of: f32| (of * 8.0) as usize % 8;
        let widest = stop * 2f32.powf(-0.5 * CLOSED[pick(r.f())]);
        // Those of a lens that opens less far lie closer together, as its glass is as much smaller.
        let slow = (widest / 2.8).max(1.0);
        let (feed, moulded) = ((feed * slow).min(MOST_RINGS), moulded / slow);
        // The blades of most are bent so that a closed iris is almost round.
        let least = match r.f() {
            f if f < 0.7 => 0.35 + 0.45 * r.f(),
            f if f < 0.9 => 0.0,
            _ => -0.7,
        };
        // Where one colour's disc ends outside of the others there is a line of it around all of
        // them, a pixel or two wide in full HD, no wider in large discs, and with fast lenses
        // no more than with slow ones: those are made with more care. It is green or magenta where
        // red and blue meet in the same place, orange or blue where they do not. Behind the focus
        // it is green with six lenses in seven: in 1,600 discs of 60 photographs red ends inside of
        // green, and blue still further in.
        let (side, fringe) = (if r.f() < 0.15 { -1.0 } else { 1.0 }, fringe * widest);
        let axial = if r.f() < 0.85 { [side * fringe, side * fringe * (0.4 + 0.6 * r.f())] } else { [0.5 * side * fringe, -0.5 * side * fringe] };
        let larger = 1.0 + 1.8 * r.gauss();
        let aside = [r.gauss(), r.gauss()].map(|v| 3.5e-4 * v);
        let blades = 0.012 * Rng::new(combine(0x626c_6164, n)).gauss().abs();
        let small = (FAST / widest).min(1.0).powf(0.67);
        // From one photograph to the next that differs far more than between two lamps in one.
        let uneven = (0.8 * Rng::new(combine(0x6c61_6d70, n)).gauss()).clamp(-1.6, 1.4).exp();
        let mut caps = Rng::new(combine(0x6361_7073, n));
        let crescents = if caps.f() < 0.25 { 0.3 + 0.4 * caps.f() } else { 0.06 };
        // One photograph in three has discs with a line along one side of the rim and hardly any
        // light along the other. In some it is always the same side, in others that towards the
        // middle of the picture or away from it.
        let mut sides = Rng::new(combine(0x7369_6465, n));
        let strong = if sides.f() < 0.35 { 1.0 } else { 0.25 };
        let edged = [0.55, 0.4, 0.4].map(|v| (strong * v * sides.gauss()).clamp(-1.4, 1.4));
        // A sixth of them have a line all around: in 7 of 39 photographs a tenth of the radius along the
        // rim is lighter than what lies inside of it, by .035 of the code value on the whole. The waves of
        // light do not do that: beside their bright line there is a dark one, and both together have no
        // more light than the rest.
        let mut all_around = Rng::new(combine(0x7269_6d73, n));
        let zone = if all_around.f() < 0.18 { 0.25 + 0.4 * all_around.f() } else { (0.08 * all_around.gauss()).clamp(-0.2, 0.2) };
        // Every maker of cameras sharpens in its own way.
        let crisp = 1.5f32.powf(Rng::new(combine(0x6361_6d65, n)).gauss()).clamp(0.4, 2.0);
        let mut size = Rng::new(combine(0x7369_7a65, n));
        let smaller = match size.f() {
            f if f < 0.3 => 1.0,
            f if f < 0.92 => SMALLER[0],
            _ => SMALLER[1],
        };
        let smaller = if stop / smaller < WIDEST { 1.0 } else { smaller };
        let fade = (SPREAD + SLANT * 1.5f32.powf(size.gauss().clamp(-2.0, 2.0))) * smaller * smaller;
        // The glass from a mould sits before the iris or behind it.
        let moulded = if Rng::new(combine(0x6d6f_756c, n)).f() < 0.5 { -moulded } else { moulded };
        let make = Make {
            seed: n,
            ridges,
            feed,
            moulded,
            broken,
            zones,
            wide,
            dot,
            polish,
            fine: (0.12 * r.gauss()).clamp(-0.25, 0.25),
            dust,
            widest: Some(widest),
            iris: Iris { turn: r.f(), from: widest * 1.05, over: 0.4 + 2.8 * r.f(), least, uneven: blades },
            spherical: small * spherical,
            zonal: small * zonal,
            // Makers leave a little of it, so that what lies behind the focus is soft. Discs that are
            // brighter towards the rim are rare: two photographs of the 77 have more than 1.1 times the
            // light of the middle at four fifths of the radius.
            bent: small * (0.001 + 0.0015 * r.gauss()).clamp(-0.002, 0.005),
            fade,
            // In 33 photographs the discs are brighter towards the middle of the picture, by a
            // fifth per half-width on the whole and by two thirds in some, and in one out of four
            // away from it.
            coma: (0.28 * r.gauss() - 0.2).clamp(-0.9, 0.5),
            slanted: [0.1 * r.gauss(), 0.1 * r.gauss()],
            edged,
            zone,
            uneven,
            crescents,
            lines: LINES,
            crisp,
            axial,
            lateral: [larger + 0.4 * r.gauss(), larger + 0.4 * r.gauss()],
            aside: [aside, aside.map(|v| -0.8 * v)],
        };
        (make, Some((BLADES[pick(r.f())], barrel)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Camera;

    /// A slow lens that is open as far as it goes cuts the discs at the sides of a picture
    /// like a fast one, and those whose iris is closed a little do it less.
    #[test]
    fn discs_are_cut_by_lenses_that_are_wide_open() {
        for stop in [1.8, 4.0, 11.0] {
            let (mut open, mut closed) = (vec![], vec![]);
            for n in 1..=99 {
                let cam = Camera { fstop: stop, ..Camera::default() }.with_lens(n);
                if cam.make.widest == Some(stop) { &mut open } else { &mut closed }.push(cam.open_share(1.0));
            }
            let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
            let least = |v: &[f32]| v.iter().copied().fold(1.0, f32::min);
            assert!(open.iter().all(|s| (0.45..0.95).contains(s)) && (0.74..0.84).contains(&mean(&open)), "f/{stop}: {} {}", mean(&open), least(&open));
            assert!(closed.iter().all(|s| *s > 0.45) && mean(&closed) > mean(&open) + 0.05, "f/{stop}: {} {}", mean(&closed), least(&closed));
        }
    }

    #[test]
    fn no_lens_is_like_another_and_all_can_be_built() {
        let all: Vec<_> = (0..=99).map(|n| Make::number(n, 2.8)).collect();
        for (i, (a, iris)) in all.iter().enumerate() {
            assert!(all[..i].iter().all(|b| b.0 != *a));
            assert!([a.polish, a.dust, a.spherical, a.zonal, a.uneven].iter().all(|v| (0.1..9.0).contains(v)) && a.ridges <= 3.21, "{a:?}");
            assert!(iris.is_none_or(|(blades, barrel)| (5..=9).contains(&blades) && (0.1..0.87).contains(&barrel)));
        }
        // Four in ten have narrow rings, two thirds of them broken ones, and one in ten broad zones, about half
        // of those with a dot. Five in eight are open as far as they go. Behind the focus of most red and
        // blue end inside of green. One in six draws a line all around.
        let some = |of: fn(&Make) -> bool| all.iter().filter(|m| of(&m.0)).count();
        let (narrow, wide, open) = (some(|m| m.ridges > 0.0), some(|m| m.zones > 0.0), some(|m| m.widest == Some(2.8)));
        let dots = some(|m| m.zones > 0.0 && m.dot);
        let (pieces, around) = (some(|m| m.ridges > 0.0 && m.broken > 0.5), some(|m| m.zone > 0.2));
        assert!((narrow / 2..narrow * 5 / 6).contains(&pieces) && (11..23).contains(&around), "{pieces} {around}");
        assert!((26..44).contains(&narrow) && (5..15).contains(&wide) && (3..wide - 2).contains(&dots) && (50..74).contains(&open), "{narrow} {wide} {dots} {open}");
        // Smaller glasses have as many rings: those of a lens that opens to f/8 lie closer together.
        assert!(all.iter().all(|m| (10.0..=MOST_RINGS).contains(&m.0.feed)) && (1..=99).all(|n| Make::number(n, 8.0).0.feed >= Make::number(n, 2.8).0.feed));
        assert!((1..=99).filter(|n| Make::number(*n, 8.0).0.feed > 25.0).count() > 70);
        let (green, apart) = (some(|m| m.axial.iter().all(|v| *v > 0.0)), some(|m| m.axial[0] * m.axial[1] < 0.0));
        assert!((62..84).contains(&green) && (8..25).contains(&apart), "{green} {apart}");
    }
}
