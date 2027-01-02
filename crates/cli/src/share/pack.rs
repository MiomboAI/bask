//! Lossless packed frames for moving pieces between machines and keeping them in `.parts/`.
//!
//! Each pixel is turned into green and differences from green (reversible), predicted from its
//! neighbours by the JPEG-LS median edge detector, and written with adaptive Golomb-Rice codes
//! and JPEG-LS run-mode coding when all three neighbours agree. Both 8-bit (`rgb24`) and 16-bit
//! (`rgb48le`) frames round-trip bit for bit.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

const MAGIC: &[u8; 4] = b"EMF1";
const HEADER_LEN: usize = 20;
const MAX_PREFIX: usize = 16 << 10;
const ESC: u32 = 15;
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub w: usize,
    pub h: usize,
    pub deep: bool,
    pub count: usize,
}

impl Header {
    pub fn bytes_per_frame(&self) -> usize {
        self.w * self.h * if self.deep { 6 } else { 3 }
    }

    fn encode(&self) -> [u8; HEADER_LEN] {
        let mut buf = [0u8; HEADER_LEN];
        buf[..4].copy_from_slice(MAGIC);
        buf[4] = if self.deep { 2 } else { 1 };
        buf[8..12].copy_from_slice(&(self.w as u32).to_le_bytes());
        buf[12..16].copy_from_slice(&(self.h as u32).to_le_bytes());
        buf[16..20].copy_from_slice(&(self.count as u32).to_le_bytes());
        buf
    }

    fn decode(buf: &[u8; HEADER_LEN]) -> Result<Header, String> {
        if &buf[..4] != MAGIC {
            return Err("not a packed frame piece".into());
        }
        let deep = match buf[4] {
            1 => false,
            2 => true,
            d => return Err(format!("unknown pixel depth {d}")),
        };
        if buf[5] != 0 || buf[6] != 0 || buf[7] != 0 {
            return Err("unknown packed frame flags".into());
        }
        let u = |at: usize| u32::from_le_bytes(buf[at..at + 4].try_into().unwrap()) as usize;
        let (w, h, count) = (u(8), u(12), u(16));
        if w == 0 || h == 0 || w > 16_384 || h > 16_384 {
            return Err(format!("invalid frame size {w}x{h}"));
        }
        Ok(Header { w, h, deep, count })
    }
}

/// Running FNV-1a checksum over all bytes of a piece file up to the trailer.
pub struct Hasher(u64);

impl Default for Hasher {
    fn default() -> Hasher {
        Hasher(FNV_OFFSET)
    }
}

impl Hasher {
    pub fn update(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        for &b in bytes {
            h = (h ^ b as u64).wrapping_mul(FNV_PRIME);
        }
        self.0 = h;
    }
    pub fn finish(&self) -> u64 {
        self.0
    }
}

/// Writes packed frames one by one to a stream, ending with an integrity checksum.
pub struct Writer<W: Write> {
    out: W,
    header: Header,
    written: usize,
    hash: Hasher,
    scratch: Vec<u8>,
}

impl<W: Write> Writer<W> {
    pub fn new(mut out: W, header: Header) -> Result<Writer<W>, String> {
        let raw = header.encode();
        out.write_all(&raw).map_err(|e| e.to_string())?;
        let mut hash = Hasher::default();
        hash.update(&raw);
        Ok(Writer { out, header, written: 0, hash, scratch: Vec::with_capacity(header.bytes_per_frame() / 2) })
    }

    pub fn push(&mut self, raw_frame: &[u8]) -> Result<(), String> {
        if self.written >= self.header.count {
            return Err("more frames than header promised".into());
        }
        self.scratch.clear();
        pack_frame(raw_frame, self.header.w, self.header.h, self.header.deep, &mut self.scratch)?;
        let len = (self.scratch.len() as u32).to_le_bytes();
        self.out.write_all(&len).map_err(|e| e.to_string())?;
        self.out.write_all(&self.scratch).map_err(|e| e.to_string())?;
        self.hash.update(&len);
        self.hash.update(&self.scratch);
        self.written += 1;
        Ok(())
    }

    pub fn finish(mut self) -> Result<W, String> {
        if self.written != self.header.count {
            return Err(format!("wrote {} of {} frames", self.written, self.header.count));
        }
        let sum = self.hash.finish().to_le_bytes();
        self.out.write_all(&sum).map_err(|e| e.to_string())?;
        self.out.flush().map_err(|e| e.to_string())?;
        Ok(self.out)
    }
}

