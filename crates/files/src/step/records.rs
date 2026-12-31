//! A file of numbered records that speak of each other by their numbers
//! [ISO 10303-21].

use crate::space::PRINTED;
use crate::text::{number, whole};
use em_body::wide::W3;
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Default)]
pub struct Records {
    /// All of them as a file has them, one on a line.
    pub written: Vec<u8>,
    many: usize,
    known: HashMap<String, usize>,
    /// Points by their numbers, for there are more of these than of all else.
    points: HashMap<[i64; 3], usize>,
    /// So many digits behind the point has a length, mm.
    pub digits: usize,
}

impl Records {
    /// One of its own.
    pub fn new(&mut self, record: String) -> usize {
        self.add(|out| out.extend(record.bytes()))
    }

    fn add(&mut self, record: impl FnOnce(&mut Vec<u8>)) -> usize {
        self.many += 1;
        self.written.push(b'#');
        number(&mut self.written, self.many as f64, 0);
        self.written.push(b'=');
        record(&mut self.written);
        self.written.extend(b";\n");
        self.many
    }

    /// One that is there only once, however often it is asked for: of what has the
    /// same numbers nobody needs two.
    pub fn one(&mut self, record: String) -> usize {
        if let Some(&n) = self.known.get(&record) {
            return n;
        }
        let n = self.add(|out| out.extend(record.bytes()));
        self.known.insert(record, n);
        n
    }

    /// A length, cm.
    pub fn length(&self, v: f64) -> String {
        real(PRINTED.unit * v, self.digits)
    }

    /// A place, cm.
    pub fn point(&mut self, p: W3) -> usize {
        let (p, digits) = (PRINTED.point(p), self.digits);
        // The same numbers are the same however many digits there might be.
        let told = p.map(|v| whole(v, digits) * 10i64.pow(9 - digits as u32));
        if let Some(&n) = self.points.get(&told) {
            return n;
        }
        let n = self.add(|out| {
            out.extend(b"CARTESIAN_POINT('',");
            triple(out, p, digits);
            out.push(b')');
        });
        self.points.insert(told, n);
        n
    }

    pub fn way(&mut self, v: W3) -> usize {
        let mut out = b"DIRECTION('',".to_vec();
        triple(&mut out, PRINTED.turned(v), 9);
        out.push(b')');
        self.one(String::from_utf8(out).expect("digits"))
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
}

/// Append a number, which has a point here even if nothing is behind it.
fn pointed(out: &mut Vec<u8>, v: f64, digits: usize) {
    let from = out.len();
    number(out, v, digits);
    if !out[from..].contains(&b'.') {
        out.push(b'.');
    }
}

/// The same by itself.
pub fn real(v: f64, digits: usize) -> String {
    let mut out = vec![];
    pointed(&mut out, v, digits);
    String::from_utf8(out).expect("digits")
}

fn triple(out: &mut Vec<u8>, v: W3, digits: usize) {
    for (k, c) in v.into_iter().enumerate() {
        out.push(if k == 0 { b'(' } else { b',' });
        pointed(out, c, digits);
    }
    out.push(b')');
}

/// The numbers of several records.
pub fn list(all: impl IntoIterator<Item = usize>) -> String {
    let mut out = String::from("(");
    for (k, n) in all.into_iter().enumerate() {
        let _ = write!(out, "{}#{n}", if k == 0 { "" } else { "," });
    }
    out + ")"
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
        // With more digits it is the same one, or another.
        r.digits = 6;
        assert_eq!([r.point([1.0, 2.0, 3.0]), r.point([1.0, 2.0, 3.000001])], [1, 4]);
        assert_eq!(String::from_utf8(r.written).unwrap(), "#1=CARTESIAN_POINT('',(10.,-30.,20.));\n#2=A(#1);\n#3=A(#1);\n#4=CARTESIAN_POINT('',(10.,-30.00001,20.));\n");
    }
}
