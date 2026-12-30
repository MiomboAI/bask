//! PNG files, packed, without help from outside.

use crate::deflate::{Packer, BEYOND};
use crate::simd::{Bx32, Ix8};
use std::io::{self, Write};

/// Write 8-bit RGB (`w * h * 3` bytes) as a PNG.
pub fn write_png(out: &mut impl Write, w: usize, h: usize, rgb: &[u8]) -> io::Result<()> {
    assert_eq!(rgb.len(), w * h * 3);
    let mut png = Png::new(out, w, h)?;
    rgb.chunks_exact(w * 3).try_for_each(|row| png.row([row]))?;
    png.end()
}

/// So many bytes are packed together, with codes that suit them.
const BLOCK: usize = 64 << 10;
/// Ways to tell a row: by its difference from the bytes to the left, from those above, from the middle of both or from the
/// one of them that is most like them all. The number of each is one less than what stands in the file for it.
const WAYS: usize = 4;

/// A picture on its way into a file, row by row. No more than a block of it is held.
pub struct Png<W> {
    out: W,
    rows: Rows,
    /// Rows still to come.
    left: usize,
}

impl<W: Write> Png<W> {
    /// One of red, green and blue.
    pub fn new(out: W, w: usize, h: usize) -> io::Result<Png<W>> {
        Png::of(out, w, h, 3, 2)
    }

    /// One of red, green, blue and how much each pixel covers what is behind the picture.
    pub fn clear(out: W, w: usize, h: usize) -> io::Result<Png<W>> {
        Png::of(out, w, h, 4, 6)
    }

    fn of(mut out: W, w: usize, h: usize, deep: usize, kind: u8) -> io::Result<Png<W>> {
        let [size, high] = [w, h].map(|n| (n as u32).to_be_bytes());
        out.write_all(b"\x89PNG\r\n\x1a\n")?;
        out.write_all(&chunk(b"IHDR", &[&size[..], &high, &[8, kind, 0, 0, 0]].concat()))?;
        Ok(Png { out, rows: Rows::new(w * deep, deep), left: h })
    }

    /// The next row, in as many pieces as it lies in.
    pub fn row<'a>(&mut self, pieces: impl IntoIterator<Item = &'a [u8]>) -> io::Result<()> {
        let to = self.rows.next();
        let mut at = 0;
        for p in pieces {
            to[at..at + p.len()].copy_from_slice(p);
            at += p.len();
        }
        assert_eq!(at, to.len(), "a row has another length");
        self.left -= 1;
        self.rows.tell();
        if self.rows.block.len() >= BLOCK || self.left == 0 { self.out.write_all(&self.rows.packed(self.left == 0)) } else { Ok(()) }
    }

    /// To be called when all rows are there.
    pub fn end(mut self) -> io::Result<()> {
        assert_eq!(self.left, 0, "rows are missing");
        self.out.write_all(&chunk(b"IEND", &[]))
    }
}

/// The rows of a picture on their way to a block of packed bytes.
struct Rows {
    /// Bytes of a pixel.
    deep: usize,
    /// The row at hand and the one above it, each behind a pixel of nothing and with room to read on.
    now: Vec<u8>,
    above: Vec<u8>,
    /// The row at hand told in every way.
    ways: [Vec<u8>; WAYS],
    block: Vec<u8>,
    packer: Packer,
}

impl Rows {
    /// Rows of `n` bytes.
    fn new(n: usize, deep: usize) -> Rows {
        let row = vec![0; deep + n + BEYOND];
        let ways = std::array::from_fn(|_| vec![0; n + BEYOND]);
        Rows { deep, now: row.clone(), above: row, ways, block: Vec::with_capacity(BLOCK + n + 1 + BEYOND), packer: Packer::default() }
    }

    /// Room for the next row.
    fn next(&mut self) -> &mut [u8] {
        std::mem::swap(&mut self.now, &mut self.above);
        let end = self.now.len() - BEYOND;
        &mut self.now[self.deep..end]
    }

