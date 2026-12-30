//! DXF of AutoCAD 2000 [Autodesk] of a cut: its outlines from above in
//! millimetres. Every part is a layer with its name. A round outline is a circle;
//! any other is one line, whose round corners are parts of circles.

use crate::cut::{Cut, DIGITS};
use crate::text::{number, Words};
use em_body::curve::Curve;
use std::io::Write;

/// A file is a row of groups: a number that says what comes, and that. Whoever
/// can be spoken of has a number of its own, in sixteens.
#[derive(Default)]
struct Groups {
    out: Vec<u8>,
    last: usize,
}

impl Groups {
    fn all(&mut self, groups: &[(u16, &str)]) {
        for (code, value) in groups {
            let _ = writeln!(self.out, "{code}\n{value}");
        }
    }

    fn length(&mut self, code: u16, v: f64) {
        let _ = writeln!(self.out, "{code}");
        number(&mut self.out, 10.0 * v, DIGITS);
        self.out.push(b'\n');
    }

    fn new(&mut self) -> String {
        self.last += 1;
        format!("{:X}", self.last)
    }

    fn section(&mut self, name: &str, write: impl FnOnce(&mut Groups)) {
        self.all(&[(0, "SECTION"), (2, name)]);
        write(self);
        self.all(&[(0, "ENDSEC")]);
    }

    /// A table of what has a name: the word for its entries, the class of them,
    /// their names, and what else each has. Gives the numbers of the entries.
    fn table(&mut self, word: &str, class: &str, names: &[&str], more: &[(u16, &str)]) -> Vec<String> {
        let table = self.new();
        self.all(&[(0, "TABLE"), (2, word), (5, &table), (330, "0"), (100, "AcDbSymbolTable"), (70, &names.len().to_string())]);
        let of_measures = word == "DIMSTYLE";
        if of_measures {
            self.all(&[(100, "AcDbDimStyleTable"), (71, "0")]);
        }
        let entries = names.iter().map(|name| {
            let entry = self.new();
            self.all(&[(0, word), (if of_measures { 105 } else { 5 }, &entry), (330, &table), (100, "AcDbSymbolTableRecord"), (100, class), (2, name), (70, "0")]);
            self.all(more);
            entry
        });
        let entries = entries.collect();
        self.all(&[(0, "ENDTAB")]);
        entries
    }

    /// Begin something that is drawn: on which page, on which layer, and what.
    fn drawn(&mut self, word: &str, page: &str, layer: &str, class: &str) {
        let new = self.new();
        self.all(&[(0, word), (5, &new), (330, page), (100, "AcDbEntity"), (8, layer), (100, class)]);
    }
}

pub fn dxf(cut: &Cut) -> Vec<u8> {
    let mut words = Words::default();
    let layers: Vec<String> = cut.parts.iter().map(|p| words.word(&p.name)).collect();
    let mut g = Groups::default();
    g.section("CLASSES", |_| {});
    let mut pages = vec![];
    g.section("TABLES", |g| {
        g.table("VPORT", "AcDbViewportTableRecord", &[], &[]);
        g.table("LTYPE", "AcDbLinetypeTableRecord", &["ByBlock", "ByLayer", "Continuous"], &[(3, ""), (72, "65"), (73, "0"), (40, "0")]);
        let named: Vec<&str> = ["0"].into_iter().chain(layers.iter().map(String::as_str)).collect();
        g.table("LAYER", "AcDbLayerTableRecord", &named, &[(62, "7"), (6, "Continuous")]);
        g.table("STYLE", "AcDbTextStyleTableRecord", &["Standard"], &[(40, "0"), (41, "1"), (50, "0"), (71, "0"), (42, "2.5"), (3, "txt"), (4, "")]);
        g.table("VIEW", "AcDbViewTableRecord", &[], &[]);
        g.table("UCS", "AcDbUCSTableRecord", &[], &[]);
        g.table("APPID", "AcDbRegAppTableRecord", &["ACAD"], &[]);
        g.table("DIMSTYLE", "AcDbDimStyleTableRecord", &["Standard"], &[]);
        pages = g.table("BLOCK_RECORD", "AcDbBlockTableRecord", &["*Model_Space", "*Paper_Space"], &[]);
    });
    g.section("BLOCKS", |g| {
        for (page, name) in pages.iter().zip(["*Model_Space", "*Paper_Space"]) {
            g.drawn("BLOCK", page, "0", "AcDbBlockBegin");
            g.all(&[(2, name), (70, "0"), (10, "0"), (20, "0"), (30, "0"), (3, name), (1, "")]);
            g.drawn("ENDBLK", page, "0", "AcDbBlockEnd");
        }
    });
    g.section("ENTITIES", |g| {
        for (part, layer) in cut.parts.iter().zip(&layers) {
            part.curves.iter().for_each(|c| curve(g, c, &pages[0], layer));
        }
    });
    g.section("OBJECTS", |g| {
        let (root, groups) = (g.new(), g.new());
        g.all(&[(0, "DICTIONARY"), (5, &root), (330, "0"), (100, "AcDbDictionary"), (281, "1"), (3, "ACAD_GROUP"), (350, &groups)]);
        g.all(&[(0, "DICTIONARY"), (5, &groups), (330, &root), (100, "AcDbDictionary"), (281, "1")]);
    });
    g.all(&[(0, "EOF")]);
    // What stands first has to know the numbers that are free.
    let mut head = Groups { last: g.last, ..Groups::default() };
    head.section("HEADER", |h| {
        let free = h.new();
        // Four is millimetres.
        h.all(&[(9, "$ACADVER"), (1, "AC1015"), (9, "$HANDSEED"), (5, &free), (9, "$INSUNITS"), (70, "4"), (9, "$MEASUREMENT"), (70, "1")]);
        for (name, [x, y]) in ["$EXTMIN", "$EXTMAX"].iter().zip(cut.bounds()) {
            h.all(&[(9, name)]);
            [(10, x), (20, y), (30, 0.0)].into_iter().for_each(|(code, v)| h.length(code, v));
        }
    });
    head.out.append(&mut g.out);
    head.out
}

