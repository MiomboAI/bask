//! A file of numbered records that speak of each other by their numbers
//! [ISO 10303-21].

use crate::space::PRINTED;
use crate::text::number;
use em_body::wide::W3;
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Default)]
pub struct Records {
    all: Vec<String>,
    known: HashMap<String, usize>,
    /// So many digits behind the point has a length, mm.
    pub digits: usize,
}

impl Records {
    /// One of its own.
    pub fn new(&mut self, record: String) -> usize {
        self.all.push(record);
        self.all.len()
    }

    /// One that is there only once, however often it is asked for: of what has the
    /// same numbers nobody needs two.
    pub fn one(&mut self, record: String) -> usize {
        if let Some(&n) = self.known.get(&record) {
            return n;
        }
        let n = self.new(record.clone());
        self.known.insert(record, n);
        n
    }

    /// A length, cm.
    pub fn length(&self, v: f64) -> String {
        real(PRINTED.unit * v, self.digits)
    }

    /// A place, cm.
    pub fn point(&mut self, p: W3) -> usize {
        let p = triple(PRINTED.point(p), self.digits);
        self.one(format!("CARTESIAN_POINT('',{p})"))
    }

    pub fn way(&mut self, v: W3) -> usize {
        let v = triple(PRINTED.turned(v), 9);
        self.one(format!("DIRECTION('',{v})"))
    }

    /// Where something is, which way it stands, and which way across that is its
    /// first.
    pub fn place(&mut self, at: W3, axis: W3, first: W3) -> usize {
        let place = self.placed(at, axis, first);
        self.one(place)
    }

    /// The same as a record that is not there yet.
    pub fn placed(&mut self, at: W3, axis: W3, first: W3) -> String {
        let (at, axis, first) = (self.point(at), self.way(axis), self.way(first));
        format!("AXIS2_PLACEMENT_3D('',#{at},#{axis},#{first})")
    }

    /// All of them, one on a line.
    pub fn write(&self, out: &mut String) {
        for (k, r) in self.all.iter().enumerate() {
            let _ = writeln!(out, "#{}={r};", k + 1);
        }
    }
}

/// A number, which has a point here even if nothing is behind it.
pub fn real(v: f64, digits: usize) -> String {
    let mut out = vec![];
    number(&mut out, v, digits);
    if !out.contains(&b'.') {
        out.push(b'.');
    }
    String::from_utf8(out).expect("digits")
}

fn triple(v: W3, digits: usize) -> String {
    format!("({})", v.map(|c| real(c, digits)).join(","))
}

/// The numbers of several records.
pub fn list(all: impl IntoIterator<Item = usize>) -> String {
    format!("({})", all.into_iter().map(|n| format!("#{n}")).collect::<Vec<_>>().join(","))
}

pub fn truth(v: bool) -> &'static str {
    if v { ".T." } else { ".F." }
}

/// A name between its quotes; letters that are not plain ones go by their numbers.
pub fn text(name: &str) -> String {
    let mut out = String::from("'");
    for c in name.chars() {
        let _ = match c {
            '\'' | '\\' => write!(out, "{c}{c}"),
            ' '..='~' => write!(out, "{c}"),
            '\0'..='\u{ffff}' => write!(out, "\\X2\\{:04X}\\X0\\", c as u32),
            _ => write!(out, "\\X4\\{:08X}\\X0\\", c as u32),
        };
    }
    out.push('\'');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_have_a_point_and_names_are_in_plain_letters() {
        assert_eq!([real(40.0, 4), real(-0.25, 4), real(0.1, 0)], ["40.", "-0.25", "0."]);
        assert_eq!(text("Ann's Käse"), "'Ann''s K\\X2\\00E4\\X0\\se'");
    }

    #[test]
    fn a_point_is_there_once_and_a_corner_as_often_as_it_is_asked_for() {
        let mut r = Records { digits: 4, ..Records::default() };
        // Centimetres with y up are millimetres with z up.
        assert_eq!([r.point([1.0, 2.0, 3.0]), r.point([1.0, 2.0, 3.0000001]), r.new("A(#1)".into()), r.new("A(#1)".into())], [1, 1, 2, 3]);
        let mut out = String::new();
        r.write(&mut out);
        assert_eq!(out, "#1=CARTESIAN_POINT('',(10.,-30.,20.));\n#2=A(#1);\n#3=A(#1);\n");
    }
}
