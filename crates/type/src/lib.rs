//! Lettering drawn in code: a humanist sans and a book face, set with
//! optical spacing, as clean outlines for titles and for solid geometry.

mod face;
mod letters;
mod pen;
mod spacing;
mod union;

pub use face::Face;
pub use union::{area, contains, Loop};

use spacing::Sides;

/// Height of the capitals in the units of the outlines.
pub const CAPS: f64 = 700.0;
/// What a space adds to the distance of two words.
const SPACE: f64 = 215.0;

/// A line of text as outlines, starting at x = 0 on the line y = 0.
pub struct Line {
    /// One set of loops per character.
    pub glyphs: Vec<Vec<Loop>>,
    pub width: f64,
}

impl Line {
    /// Make everything `k` times as wide.
    pub fn squeeze(&mut self, k: f64) {
        self.glyphs.iter_mut().flatten().flatten().for_each(|p| p.0 *= k);
        self.width *= k;
    }
}

/// The characters of `text` that no letter of the face stands for, each once.
pub fn lacking(text: &str, face: &Face) -> String {
    let mut all = String::new();
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        if !all.contains(c) {
            all.push(c);
        }
    }
    all.retain(|c| face.glyph(c).is_none());
    all
}

/// Set a line, with `track` units of extra space between the letters.
/// Characters that the face lacks are left out.
pub fn set(text: &str, face: &Face, track: f64) -> Line {
    let mut line = Line { glyphs: vec![], width: 0.0 };
    let (mut last, mut space) = (None::<Sides>, 0.0);
    for c in text.chars() {
        if c.is_whitespace() {
            space += SPACE + track;
            continue;
        }
        let Some(mut glyph) = face.glyph(c) else { continue };
        let sides = Sides::new(&glyph, !c.is_lowercase());
        if let Some(last) = &last {
            line.width += last.gap(&sides, space > 0.0) + track + space;
        }
        space = 0.0;
        let shift = line.width - sides.lo;
        glyph.iter_mut().flatten().for_each(|p| p.0 += shift);
        line.width += sides.hi - sides.lo;
        line.glyphs.push(glyph);
        last = Some(sides);
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_is_drawn_whole() {
        for face in [Face::sans(1.0), Face::serif(1.0), Face::sans(1.5), Face::serif(0.8)] {
            for c in ('!'..='~').chain("–—·’éÅñçü".chars()).filter(|c| !"$*<>@[\\]^_`{|}~\"".contains(*c)) {
                let g = face.glyph(c).unwrap_or_else(|| panic!("no {c}"));
                let ink: f64 = g.iter().map(|l| area(l)).sum();
                assert!(ink > 3000.0, "{c}: {ink}");
                assert!(g.iter().all(|l| l.iter().all(|p| p.0.is_finite() && p.1.is_finite())), "{c}");
            }
            let holes = |c: char| face.glyph(c).unwrap().iter().filter(|l| area(l) < 0.0).count();
            assert_eq!([holes('o'), holes('B'), holes('8'), holes('&'), holes('n'), holes('e')], [1, 2, 2, 2, 0, 1]);
        }
    }

    #[test]
    fn a_squeezed_line_is_as_high_as_before() {
        let line = || set("Marlow", &Face::serif(1.0), 0.0);
        let (before, mut after) = (line(), line());
        after.squeeze(0.5);
        assert_eq!(after.width, before.width * 0.5);
        let pairs = after.glyphs.iter().flatten().flatten().zip(before.glyphs.iter().flatten().flatten());
        assert!(pairs.clone().count() > 50 && pairs.clone().all(|(p, q)| *p == (q.0 * 0.5, q.1)));
    }

    #[test]
    fn what_a_face_lacks_is_known() {
        let lacks = |s: &str| lacking(s, &Face::serif(1.0));
        assert_eq!([lacks("Größe 8 & más"), lacks("Ωmega Ω zł"), lacks("東京 5$"), lacks("It's 5 % · öÅñ")], ["ß", "Ωł", "東京$", ""]);
    }

    #[test]
    fn open_letters_move_together() {
        let face = Face::sans(1.0);
        let width = |s: &str| set(s, &face, 0.0).width;
        let gap = |s: &str| width(s) - s.chars().map(|c| width(&c.to_string())).sum::<f64>();
        assert!(gap("nn") > 120.0 && gap("oo") < gap("no") && gap("no") < gap("nn"));
        assert!(gap("AV") < 0.0 && gap("To") < 20.0 && gap("HH") > gap("nn"));
        assert!((width("a b") - width("ab") - SPACE).abs() < 60.0);
    }
}