fn curve(g: &mut Groups, c: &Curve, page: &str, layer: &str) {
    match c {
        Curve::Circle { middle, radius } => {
            g.drawn("CIRCLE", page, layer, "AcDbCircle");
            [(10, middle[0]), (20, middle[1]), (30, 0.0), (40, *radius)].into_iter().for_each(|(code, v)| g.length(code, v));
        }
        Curve::Path { from, steps, closed } => {
            g.drawn("LWPOLYLINE", page, layer, "AcDbPolyline");
            // A closed one goes from its last corner back to the first by itself.
            let corners: Vec<_> = [*from].into_iter().chain(steps.iter().map(|s| s.to)).take(steps.len() + !closed as usize).collect();
            g.all(&[(90, &corners.len().to_string()), (70, if *closed { "1" } else { "0" })]);
            for (k, [x, y]) in corners.into_iter().enumerate() {
                g.length(10, x);
                g.length(20, y);
                // How round it goes on from there: 1 is half a circle.
                if let Some(s) = steps.get(k).filter(|s| s.turn != 0.0) {
                    let _ = writeln!(g.out, "42\n{:.9}", (0.25 * s.turn).tan());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cut::{tests::cut_sample, Section};
    use em_body::curve::{Step, P2};

    fn groups(file: &[u8]) -> Vec<(u16, &str)> {
        let lines: Vec<&str> = std::str::from_utf8(file).unwrap().lines().collect();
        lines.chunks(2).map(|c| (c[0].parse().unwrap(), c[1])).collect()
    }

    /// What is drawn, by layers.
    fn drawn(all: &[(u16, &str)]) -> Vec<Section> {
        let from = all.iter().position(|g| *g == (2, "ENTITIES")).unwrap() + 1;
        let mut out: Vec<Section> = vec![];
        for one in all[from..].split(|g| g.0 == 0) {
            let Some(layer) = one.iter().find(|g| g.0 == 8) else { continue };
            let numbers = |code: u16| one.iter().filter(move |g| g.0 == code).map(|g| g.1.parse::<f64>().unwrap() / 10.0);
            let curve = if one.contains(&(100, "AcDbCircle")) {
                Curve::Circle { middle: [numbers(10).next().unwrap(), numbers(20).next().unwrap()], radius: numbers(40).next().unwrap() }
            } else {
                let corners: Vec<P2> = numbers(10).zip(numbers(20)).map(|(x, y)| [x, y]).collect();
                assert!(one.contains(&(90, &corners.len().to_string())));
                let mut turns = vec![];
                for g in one {
                    match g.0 {
                        10 => turns.push(0.0),
                        42 => *turns.last_mut().unwrap() = 4.0 * g.1.parse::<f64>().unwrap().atan(),
                        _ => {}
                    }
                }
                let closed = one.contains(&(70, "1"));
                let to = corners[1..].iter().chain(closed.then_some(&corners[0]));
                Curve::Path { from: corners[0], steps: to.zip(turns).map(|(to, turn)| Step { to: *to, turn }).collect(), closed }
            };
            if out.last().is_none_or(|s| s.name != layer.1) {
                out.push(Section { name: layer.1.into(), curves: vec![] });
            }
            out.last_mut().unwrap().curves.push(curve);
        }
        out
    }

    #[test]
    fn outlines_come_back_in_millimetres() {
        let cut = cut_sample(80.0);
        let file = dxf(&cut);
        let all = groups(&file);
        cut.is_like(&drawn(&all));
        let after = |name: &str| all[all.iter().position(|g| *g == (9, name)).unwrap() + 1].1;
        assert_eq!((after("$ACADVER"), after("$INSUNITS")), ("AC1015", "4"));
    }

    /// Everything has a number of its own, and whoever is spoken of is there.
    #[test]
    fn whoever_is_spoken_of_is_there() {
        let file = dxf(&cut_sample(74.4));
        let all = groups(&file);
        let own: Vec<&str> = all.iter().enumerate().filter(|(i, g)| g.0 == 105 || g.0 == 5 && all[i - 1].1 != "$HANDSEED").map(|(_, g)| g.1).collect();
        assert!(own.iter().enumerate().all(|(i, h)| !own[..i].contains(h)));
        let free = all[all.iter().position(|g| g.1 == "$HANDSEED").unwrap() + 1].1;
        assert!(!own.contains(&free) && own.iter().all(|h| usize::from_str_radix(h, 16).unwrap() < usize::from_str_radix(free, 16).unwrap()));
        assert!(all.iter().filter(|g| g.0 == 330 || g.0 == 350).all(|g| g.1 == "0" || own.contains(&g.1)));
        let layers: Vec<&str> = all.windows(6).filter(|w| w[0].1 == "LAYER" && w[4].1 == "AcDbLayerTableRecord").map(|w| w[5].1).collect();
        assert_eq!(layers, ["0", "glass", "steel", "steel_2", "steel_3"]);
        assert!(all.iter().filter(|g| g.0 == 8).all(|g| layers.contains(&g.1)));
        assert_eq!(all.iter().filter(|g| g.1 == "SECTION").count(), all.iter().filter(|g| g.1 == "ENDSEC").count());
        assert_eq!(all.last(), Some(&(0, "EOF")));
    }
}