    /// Add the row at hand to the block, told in the way that leaves the smallest numbers.
    fn tell(&mut self) {
        let n = self.now.len() - self.deep - BEYOND;
        let mut sums = [Ix8::splat(0); WAYS];
        for at in (0..n).step_by(32) {
            let [now, left] = [at + self.deep, at].map(|k| Bx32::load(&self.now[k..]));
            let [above, corner] = [at + self.deep, at].map(|k| Bx32::load(&self.above[k..]));
            // On an even ground there is nothing to be told, whichever way.
            if now.eq(left).and(now.eq(above)).bits() == u32::MAX {
                self.ways.iter_mut().for_each(|way| Bx32::splat(0).store(&mut way[at..]));
                continue;
            }
            let told = [left, above, left.middle(above), nearest(left, above, corner)].map(|like| now.less(like));
            // What lies beyond the end of the row does not count.
            let counts = if n - at < 32 { &INSIDE[32 - (n - at)..] } else { &INSIDE[..] };
            let counts = Bx32::load(counts);
            for ((told, way), sum) in told.into_iter().zip(&mut self.ways).zip(&mut sums) {
                told.store(&mut way[at..]);
                *sum += told.size().and(counts).sums();
            }
        }
        let sums = sums.map(|s| s.to_array().iter().sum::<i32>());
        let way = (0..WAYS).min_by_key(|k| sums[*k]).expect("there are four");
        self.block.push(way as u8 + 1);
        self.block.extend_from_slice(&self.ways[way][..n]);
    }

    /// The part of the file that has the block in it.
    fn packed(&mut self, last: bool) -> Vec<u8> {
        let n = self.block.len();
        self.block.resize(n + BEYOND, 0);
        self.packer.pack(&self.block, n, last);
        self.block.clear();
        let part = chunk(b"IDAT", &self.packer.out);
        self.packer.out.clear();
        part
    }
}

/// Bytes that count, and as many that do not.
const INSIDE: [u8; 64] = {
    let mut all = [0; 64];
    let mut k = 0;
    while k < 32 {
        all[k] = 255;
        k += 1;
    }
    all
};

/// Of three neighbours the one that is nearest to `left + above - corner`: the first of them if there are several.
#[inline(always)]
fn nearest(left: Bx32, above: Bx32, corner: Bx32) -> Bx32 {
    let (to_left, to_above) = (above.apart(corner), left.apart(corner));
    // To the corner it is the sum of both ways if they go the same way, more than either, and otherwise what one has more.
    let same = corner.le(left).eq(corner.le(above));
    let to_corner = same.or(to_left.apart(to_above));
    let first = to_left.le(to_above).and(to_left.le(to_corner));
    first.select(left, to_above.le(to_corner).select(above, corner))
}

/// A part of the file.
fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut all = Vec::with_capacity(data.len() + 12);
    all.extend((data.len() as u32).to_be_bytes());
    all.extend(kind);
    all.extend(data);
    let sum = crc(&all[4..]);
    all.extend(sum.to_be_bytes());
    all
}

/// Bytes that go into the checksum together.
const WIDE: usize = 16;
/// What a byte does to it, by the number of those that follow it.
const TABLES: [[u32; 256]; WIDE] = {
    let mut t = [[0u32; 256]; WIDE];
    let mut i = 0;
    while i < 256 * WIDE {
        let (k, byte) = (i / 256, i % 256);
        if k == 0 {
            let (mut c, mut bit) = (byte as u32, 0);
            while bit < 8 {
                c = (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg());
                bit += 1;
            }
            t[0][byte] = c;
        } else {
            let c = t[k - 1][byte];
            t[k][byte] = (c >> 8) ^ t[0][(c & 255) as usize];
        }
        i += 1;
    }
    t
};

