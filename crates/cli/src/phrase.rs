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
        let names: Vec<String> = ["cup", "jug", "pan", "pot", "jar", "lid"].map(String::from).into();
        assert_eq!((few(&names[..2]).as_str(), few(&names).as_str()), ("cup, jug", "cup, jug, pan, pot and 2 more"));
    }
}
