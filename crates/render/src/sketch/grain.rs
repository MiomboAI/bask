//! Pixels that rest on one look at light each.
//!
//! Where places do not speak for a surface, on thin things and at outlines, every pixel
//! asks for light itself, and one look tells little. So the light that neighbours on the
//! same surface have found counts for each of them too. Their own colour stays.

use em_base::V3;

/// What neighbours count from the first to the last, along lines and across them.
const COUNTS: [f32; 5] = [1.0, 2.0, 3.0, 2.0, 1.0];

/// Such a pixel, and what is seen there.
pub struct Grain {
    pub of: u32,
    pub item: u32,
    pub p: V3,
    pub n: V3,
    /// What it sends on of all light.
    pub albedo: V3,
}

impl Grain {
    /// Does it lie on about the same bit of surface?
    fn is_near(&self, other: &Grain) -> bool {
        let way = other.p - self.p;
        let off = way.dot(self.n);
        self.item == other.item && off * off <= way.len2() * 0.06 + 1e-6 && self.n.dot(other.n) > 0.8
    }
}

/// Even out what the pixels from number `first` on, in a picture `w` wide, have found.
pub fn even_out(grains: &[Grain], first: usize, px: &mut [V3], w: usize) {
    if first == grains.len() {
        return;
    }
    let (mut number, h) = (vec![0u32; px.len()], px.len() / w);
    let least = V3::splat(1e-3);
    let light: Vec<V3> = grains.iter().map(|g| px[g.of as usize] / g.albedo.max(least)).collect();
    for (k, g) in (1..).zip(grains) {
        number[g.of as usize] = k;
    }
    let reach = COUNTS.len() / 2;
    for g in &grains[first..] {
        let (x, y) = (g.of as usize % w, g.of as usize / w);
        let (mut sum, mut count) = (V3::ZERO, 0.0);
        for (j, down) in COUNTS.iter().enumerate().filter(|(j, _)| (reach..h + reach).contains(&(y + j))) {
            for (i, along) in COUNTS.iter().enumerate().filter(|(i, _)| (reach..w + reach).contains(&(x + i))) {
                let Some(k) = (number[(y + j - reach) * w + x + i - reach] as usize).checked_sub(1) else { continue };
                if g.is_near(&grains[k]) {
                    sum += light[k] * (down * along);
                    count += down * along;
                }
            }
        }
        px[g.of as usize] = sum * (1.0 / count) * g.albedo.max(least);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_even_out_their_light_and_keep_their_colour() {
        // A field in which every other pixel has found twice the light, one half of it red,
        // and beside it a line of another thing.
        let (w, h) = (16, 12);
        let grain = |i: usize| {
            let (x, y) = (i % w, i / w);
            let albedo = if y < 6 { V3::new(0.8, 0.1, 0.1) } else { V3::splat(0.5) };
            Grain { of: i as u32, item: (x == 15) as u32, p: V3::new(x as f32, y as f32, 0.0), n: V3::Z, albedo }
        };
        let grains: Vec<Grain> = (0..w * h).map(grain).collect();
        let mut px: Vec<V3> = grains.iter().map(|g| g.albedo * if g.item == 1 { 9.0 } else { [1.0, 2.0][(g.of as usize % w + g.of as usize / w) % 2] }).collect();
        even_out(&grains, 0, &mut px, w);
        for (x, y) in [(7, 3), (8, 3), (7, 8), (12, 6)] {
            let light = px[y * w + x] / grains[y * w + x].albedo;
            assert!((light - V3::splat(1.5)).map(f32::abs).max_comp() < 0.05, "{x} {y}: {light:?}");
        }
        let other = px[6 * w + 15] / grains[6 * w + 15].albedo;
        assert!((other - V3::splat(9.0)).map(f32::abs).max_comp() < 1e-4, "{other:?}");
    }
}
