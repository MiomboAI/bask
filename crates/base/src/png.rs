//! PNG files, without compression and without help from outside.

use std::io::{self, Write};

/// Write 8-bit RGB (`w * h * 3` bytes) as an uncompressed PNG.
pub fn write_png(out: &mut impl Write, w: usize, h: usize, rgb: &[u8]) -> io::Result<()> {
    assert_eq!(rgb.len(), w * h * 3);
    let mut png = Png::new(out, w, h)?;
    rgb.chunks_exact(w * 3).try_for_each(|row| png.row([row]))?;
    png.end()
}

/// Bytes that zlib keeps together as they are, and what it puts before them.
const BLOCK: usize = 65_535;
const HEAD: usize = 5;

/// A picture on its way into a file, row by row. No more than a block of it is held, wherever its
/// rows lie.
pub struct Png<W> {
    out: W,
    /// Bytes that are still to come, one before each row being among them.
    left: usize,
    /// The block that is being filled, with room for its head.
    block: Vec<u8>,
    /// Checksums of the file and of the picture in it.
    crc: u32,
    adler: [u32; 2],
}

impl<W: Write> Png<W> {
    pub fn new(mut out: W, w: usize, h: usize) -> io::Result<Png<W>> {
        let [size, high] = [w, h].map(|n| (n as u32).to_be_bytes());
        out.write_all(b"\x89PNG\r\n\x1a\n")?;
        chunk(&mut out, b"IHDR", &[&size[..], &high, &[8, 2, 0, 0, 0]].concat())?;
        let left = (w * 3 + 1) * h;
        // The two bytes with which zlib begins, and the four of its sum.
        let all = 2 + left + left.div_ceil(BLOCK) * HEAD + 4;
        out.write_all(&(all as u32).to_be_bytes())?;
        let mut block = Vec::with_capacity(HEAD + BLOCK);
        block.resize(HEAD, 0);
        let mut png = Png { out, left, block, crc: !0, adler: [1, 0] };
        png.put(b"IDAT\x78\x01")?;
        Ok(png)
    }

    /// The next row, in as many pieces as it lies in.
    pub fn row<'a>(&mut self, pieces: impl IntoIterator<Item = &'a [u8]>) -> io::Result<()> {
        // It is not told by its difference from another.
        self.add(&[0])?;
        pieces.into_iter().try_for_each(|p| self.add(p))
    }

    /// To be called when all rows are there.
    pub fn end(mut self) -> io::Result<()> {
        if self.block.len() > HEAD {
            self.store()?;
        }
        assert_eq!(self.left, 0, "rows are missing");
        let [a, b] = self.adler;
        self.put(&(b << 16 | a).to_be_bytes())?;
        self.out.write_all(&(!self.crc).to_be_bytes())?;
        chunk(&mut self.out, b"IEND", &[])
    }

    fn add(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            let (some, rest) = bytes.split_at(bytes.len().min(HEAD + BLOCK - self.block.len()));
            self.block.extend_from_slice(some);
            if self.block.len() == HEAD + BLOCK {
                self.store()?;
            }
            bytes = rest;
        }
        Ok(())
    }

    /// Write the block and begin another one.
    fn store(&mut self) -> io::Result<()> {
        let mut block = std::mem::take(&mut self.block);
        let n = block.len() - HEAD;
        self.left -= n;
        let ([a, b], [c, d]) = ((n as u16).to_le_bytes(), (!(n as u16)).to_le_bytes());
        block[..HEAD].copy_from_slice(&[(self.left == 0) as u8, a, b, c, d]);
        self.adler = adler(self.adler, &block[HEAD..]);
        self.put(&block)?;
        block.truncate(HEAD);
        self.block = block;
        Ok(())
    }

    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.crc = crc(self.crc, bytes);
        self.out.write_all(bytes)
    }
}

fn chunk(out: &mut impl Write, kind: &[u8; 4], data: &[u8]) -> io::Result<()> {
    out.write_all(&(data.len() as u32).to_be_bytes())?;
    out.write_all(kind)?;
    out.write_all(data)?;
    out.write_all(&(!crc(crc(!0, kind), data)).to_be_bytes())
}

