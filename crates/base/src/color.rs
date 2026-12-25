//! Colour helpers. Linear Rec.709 primaries, D65 white.

use crate::vec::{v3, V3};

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c.max(0.0) * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// `0xRRGGBB` display colour to linear.
pub fn hex(rgb: u32) -> V3 {
    let c = |s: u32| srgb_to_linear(((rgb >> s) & 255) as f32 / 255.0);
    v3(c(16), c(8), c(0))
}

/// CIE xy chromaticity at unit luminance to linear Rec.709.
pub fn xy_to_rgb(x: f32, y: f32) -> V3 {
    let (xx, zz) = (x / y, (1.0 - x - y) / y);
    v3(
        3.240_97 * xx - 1.537_383_2 - 0.498_610_76 * zz,
        -0.969_243_65 * xx + 1.875_967_5 + 0.041_555_06 * zz,
        0.055_630_08 * xx - 0.203_976_96 + 1.056_971_5 * zz,
    )
}

/// Colour of a black body at `k` kelvin, scaled to unit luminance.
/// Planckian locus fit by Kim et al. 2002, valid 1667-25000 K; hotter and
/// cooler inputs clamp. Out-of-gamut negatives are clipped.
pub fn blackbody(k: f32) -> V3 {
    let t = k.clamp(1000.0, 25000.0);
    let i = 1000.0 / t.max(1667.0);
    let x = if t <= 4000.0 {
        ((-0.266_123_9 * i - 0.234_358_9) * i + 0.877_695_6) * i + 0.179_910
    } else {
        ((-3.025_846_9 * i + 2.107_038) * i + 0.222_634_7) * i + 0.240_390
    };
    let y = if t <= 2222.0 {
        ((-1.106_381_4 * x - 1.348_110_2) * x + 2.185_558_3) * x - 0.202_196_83
    } else if t <= 4000.0 {
        ((-0.954_947_6 * x - 1.374_185_9) * x + 2.091_37) * x - 0.167_488_67
    } else {
        ((3.081_758 * x - 5.873_386_7) * x + 3.751_13) * x - 0.370_014_83
    };
    let c = xy_to_rgb(x, y).max(V3::ZERO);
    c / c.luma().max(1e-6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blackbody_runs_warm_to_cool() {
        let (w, d, c) = (blackbody(2700.0), blackbody(6500.0), blackbody(12000.0));
        assert!(w.x > 1.5 * w.y && w.z < 0.5 * w.y, "{w:?}");
        assert!((d.x - d.z).abs() < 0.15, "{d:?}");
        assert!(c.z > c.x, "{c:?}");
    }

    #[test]
    fn srgb_round_trips() {
        for i in 0..=255 {
            let c = i as f32 / 255.0;
            assert!((linear_to_srgb(srgb_to_linear(c)) - c).abs() < 1e-5);
        }
    }
}
