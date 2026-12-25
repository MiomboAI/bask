//! Float images and a dependency-free PNG writer.

use crate::vec::V3;
use std::io::{self, Write};

/// Row-major image, top row first.
#[derive(Clone, Debug, Default)]
pub struct Image<T = V3> {
    pub w: usize,
    pub h: usize,
    pub px: Vec<T>,
}

impl<T: Copy + Default> Image<T> {
    pub fn new(w: usize, h: usize) -> Self {
        Image { w, h, px: vec![T::default(); w * h] }
    }
    #[inline(always)]
    pub fn at(&self, x: usize, y: usize) -> T {
        self.px[y * self.w + x]
    }
    /// Read with coordinates clamped to the border.
    #[inline(always)]
    pub fn at_clamped(&self, x: i32, y: i32) -> T {
        self.at(x.clamp(0, self.w as i32 - 1) as usize, y.clamp(0, self.h as i32 - 1) as usize)
    }
}

impl Image<V3> {
    /// Bilinear lookup at pixel coordinates (pixel centres at +0.5).
    pub fn bilinear(&self, x: f32, y: f32) -> V3 {
        let (x, y) = (x - 0.5, y - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (i, j) = (x0 as i32, y0 as i32);
        let a = self.at_clamped(i, j).mix(self.at_clamped(i + 1, j), fx);
        let b = self.at_clamped(i, j + 1).mix(self.at_clamped(i + 1, j + 1), fx);
        a.mix(b, fy)
    }
}

/// Write 8-bit RGB (`w * h * 3` bytes) as an uncompressed PNG.
pub fn write_png(out: &mut impl Write, w: usize, h: usize, rgb: &[u8]) -> io::Result<()> {
    assert_eq!(rgb.len(), w * h * 3);
    let mut hdr = Vec::new();
    hdr.extend_from_slice(&(w as u32).to_be_bytes());
    hdr.extend_from_slice(&(h as u32).to_be_bytes());
    hdr.extend_from_slice(&[8, 2, 0, 0, 0]);

    let mut raw = Vec::with_capacity((w * 3 + 1) * h);
    for row in rgb.chunks_exact(w * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    out.write_all(b"\x89PNG\r\n\x1a\n")?;
    chunk(out, b"IHDR", &hdr)?;
    chunk(out, b"IDAT", &zlib_stored(&raw))?;
    chunk(out, b"IEND", &[])
}

fn chunk(out: &mut impl Write, kind: &[u8; 4], data: &[u8]) -> io::Result<()> {
    out.write_all(&(data.len() as u32).to_be_bytes())?;
    out.write_all(kind)?;
    out.write_all(data)?;
    out.write_all(&crc32(&[kind, data]).to_be_bytes())
}

/// A zlib stream made of stored blocks.
fn zlib_stored(raw: &[u8]) -> Vec<u8> {
    let mut z = Vec::with_capacity(raw.len() + raw.len() / 65535 * 5 + 16);
    z.extend_from_slice(&[0x78, 0x01]);
    let mut blocks = raw.chunks(65535).peekable();
    while let Some(b) = blocks.next() {
        z.push(blocks.peek().is_none() as u8);
        z.extend_from_slice(&(b.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(b.len() as u16)).to_le_bytes());
        z.extend_from_slice(b);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for block in raw.chunks(5552) {
        for &x in block {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    z
}

fn crc32(parts: &[&[u8]]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg());
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    !parts.iter().flat_map(|s| s.iter()).fold(!0u32, |c, &b| (c >> 8) ^ TABLE[((c ^ b as u32) & 255) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_the_png_end_chunk() {
        assert_eq!(crc32(&[b"IEND"]), 0xae42_6082);
    }
}