pub fn create_file(path: &Path, header: Header) -> Result<Writer<BufWriter<File>>, String> {
    let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Writer::new(BufWriter::new(file), header)
}

/// Copy a packed piece stream from `src` to `dst`, skipping up to `MAX_PREFIX` bytes of login
/// greeting or banner printed before the 8-byte piece header signature (`EMF1` + depth + zeros).
pub fn copy_from_magic(src: &mut impl Read, dst: &mut impl Write) -> Result<(), String> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let mut scanned = 0usize;
    loop {
        if let Some(pos) = find_header(&buf, scanned) {
            dst.write_all(&buf[pos..]).map_err(|e| e.to_string())?;
            std::io::copy(src, dst).map_err(|e| e.to_string())?;
            dst.flush().map_err(|e| e.to_string())?;
            return Ok(());
        }
        scanned = buf.len().saturating_sub(7);
        if buf.len() >= MAX_PREFIX + 8 {
            return Err(unexpected_prefix(&buf));
        }
        let n = src.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err(if buf.is_empty() { "remote sent no frame data".into() } else { unexpected_prefix(&buf) });
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

fn find_header(buf: &[u8], from: usize) -> Option<usize> {
    if buf.len() < 8 {
        return None;
    }
    (from..=buf.len() - 8).find(|&i| {
        &buf[i..i + 4] == MAGIC && matches!(buf[i + 4], 1 | 2) && buf[i + 5] == 0 && buf[i + 6] == 0 && buf[i + 7] == 0
    })
}

fn unexpected_prefix(buf: &[u8]) -> String {
    let text = String::from_utf8_lossy(&buf[..buf.len().min(200)]);
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    let preview: String = line.chars().take(80).collect();
    if preview.is_empty() {
        "unexpected bytes on ssh stdout before frame data".into()
    } else {
        format!("unexpected ssh stdout before frame data ({preview:?}); silence login greetings for non-interactive shells")
    }
}

/// Checks that a packed piece file is complete, matches `expected`, and has an intact checksum.
pub fn verify_file(path: &Path, expected: Header) -> Result<(), String> {
    let mut reader = BufReader::new(File::open(path).map_err(|e| format!("{}: {e}", path.display()))?);
    let mut hash = read_header(&mut reader, expected)?;
    let mut buf = vec![];
    for _ in 0..expected.count {
        read_chunk(&mut reader, &mut hash, expected.bytes_per_frame() * 2 + 1024, &mut buf)?;
    }
    verify_trailer(&mut reader, &hash, true)
}

/// Streams decoded raw frames out of a piece file, verifying the checksum at the end.
pub fn stream_file(path: &Path, expected: Header, mut each: impl FnMut(&[u8]) -> Result<(), String>) -> Result<(), String> {
    let mut reader = BufReader::new(File::open(path).map_err(|e| format!("{}: {e}", path.display()))?);
    let mut hash = read_header(&mut reader, expected)?;
    let mut packed = vec![];
    let mut raw = vec![0u8; expected.bytes_per_frame()];
    for _ in 0..expected.count {
        read_chunk(&mut reader, &mut hash, expected.bytes_per_frame() * 2 + 1024, &mut packed)?;
        unpack_frame(&packed, expected.w, expected.h, expected.deep, &mut raw)?;
        each(&raw)?;
    }
    verify_trailer(&mut reader, &hash, true)
}

fn read_header(reader: &mut impl Read, expected: Header) -> Result<Hasher, String> {
    let mut hdr = [0u8; HEADER_LEN];
    reader.read_exact(&mut hdr).map_err(|_| "piece file truncated in header".to_string())?;
    let got = Header::decode(&hdr)?;
    if got != expected {
        return Err(format!("piece header mismatch: expected {expected:?}, got {got:?}"));
    }
    let mut hash = Hasher::default();
    hash.update(&hdr);
    Ok(hash)
}

fn read_chunk(reader: &mut impl Read, hash: &mut Hasher, limit: usize, buf: &mut Vec<u8>) -> Result<(), String> {
    let mut len_bytes = [0u8; 4];
    reader.read_exact(&mut len_bytes).map_err(|_| "piece file truncated before frame".to_string())?;
    hash.update(&len_bytes);
    let len = u32::from_le_bytes(len_bytes) as usize;
    if len > limit {
        return Err("frame payload implausibly large".into());
    }
    buf.resize(len, 0);
    reader.read_exact(buf).map_err(|_| "piece file truncated inside frame".to_string())?;
    hash.update(buf);
    Ok(())
}

fn verify_trailer(reader: &mut impl Read, hash: &Hasher, reject_extra: bool) -> Result<(), String> {
    let mut trailer = [0u8; 8];
    reader.read_exact(&mut trailer).map_err(|_| "piece file missing checksum".to_string())?;
    if reject_extra {
        let mut extra = [0u8; 1];
        if reader.read(&mut extra).map_err(|e| e.to_string())? != 0 {
            return Err("piece file has trailing bytes".into());
        }
    }
    if u64::from_le_bytes(trailer) != hash.finish() {
        return Err("piece checksum mismatch".into());
    }
    Ok(())
}

/// Pack one raw frame (`rgb24` or `rgb48le`) into `out`.
pub fn pack_frame(raw: &[u8], w: usize, h: usize, deep: bool, out: &mut Vec<u8>) -> Result<(), String> {
    let want = w * h * if deep { 6 } else { 3 };
    if raw.len() != want {
        return Err(format!("raw frame has {} bytes, expected {want}", raw.len()));
    }
    let mut bits = BitWriter::new(out);
    let (raw_bits, max_k, init_acc) = if deep { (16, 15, 512) } else { (8, 7, 16) };
    let mut above = vec![[0i32; 3]; w];
    let mut cur = vec![[0i32; 3]; w];
    let mut acc = [init_acc; 3];
    for y in 0..h {
        load_row(raw, y, w, deep, &mut cur);
        let mut x = 0;
        while x < w {
            if flat_context(&cur, &above, x) {
                let start = x;
                while x < w && cur[x] == predict(&cur, &above, x) {
                    x += 1;
                }
                let run = (x - start) as u32;
                if run > 0 {
                    bits.put(1, 1);
                    bits.put_run(run);
                    if x == w {
                        break;
                    }
                } else {
                    bits.put(0, 1);
                }
            }
            let pred = predict(&cur, &above, x);
            for c in 0..3 {
                let z = err_to_zigzag(cur[x][c], pred[c], deep);
                bits.put_rice(z, rice_k(acc[c], max_k), raw_bits);
                acc[c] = update_acc(acc[c], z);
            }
            x += 1;
        }
        std::mem::swap(&mut above, &mut cur);
    }
    bits.finish();
    Ok(())
}

/// Unpack one frame into `raw` (which must have the exact target length).
pub fn unpack_frame(packed: &[u8], w: usize, h: usize, deep: bool, raw: &mut [u8]) -> Result<(), String> {
    let want = w * h * if deep { 6 } else { 3 };
    if raw.len() != want {
        return Err(format!("output buffer has {} bytes, expected {want}", raw.len()));
    }
    let mut bits = BitReader::new(packed);
    let (raw_bits, max_k, init_acc) = if deep { (16, 15, 512) } else { (8, 7, 16) };
    let mut above = vec![[0i32; 3]; w];
    let mut cur = vec![[0i32; 3]; w];
    let mut acc = [init_acc; 3];
    for y in 0..h {
        let mut x = 0;
        while x < w {
            if flat_context(&cur, &above, x) && bits.get(1)? == 1 {
                let run = bits.get_run()? as usize;
                if run == 0 || x + run > w {
                    return Err("corrupt zero run in frame".into());
                }
                for _ in 0..run {
                    cur[x] = predict(&cur, &above, x);
                    x += 1;
                }
                if x == w {
                    break;
                }
            }
            let pred = predict(&cur, &above, x);
            for c in 0..3 {
                let z = bits.get_rice(rice_k(acc[c], max_k), raw_bits)?;
                cur[x][c] = apply_zigzag(pred[c], z, c == 0, deep);
                acc[c] = update_acc(acc[c], z);
            }
            x += 1;
        }
        store_row(&cur, y, w, deep, raw);
        std::mem::swap(&mut above, &mut cur);
    }
    Ok(())
}

fn load_row(raw: &[u8], y: usize, w: usize, deep: bool, cur: &mut [[i32; 3]]) {
    if deep {
        let row = &raw[y * w * 6..(y + 1) * w * 6];
        for (x, p) in cur.iter_mut().enumerate() {
            let r = u16::from_le_bytes([row[x * 6], row[x * 6 + 1]]);
            let g = u16::from_le_bytes([row[x * 6 + 2], row[x * 6 + 3]]);
            let b = u16::from_le_bytes([row[x * 6 + 4], row[x * 6 + 5]]);
            *p = [g as i32, r.wrapping_sub(g) as i16 as i32, b.wrapping_sub(g) as i16 as i32];
        }
    } else {
        let row = &raw[y * w * 3..(y + 1) * w * 3];
        for (x, p) in cur.iter_mut().enumerate() {
            let (r, g, b) = (row[x * 3], row[x * 3 + 1], row[x * 3 + 2]);
            *p = [g as i32, r.wrapping_sub(g) as i8 as i32, b.wrapping_sub(g) as i8 as i32];
        }
    }
}

fn store_row(cur: &[[i32; 3]], y: usize, w: usize, deep: bool, raw: &mut [u8]) {
    if deep {
        let row = &mut raw[y * w * 6..(y + 1) * w * 6];
        for (x, p) in cur.iter().enumerate() {
            let g = p[0] as u16;
            let r = (p[1] as u16).wrapping_add(g);
            let b = (p[2] as u16).wrapping_add(g);
            row[x * 6..x * 6 + 2].copy_from_slice(&r.to_le_bytes());
            row[x * 6 + 2..x * 6 + 4].copy_from_slice(&g.to_le_bytes());
            row[x * 6 + 4..x * 6 + 6].copy_from_slice(&b.to_le_bytes());
        }
    } else {
        let row = &mut raw[y * w * 3..(y + 1) * w * 3];
        for (x, p) in cur.iter().enumerate() {
            let g = p[0] as u8;
            row[x * 3] = (p[1] as u8).wrapping_add(g);
            row[x * 3 + 1] = g;
            row[x * 3 + 2] = (p[2] as u8).wrapping_add(g);
        }
    }
}

#[inline(always)]
fn err_to_zigzag(val: i32, pred: i32, deep: bool) -> u32 {
    if deep {
        let e = (val as u16).wrapping_sub(pred as u16) as i16;
        (((e << 1) ^ (e >> 15)) as u16) as u32
    } else {
        let e = (val as u8).wrapping_sub(pred as u8) as i8;
        (((e << 1) ^ (e >> 7)) as u8) as u32
    }
}

#[inline(always)]
fn apply_zigzag(pred: i32, z: u32, unsigned: bool, deep: bool) -> i32 {
    if deep {
        let e = ((z >> 1) as i16) ^ -((z & 1) as i16);
        let v = (pred as u16).wrapping_add(e as u16);
        if unsigned { v as i32 } else { v as i16 as i32 }
    } else {
        let e = ((z >> 1) as i8) ^ -((z & 1) as i8);
        let v = (pred as u8).wrapping_add(e as u8);
        if unsigned { v as i32 } else { v as i8 as i32 }
    }
}

#[inline(always)]
fn flat_context(cur: &[[i32; 3]], above: &[[i32; 3]], x: usize) -> bool {
    let a = if x > 0 { cur[x - 1] } else { [0; 3] };
    let b = above[x];
    let c = if x > 0 { above[x - 1] } else { [0; 3] };
    a == b && b == c
}

#[inline(always)]
fn predict(cur: &[[i32; 3]], above: &[[i32; 3]], x: usize) -> [i32; 3] {
    let a = if x > 0 { cur[x - 1] } else { [0; 3] };
    let b = above[x];
    let c = if x > 0 { above[x - 1] } else { [0; 3] };
    [med(a[0], b[0], c[0]), med(a[1], b[1], c[1]), med(a[2], b[2], c[2])]
}

#[inline(always)]
fn med(a: i32, b: i32, c: i32) -> i32 {
    let (lo, hi) = (a.min(b), a.max(b));
    if c >= hi { lo } else if c <= lo { hi } else { a + b - c }
}

#[inline(always)]
fn rice_k(acc: u32, max_k: u32) -> u32 {
    let est = (acc * 11) >> 7;
    if est == 0 { 0 } else { est.ilog2().min(max_k) }
}

#[inline(always)]
fn update_acc(acc: u32, z: u32) -> u32 {
    acc - (acc >> 3) + z
}

struct BitWriter<'a> {
    out: &'a mut Vec<u8>,
    buf: u64,
    bits: u32,
}