/// The checksum of zlib over more bytes: their sum, and the sum of all the sums on the way there.
fn adler([mut a, mut b]: [u32; 2], bytes: &[u8]) -> [u32; 2] {
    // Of so many the sums still fit into 16 bits, and of so many blocks of them into 32.
    const N: usize = 16;
    for some in bytes.chunks(N * 347) {
        let (groups, rest) = some.split_at(some.len() / N * N);
        for group in groups.chunks_exact(N) {
            let (mut sum, mut sums) = (0u16, 0u16);
            for (i, x) in group.iter().enumerate() {
                sum += *x as u16;
                sums += (N - i) as u16 * *x as u16;
            }
            b += N as u32 * a + sums as u32;
            a += sum as u32;
        }
        for x in rest {
            a += *x as u32;
            b += a;
        }
        (a, b) = (a % 65_521, b % 65_521);
    }
    [a, b]
}

/// Bytes that go into the other checksum together.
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

fn crc(mut sum: u32, bytes: &[u8]) -> u32 {
    let (groups, rest) = bytes.split_at(bytes.len() / WIDE * WIDE);
    for group in groups.chunks_exact(WIDE) {
        let before = sum.to_le_bytes();
        sum = 0;
        for (k, x) in group.iter().enumerate() {
            let x = if k < 4 { x ^ before[k] } else { *x };
            sum ^= TABLES[WIDE - 1 - k][x as usize];
        }
    }
    rest.iter().fold(sum, |c, x| (c >> 8) ^ TABLES[0][((c ^ *x as u32) & 255) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sums as they are defined, byte by byte.
    #[test]
    fn checksums_do_not_depend_on_how_bytes_are_taken() {
        assert_eq!(!crc(!0, b"IEND"), 0xae42_6082);
        let bytes: Vec<u8> = (0..20_000u32).map(|i| if i % 7 < 5 { 255 } else { (i * i >> 3) as u8 }).collect();
        for all in [&bytes[..], &bytes[1..50], &bytes[..31], &[]] {
            let one = |c: u32, x: &u8| (0..8).fold(c ^ *x as u32, |c, _| (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg()));
            assert_eq!(crc(7, all), all.iter().fold(7, one));
            let sums = all.iter().fold([1, 0], |[a, b], x| [(a + *x as u32) % 65_521, (a + *x as u32 + b) % 65_521]);
            assert_eq!(adler([1, 0], all), sums);
        }
    }

    /// Whoever reads the file finds the rows in it, in blocks that say how long they are.
    #[test]
    fn a_file_has_all_rows_in_it() {
        let (w, h) = (151, 300);
        let rgb: Vec<u8> = (0..w * h * 3).map(|i| (i * 31 >> 4) as u8).collect();
        let (mut file, mut pieces) = (vec![], vec![]);
        write_png(&mut file, w, h, &rgb).unwrap();
        let mut png = Png::new(&mut pieces, w, h).unwrap();
        rgb.chunks(w * 3).for_each(|row| png.row(row.chunks(100)).unwrap());
        png.end().unwrap();
        assert!(file == pieces);

        let number = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((&file[1..4], &file[12..16], number(16), number(20), &file[37..41]), (&b"PNG"[..], &b"IHDR"[..], w, h, &b"IDAT"[..]));
        let end = 41 + number(33);
        assert_eq!((number(end), &file[end + 8..end + 12]), (!crc(!0, &file[37..end]) as usize, &b"IEND"[..]));
        let (mut at, mut raw, mut last) = (43, vec![], false);
        while !last {
            let n = u16::from_le_bytes([file[at + 1], file[at + 2]]);
            assert_eq!(!n, u16::from_le_bytes([file[at + 3], file[at + 4]]));
            last = file[at] == 1;
            raw.extend_from_slice(&file[at + 5..][..n as usize]);
            at += 5 + n as usize;
        }
        assert_eq!(at + 4, end);
        assert!(raw.chunks(w * 3 + 1).zip(rgb.chunks(w * 3)).all(|(a, b)| a[0] == 0 && a[1..] == *b) && raw.len() == (w * 3 + 1) * h);
    }
}
