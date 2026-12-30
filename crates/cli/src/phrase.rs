//! Turns of phrase that several commands share.

use em_lang::told;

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

/// Lengths with the three digits that count, in cm or, where all are shorter
/// than one, in mm. What is less than a ten-thousandth of that is nothing.
fn lengths(all: &[f32]) -> (Vec<String>, &'static str) {
    let (per, unit) = if all.iter().all(|v| v.abs() < 1.0) { (10.0, "mm") } else { (1.0, "cm") };
    (all.iter().map(|v| if v.abs() < 1e-5 { 0.0 } else { per * v }).map(told).collect(), unit)
}

/// Width, height and depth, or two of them: `9.62x12x0.04cm`, `6x0.4x4.05mm`.
pub fn size(sides: &[f32]) -> String {
    let (all, unit) = lengths(sides);
    all.join("x") + unit
}

/// `16 cm`, `0.4 mm`, and of a whole `15 of 30 cm`.
pub fn length(all: &[f32]) -> String {
    let (all, unit) = lengths(all);
    format!("{} {unit}", all.join(" of "))
}

/// So many digits that count, and all of those before the point.
fn counting(v: f32, digits: i32) -> String {
    let k = 10u64.pow((digits - 1 - v.max(1e-9).log10().floor() as i32).clamp(0, 9) as u32) as f64;
    format!("{}", (v as f64 * k).round() / k)
}

/// A share that is only about so much: `12%`, `6.7%`, `0.31%`.
pub fn percent(share: f64) -> String {
    format!("{}%", counting(100.0 * share as f32, 2))
}

/// How large a file is: `640 B`, `24.7 KB`, `1.23 MB`.
pub fn bytes(n: usize) -> String {
    let (unit, per) = if n < 1000 { ("B", 1.0) } else if n < 1_000_000 { ("KB", 1e3) } else { ("MB", 1e6) };
    format!("{} {unit}", counting(n as f32 / per, 3))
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

    /// A wall of .4 mm is not one of 0, and what sums leave behind is nothing.
    #[test]
    fn sizes_have_three_digits_that_count() {
        assert_eq!([[12.345, 9.806, 128.4], [6.0, 2.0, 0.04], [0.6, 0.0401, 0.4], [0.0, 0.0, 0.0]].map(|s| size(&s)), ["12.3x9.81x128cm", "6x2x0.04cm", "6x0.401x4mm", "0x0x0mm"]);
        assert_eq!([&[16.04][..], &[0.04], &[15.0, 30.02], &[0.2, 1.5], &[-0.251], &[-3e-8]].map(length), ["16 cm", "0.4 mm", "15 of 30 cm", "0.2 of 1.5 cm", "-2.51 mm", "0 mm"]);
    }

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
}
