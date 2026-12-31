//! Whole powers. `f32::powi` promises no exact result: a compiler that sees the
//! exponent multiplies in another order than the library does, so that two
//! builds of the same program differ in the last bit, and with it a sky, the
//! frames under it and the names of their true pictures.

/// `x` to the power of `n`, the same bits in every build.
pub fn power(x: f32, n: i32) -> f32 {
    let (mut all, mut square, mut left) = (1.0f32, x, n.unsigned_abs());
    while left > 0 {
        if left & 1 == 1 {
            all *= square;
        }
        square *= square;
        left >>= 1;
    }
    if n < 0 { 1.0 / all } else { all }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn powers_are_products() {
        assert_eq!([0, 1, 2, 3, -1, -2].map(|n| power(2.0, n)), [1.0, 2.0, 4.0, 8.0, 0.5, 0.25]);
        assert_eq!(power(0.0, 0), 1.0);
        for x in [0.63f32, 0.8, 0.97, 1.36] {
            assert_eq!(power(x, 5).to_bits(), (x * ((x * x) * (x * x))).to_bits(), "{x}");
            for n in -12..=24 {
                let exact = (x as f64).powi(n);
                assert!((power(x, n) as f64 / exact - 1.0).abs() < 2e-6, "{x} to the {n}");
            }
        }
    }

    /// What makes frames or sound takes its whole powers from here, unless the
    /// exponent is written down as a number.
    #[test]
    fn nobody_else_raises_to_a_power_that_varies() {
        fn look(dir: &Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    look(&path, found);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    let code = text.split("#[cfg(test)]").next().unwrap();
                    for (k, line) in code.lines().enumerate() {
                        let varies = |rest: &str| !rest.split(')').next().unwrap().trim_start_matches('-').chars().all(|c| c.is_ascii_digit());
                        if line.split(".powi(").skip(1).any(varies) {
                            found.push(format!("{}:{}", path.display(), k + 1));
                        }
                    }
                }
            }
        }
        let mut found = Vec::new();
        for part in ["base", "field", "geo", "sim", "type", "scene", "shade", "render", "post", "sound", "lang", "body", "solid", "files", "paint", "cli"] {
            look(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(part).join("src"), &mut found);
        }
        found.retain(|f| !f.contains("base/src/power.rs"));
        assert!(found.is_empty(), "`em_base::power` instead of `powi`: {found:?}");
    }
}
