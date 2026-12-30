//! Solid lettering for signs and engravings: the outlines of `em-type` made
//! into bodies. They lie on the ground, to be read from the front, capitals
//! `height` high and the line centred on x = 0.

use crate::limits;
use em_base::{v3, Xf, V3};
use em_geo::{shapes::extrude, Mesh};
use em_type::{area, contains, lacking, Face, Line, Loop, CAPS};

type P2 = (f32, f32);

/// A slab leaves this much around the capitals, and is this thick, in
/// capital heights.
const BORDER: f32 = 0.6;
const THICK: f32 = 0.2;

/// Can `text` be written in the letters of `face`?
pub fn check(text: &str, face: &Face) -> Result<(), String> {
    if text.chars().count() > limits::LETTERS {
        return Err(format!("a text has {} letters at most", limits::LETTERS));
    }
    let lacking = lacking(text, face);
    if lacking.is_empty() {
        return Ok(());
    }
    let some: String = lacking.chars().take(12).collect();
    Err(format!("no letters for {some}: there are Latin ones, figures and . , : ; ! ? ' - ( ) / & + = % #"))
}

/// Letters as bodies `depth` thick.
pub fn raised(line: &Line, height: f32, depth: f32, round: f32) -> Mesh {
    let mut all = Mesh::default();
    for glyph in &line.glyphs {
        let (ink, gaps) = sorted(glyph.iter());
        for l in &ink {
            all.append(&body(l, &inside(l, &ink, &gaps), line, height, depth, round));
        }
    }
    all
}

/// A slab with the letters sunk `depth` into it.
pub fn engraved(line: &Line, height: f32, depth: f32, round: f32) -> Mesh {
    let (ink, gaps) = sorted(line.glyphs.iter().flatten());
    let thick = (THICK * height).max(2.0 * depth);
    let (x, z) = (0.5 * line.width as f32 * height / CAPS as f32 + BORDER * height, BORDER * height);
    let sheet = |less: f32| [(-x + less, -height - z + less), (x - less, -height - z + less), (x - less, z - less), (-x + less, z - less)];
    // The letters go all the way through, a floor below them stops the eye.
    // It ends inside the slab, so that no seam shows around it.
    let open: Vec<_> = ink.iter().filter(|l| parent(l, &gaps).is_none()).map(|l| page(l, line, height)).collect();
    let mut all = extrude(&sheet(0.0), &open, thick, round);
    for l in &gaps {
        all.append(&body(l, &inside(l, &gaps, &ink), line, height, thick, round));
    }
    all.append(&extrude(&sheet(0.1 * thick), &[], thick - depth, 0.0));
    all
}

/// Stand it up on its lowest edge or leave it lying, centred front to back.
pub fn posed(mut m: Mesh, lying: bool) -> Mesh {
    if !lying {
        m.transform(&Xf::rotate(V3::X, std::f32::consts::FRAC_PI_2));
    }
    let b = m.bounds();
    m.transform(&Xf::translate(v3(0.0, -b.lo.y, -0.5 * (b.lo.z + b.hi.z))));
    m
}

/// Loops around ink, and loops around what it leaves open.
fn sorted<'a>(loops: impl Iterator<Item = &'a Loop>) -> (Vec<&'a Loop>, Vec<&'a Loop>) {
    loops.partition(|l| area(l) > 0.0)
}

/// The narrowest of `loops` that goes around `l`.
fn parent<'a>(l: &Loop, loops: &[&'a Loop]) -> Option<&'a Loop> {
    loops.iter().filter(|o| contains(o, l[0])).min_by(|a, b| area(a).abs().total_cmp(&area(b).abs())).copied()
}

/// Those of `inner` that lie directly in `l`, one of `outer`.
fn inside<'a>(l: &Loop, outer: &[&Loop], inner: &[&'a Loop]) -> Vec<&'a Loop> {
    inner.iter().filter(|i| parent(i, outer).is_some_and(|p| std::ptr::eq(p, l))).copied().collect()
}

fn body(l: &Loop, holes: &[&Loop], line: &Line, height: f32, thick: f32, round: f32) -> Mesh {
    let holes: Vec<_> = holes.iter().map(|h| page(h, line, height)).collect();
    extrude(&page(l, line, height), &holes, thick, round)
}

/// On the ground the page runs towards the eye.
fn page(l: &Loop, line: &Line, height: f32) -> Vec<P2> {
    let k = height as f64 / CAPS;
    l.iter().map(|p| (((p.0 - 0.5 * line.width) * k) as f32, (-p.1 * k) as f32)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_type::set;

    /// Volume by the divergence theorem: right only if every body is closed
    /// and faces outwards.
    fn volume(m: &Mesh) -> f32 {
        m.tri.iter().map(|t| t.map(|i| m.p[i as usize])).map(|[a, b, c]| a.dot(b.cross(c)) / 6.0).sum()
    }
    fn ink(l: &Line, height: f32) -> f32 {
        l.glyphs.iter().flatten().map(|g| area(g) as f32).sum::<f32>() * (height / CAPS as f32).powi(2)
    }

    #[test]
    fn letters_are_closed_bodies() {
        for face in [Face::sans(1.0), Face::serif(1.0)] {
            let l = set("Bog 8&%", &face, 0.0);
            let m = raised(&l, 7.0, 2.0, 0.0);
            assert!((volume(&m) / (ink(&l, 7.0) * 2.0) - 1.0).abs() < 0.01, "{} {}", volume(&m), ink(&l, 7.0) * 2.0);
            // Upright they stand on the ground and are as high as they were long.
            let (lying, up) = (posed(m.clone(), true).bounds(), posed(m, false).bounds());
            assert!(up.lo.y.abs() < 1e-3 && (up.hi.y - (lying.hi.z - lying.lo.z)).abs() < 1e-3);
            assert!((up.hi.z - 1.0).abs() < 1e-3 && (up.lo.z + 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn engraving_takes_out_the_letters() {
        let l = set("Bog 8", &Face::serif(1.0), 0.0);
        let (h, depth) = (10.0, 0.5);
        let m = engraved(&l, h, depth, 0.0);
        let b = m.bounds();
        assert!((b.hi.y - THICK * h).abs() < 1e-4 && (b.hi.z - b.lo.z - h * (1.0 + 2.0 * BORDER)).abs() < 1e-3);
        // Slab and islands without the letters, plus the floor inside.
        let slab = (b.hi.x - b.lo.x) * (b.hi.z - b.lo.z);
        let less = 0.2 * THICK * h;
        let floor = (b.hi.x - b.lo.x - less) * (b.hi.z - b.lo.z - less) * (THICK * h - depth);
        let want = (slab - ink(&l, h)) * THICK * h + floor;
        assert!((volume(&m) / want - 1.0).abs() < 0.01, "{} {want}", volume(&m));
    }
}