/// The checksum of PNG files.
fn crc(bytes: &[u8]) -> u32 {
    let (groups, rest) = bytes.split_at(bytes.len() / WIDE * WIDE);
    let mut sum = !0u32;
    for group in groups.chunks_exact(WIDE) {
        let before = sum.to_le_bytes();
        sum = 0;
        for (k, x) in group.iter().enumerate() {
            let x = if k < 4 { x ^ before[k] } else { *x };
            sum ^= TABLES[WIDE - 1 - k][x as usize];
        }
    }
    !rest.iter().fold(sum, |c, x| (c >> 8) ^ TABLES[0][((c ^ *x as u32) & 255) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deflate::tests::unpacked;

    #[test]
    fn the_checksum_does_not_depend_on_how_bytes_are_taken() {
        assert_eq!(crc(b"IEND"), 0xae42_6082);
        let bytes: Vec<u8> = (0..999u32).map(|i| (i * i >> 3) as u8).collect();
        for all in [&bytes[..], &bytes[1..50], &bytes[..31], &[]] {
            let one = |c: u32, x: &u8| (0..8).fold(c ^ *x as u32, |c, _| (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg()));
            assert_eq!(crc(all), !all.iter().fold(!0, one));
        }
    }

    /// The bytes of a picture in a file, worked out from the rows above as its rules have it, and its head.
    fn read(file: &[u8]) -> ([u32; 2], [u8; 5], Vec<u8>) {
        assert_eq!(file[..8], *b"\x89PNG\r\n\x1a\n");
        let number = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap());
        let (mut at, mut stream) = (33, vec![]);
        loop {
            let end = at + 8 + number(at) as usize;
            assert_eq!(number(end), crc(&file[at + 4..end]));
            match &file[at + 4..at + 8] {
                b"IDAT" => stream.extend_from_slice(&file[at + 8..end]),
                _ => break assert_eq!((&file[at + 4..at + 8], file.len()), (&b"IEND"[..], end + 4)),
            }
            at = end + 4;
        }
        let head: [u8; 5] = file[24..29].try_into().unwrap();
        let deep = if head[1] == 6 { 4 } else { 3 };
        let wide = number(16) as usize * deep;
        let mut all: Vec<u8> = vec![];
        for row in unpacked(&stream).chunks(wide + 1) {
            let begin = all.len();
            for (i, x) in row[1..].iter().enumerate() {
                let had = |back: usize, inside: bool| if inside && all.len() >= back { all[all.len() - back] as i32 } else { 0 };
                let (left, above, corner) = (had(deep, i >= deep), had(wide, begin > 0), had(wide + deep, i >= deep && begin > 0));
                let sum = left + above - corner;
                let like = match row[0] {
                    1 => left,
                    2 => above,
                    3 => (left + above) / 2,
                    4 => [left, above, corner].into_iter().min_by_key(|v| (sum - v).abs()).unwrap(),
                    way => panic!("row told in way {way}"),
                };
                all.push(x.wrapping_add(like as u8));
            }
        }
        ([number(16), number(20)], head, all)
    }

    /// Whoever reads the file finds the picture in it, be it plain or full of noise.
    #[test]
    fn a_file_has_the_whole_picture_in_it() {
        let (w, h) = (151, 300);
        let noisy = |i: usize| (i.wrapping_mul(2_654_435_761) >> 23) as u8;
        let picture = |deep: usize, noise: usize| -> Vec<u8> {
            let value = |y: usize, i: usize| if (i / deep).abs_diff(70) + y.abs_diff(150) < 60 { 200 } else { (noisy(y * w * deep + i) % noise as u8).wrapping_add((y / 3) as u8) };
            (0..h).flat_map(|y| (0..w * deep).map(move |i| value(y, i))).collect()
        };
        for noise in [1, 9, 255] {
            let rgb = picture(3, noise);
            let (mut file, mut pieces) = (vec![], vec![]);
            write_png(&mut file, w, h, &rgb).unwrap();
            let mut png = Png::new(&mut pieces, w, h).unwrap();
            rgb.chunks(w * 3).for_each(|row| png.row(row.chunks(100)).unwrap());
            png.end().unwrap();
            assert!(file == pieces, "rows may lie in pieces");
            let (size, head, all) = read(&file);
            assert_eq!((size, head), ([w as u32, h as u32], [8, 2, 0, 0, 0]));
            assert!(all == rgb, "noise {noise}");
            assert!(file.len() < [rgb.len() / 40, rgb.len() / 2, rgb.len() * 21 / 20][[1, 9, 255].iter().position(|n| *n == noise).unwrap()], "noise {noise}: {}", file.len());
        }
        let rgba = picture(4, 5);
        let mut file = vec![];
        let mut png = Png::clear(&mut file, w, h).unwrap();
        rgba.chunks(w * 4).for_each(|row| png.row([row]).unwrap());
        png.end().unwrap();
        let (_, head, all) = read(&file);
        assert!(all == rgba && head == [8, 6, 0, 0, 0]);
    }
}
