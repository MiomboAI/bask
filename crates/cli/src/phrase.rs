//! Turns of phrase that several commands share.

use em_base::V3;

/// Of a list, so many are named; the rest is counted.
const NAMED: usize = 4;

/// A number to the hundredth, without zeros at its end.
pub fn short(v: f32) -> String {
    // Adding nothing takes the sign off a zero.
    format!("{}", (v as f64 * 100.0).round() / 100.0 + 0.0)
}

/// A number without a fraction, and without a sign if it is none.
pub fn whole(v: f32) -> String {
    format!("{:.0}", v.round() + 0.0)
}

/// Width, height and depth: `9.6x12x9.6cm`.
pub fn size(s: V3) -> String {
    let n = |v: f32| if v < 9.95 { format!("{v:.1}") } else { format!("{v:.0}") };
    format!("{}x{}x{}cm", n(s.x), n(s.y), n(s.z))
}

/// So many digits that count, and all of those before the point.
fn counting(v: f32, digits: i32) -> String {
    let k = 10u64.pow((digits - 1 - v.max(1e-9).log10().floor() as i32).clamp(0, 9) as u32) as f64;
    format!("{}", (v as f64 * k).round() / k)
}

/// `12.4`, `9.62`, `120`
fn three(v: f32) -> String {
    counting(v, 3)
}

/// A share that is only about so much: `12%`, `6.7%`, `0.31%`.
pub fn percent(share: f64) -> String {
    format!("{}%", counting(100.0 * share as f32, 2))
}

/// Width, height and depth as exactly as one reads them off a gauge, in the
/// unit that the smallest of them asks for: `9.62x12.4x9.62cm`, `120x80x0.4mm`.
pub fn gauged(sides: &[f32]) -> String {
    let least = sides.iter().copied().fold(f32::INFINITY, f32::min);
    let (unit, per) = if least < 1.0 { ("mm", 10.0) } else if least < 100.0 { ("cm", 1.0) } else { ("m", 0.01) };
    format!("{}{unit}", sides.iter().map(|s| three(s * per)).collect::<Vec<_>>().join("x"))
}

/// A height in centimetres, to a thousandth of a millimetre at best: `2.5cm`.
pub fn length(v: f32) -> String {
    let v = (v * 1e4).round() / 1e4;
    format!("{}{}cm", if v < 0.0 { "-" } else { "" }, three(v.abs()))
}

/// How large a file is: `640 B`, `24.7 KB`, `1.23 MB`.
pub fn bytes(n: usize) -> String {
    let (unit, per) = if n < 1000 { ("B", 1.0) } else if n < 1_000_000 { ("KB", 1e3) } else { ("MB", 1e6) };
    format!("{} {unit}", three(n as f32 / per))
}

/// A whole number that one can read: `15,230`.
pub fn many(n: usize) -> String {
    if n < 1000 { n.to_string() } else { format!("{},{:03}", many(n / 1000), n % 1000) }
}

/// `a, b, c, d and 3 more`
pub fn few(all: &[String]) -> String {
    let named = all[..all.len().min(NAMED)].join(", ");
    if all.len() > NAMED { format!("{named} and {} more", all.len() - NAMED) } else { named }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_lists_stay_short() {
        assert_eq!([1.5, 4.0, -0.0, 4.958333, 12.3, 0.1 + 0.2].map(short), ["1.5", "4", "0", "4.96", "12.3", "0.3"]);
        assert_eq!([-0.3, 12.6, -8.0].map(whole), ["0", "13", "-8"]);
        assert_eq!([0, 999, 15_230, 1_000_007].map(many), ["0", "999", "15,230", "1,000,007"]);
        assert_eq!([640, 24_704, 1_234_567].map(bytes), ["640 B", "24.7 KB", "1.23 MB"]);
        assert_eq!([0.1234, 0.0665, 0.003118, 1.049].map(percent), ["12%", "6.7%", "0.31%", "105%"]);
        let names: Vec<String> = ["cup", "jug", "pan", "pot", "jar", "lid"].map(String::from).into();
        assert_eq!((few(&names[..2]).as_str(), few(&names).as_str()), ("cup, jug", "cup, jug, pan, pot and 2 more"));
    }

    /// A wall of .4 mm is not one of 0, and a part is told in the unit that a
    /// gauge has.
    #[test]
    fn sizes_keep_three_digits_that_count() {
        assert_eq!(gauged(&[12.0, 0.04, 8.0]), "120x0.4x80mm");
        assert_eq!(gauged(&[1.24, 3.45, 0.49]), "12.4x34.5x4.9mm");
        assert_eq!(gauged(&[9.6249, 12.38, 104.6]), "9.62x12.4x105cm");
        assert_eq!(gauged(&[1234.4, 250.0, 60_000.0]), "12.3x2.5x600m");
        assert_eq!(gauged(&[10.0, 0.0, 9.999]), "100x0x100mm");
        assert_eq!((gauged(&[40.0, 20.0]).as_str(), length(2.5).as_str(), length(-0.251).as_str(), length(-3e-8).as_str()), ("40x20cm", "2.5cm", "-0.251cm", "0cm"));
    }
}