impl<'a> BitWriter<'a> {
    fn new(out: &'a mut Vec<u8>) -> BitWriter<'a> {
        BitWriter { out, buf: 0, bits: 0 }
    }

    #[inline(always)]
    fn put(&mut self, val: u32, n: u32) {
        self.buf |= (val as u64) << self.bits;
        self.bits += n;
        if self.bits >= 32 {
            self.out.extend_from_slice(&(self.buf as u32).to_le_bytes());
            self.buf >>= 32;
            self.bits -= 32;
        }
    }

    #[inline(always)]
    fn put_rice(&mut self, z: u32, k: u32, raw_bits: u32) {
        let q = z >> k;
        if q < ESC {
            let rem = if k == 0 { 0 } else { z & ((1 << k) - 1) };
            self.put((1u32 << q) | (rem << (q + 1)), q + 1 + k);
        } else {
            self.put(0, ESC);
            self.put(z, raw_bits);
        }
    }

    fn put_run(&mut self, run: u32) {
        let n = 31 - run.leading_zeros();
        self.put(1u32 << n, n + 1);
        if n > 0 {
            self.put(run & ((1u32 << n) - 1), n);
        }
    }

    fn finish(self) {
        let n = self.bits.div_ceil(8) as usize;
        if n > 0 {
            self.out.extend_from_slice(&self.buf.to_le_bytes()[..n]);
        }
    }
}

struct BitReader<'a> {
    data: &'a [u8],
    at: usize,
    buf: u64,
    bits: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> BitReader<'a> {
        BitReader { data, at: 0, buf: 0, bits: 0 }
    }

    #[inline(always)]
    fn refill(&mut self) {
        while self.bits <= 32 && self.at + 4 <= self.data.len() {
            let w = u32::from_le_bytes(self.data[self.at..self.at + 4].try_into().unwrap());
            self.buf |= (w as u64) << self.bits;
            self.bits += 32;
            self.at += 4;
        }
        while self.bits <= 56 && self.at < self.data.len() {
            self.buf |= (self.data[self.at] as u64) << self.bits;
            self.bits += 8;
            self.at += 1;
        }
    }

    #[inline(always)]
    fn get(&mut self, n: u32) -> Result<u32, String> {
        if self.bits < n {
            self.refill();
            if self.bits < n {
                return Err("packed frame truncated".into());
            }
        }
        let mask = if n == 32 { u32::MAX as u64 } else { (1u64 << n) - 1 };
        let v = (self.buf & mask) as u32;
        self.buf >>= n;
        self.bits -= n;
        Ok(v)
    }

    #[inline(always)]
    fn get_rice(&mut self, k: u32, raw_bits: u32) -> Result<u32, String> {
        if self.bits < ESC + raw_bits {
            self.refill();
        }
        let z = self.buf.trailing_zeros();
        if z < ESC {
            if self.bits < z + 1 + k {
                return Err("packed frame truncated".into());
            }
            self.buf >>= z + 1;
            self.bits -= z + 1;
            let rem = if k == 0 {
                0
            } else {
                let r = (self.buf & ((1u64 << k) - 1)) as u32;
                self.buf >>= k;
                self.bits -= k;
                r
            };
            Ok((z << k) | rem)
        } else {
            if self.bits < ESC + raw_bits {
                return Err("packed frame truncated".into());
            }
            self.buf >>= ESC;
            self.bits -= ESC;
            let raw = (self.buf & ((1u64 << raw_bits) - 1)) as u32;
            self.buf >>= raw_bits;
            self.bits -= raw_bits;
            Ok(raw)
        }
    }

    fn get_run(&mut self) -> Result<u32, String> {
        if self.bits < 32 {
            self.refill();
        }
        let n = self.buf.trailing_zeros();
        if n > 16 || self.bits < n + 1 {
            return Err("corrupt run length".into());
        }
        self.buf >>= n + 1;
        self.bits -= n + 1;
        let rem = if n == 0 { 0 } else { self.get(n)? };
        Ok((1u32 << n) | rem)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(raw: &[u8], w: usize, h: usize, deep: bool) -> usize {
        let mut packed = vec![];
        pack_frame(raw, w, h, deep, &mut packed).unwrap();
        let mut out = vec![0u8; raw.len()];
        unpack_frame(&packed, w, h, deep, &mut out).unwrap();
        assert_eq!(out, raw, "mismatch for {w}x{h} deep={deep}");
        packed.len()
    }

    #[test]
    fn eight_and_sixteen_bit_frames_round_trip_without_loss() {
        for (w, h) in [(1, 1), (17, 13), (160, 90)] {
            let flat8 = vec![42u8; w * h * 3];
            let f8 = round_trip(&flat8, w, h, false);
            assert!(f8 <= w * 2 + h * 4 + 32, "{w}x{h}: {f8}");
            let grad8: Vec<u8> = (0..h)
                .flat_map(|y| (0..w).flat_map(move |x| [((x * 3 + y) & 255) as u8, ((x * 3 + y + 7) & 255) as u8, ((x * 2 + y * 2) & 255) as u8]))
                .collect();
            let packed8 = round_trip(&grad8, w, h, false);
            if w >= 160 {
                assert!(packed8 < grad8.len() / 2, "{packed8} of {}", grad8.len());
            }
            let noisy8: Vec<u8> = (0..w * h * 3).map(|i| (i.wrapping_mul(2_654_435_761) >> 23) as u8).collect();
            round_trip(&noisy8, w, h, false);

            let flat16 = vec![0u8; w * h * 6];
            let f16 = round_trip(&flat16, w, h, true);
            assert!(f16 <= w * 2 + h * 4 + 32, "{w}x{h}: {f16}");
            let grad16: Vec<u8> = (0..h)
                .flat_map(|y| {
                    (0..w).flat_map(move |x| {
                        let g = ((x * 257 + y * 129) & 0xffff) as u16;
                        let r = g.wrapping_add(130);
                        let b = g.wrapping_sub(95);
                        [r, g, b].into_iter().flat_map(u16::to_le_bytes)
                    })
                })
                .collect();
            round_trip(&grad16, w, h, true);
            let noisy16: Vec<u8> = (0..w * h * 6).map(|i| (i.wrapping_mul(2_654_435_761) >> 21) as u8).collect();
            round_trip(&noisy16, w, h, true);
        }
    }

    #[test]
    fn piece_file_detects_corruption_and_truncation() {
        let dir = std::env::temp_dir().join(format!("em-pack-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("p.em8");
        let hdr = Header { w: 32, h: 18, deep: false, count: 3 };
        let frames: Vec<Vec<u8>> = (0..3).map(|f| (0..32 * 18 * 3).map(|i| ((i + f * 37) & 255) as u8).collect()).collect();
        let mut w = create_file(&path, hdr).unwrap();
        for f in &frames {
            w.push(f).unwrap();
        }
        w.finish().unwrap();
        verify_file(&path, hdr).unwrap();
        let mut got = vec![];
        stream_file(&path, hdr, |f| {
            got.push(f.to_vec());
            Ok(())
        })
        .unwrap();
        assert_eq!(got, frames);

        let mut bytes = std::fs::read(&path).unwrap();
        bytes[HEADER_LEN + 5] ^= 1;
        std::fs::write(&path, &bytes).unwrap();
        assert!(verify_file(&path, hdr).is_err());

        bytes.truncate(bytes.len() - 4);
        std::fs::write(&path, &bytes).unwrap();
        assert!(verify_file(&path, hdr).is_err());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn copy_from_magic_skips_login_greeting_and_flags_garbage() {
        let hdr = Header { w: 4, h: 4, deep: false, count: 1 };
        let mut piece = vec![];
        let mut w = Writer::new(&mut piece, hdr).unwrap();
        w.push(&vec![12u8; 4 * 4 * 3]).unwrap();
        w.finish().unwrap();

        // Greeting containing a decoy "EMF1" string before the real binary header.
        let mut greeted = b"Welcome to studio!\nNote: EMF1 is not a header.\n".to_vec();
        greeted.extend_from_slice(&piece);
        let mut out = vec![];
        copy_from_magic(&mut &greeted[..], &mut out).unwrap();
        assert_eq!(out, piece);

        // Plain greeting without frame data gives a clear error.
        let err = copy_from_magic(&mut &b"Hello from login shell\n"[..], &mut vec![]).unwrap_err();
        assert!(err.contains("Hello from login shell") && err.contains("silence login greetings"), "{err}");

        // Overlong prefix (> 16 KB) fails cleanly.
        let big = vec![b'x'; MAX_PREFIX + 64];
        let err = copy_from_magic(&mut &big[..], &mut vec![]).unwrap_err();
        assert!(err.contains("unexpected ssh stdout"), "{err}");
    }
}
