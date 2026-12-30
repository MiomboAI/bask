//! Packing bytes in the way of zip and PNG files: a run of one byte is told by its length, and all the others in
//! codes that are the shorter the more often they are wanted.
//!
//! What was there farther back is not looked for. That is what packing takes its time for, and the rows of a
//! picture that are told by their difference from the rows above have little of it.

use crate::simd::{Bx32, Ix8};

/// Bytes behind the end of a stretch that may be read, whatever they say.
pub const BEYOND: usize = 32;
/// Runs shorter than this are cheaper byte by byte.
const LEAST: usize = 6;
/// The longest run that has a code, and the shortest.
const LONGEST: usize = 258;
const SHORTEST: usize = 3;
/// Codes: one for every byte, one for the end and those for lengths.
const END: usize = 256;
const CODES: usize = 286;
/// The longest code. Four of them go into a word beside what is left there of others.
const DEEPEST: usize = 14;

/// A stream of packed bytes, as zlib writes it.
pub struct Packer {
    /// What is finished of it. Whoever takes it away begins with nothing again.
    pub out: Vec<u8>,
    /// Bits that do not fill a byte yet, the first one lowest.
    held: u64,
    count: u32,
    /// The sum of all bytes, and the sum of all the sums on the way there.
    sums: [u32; 2],
    runs: Vec<Run>,
}

/// So many bytes that are the same as the one before.
struct Run {
    at: usize,
    len: usize,
}

/// A code, and how many bits it has, above it.
type Code = u32;

impl Default for Packer {
    fn default() -> Packer {
        Packer { out: vec![0x78, 0x01], held: 0, count: 0, sums: [1, 0], runs: vec![] }
    }
}

impl Packer {
    /// Pack the first `n` bytes of `bytes`, which has `BEYOND` more. After the `last` stretch the stream is complete.
    pub fn pack(&mut self, bytes: &[u8], n: usize, last: bool) {
        self.sums = summed(self.sums, &bytes[..n]);
        let mut runs = std::mem::take(&mut self.runs);
        find(bytes, n, &mut runs);
        let depths = depths(&wanted(bytes, n, &runs), DEEPEST);
        self.put(last as u64 | 2 << 1, 3);
        self.legend(&depths);
        let codes = codes(&depths);
        let mut from = 0;
        for r in &runs {
            self.literals(&bytes[from..r.at], &codes);
            in_pieces(r.len, |len| {
                let (code, more, value) = told(len);
                self.code(codes[code]);
                // Behind the length stands how far back to go: always one byte, which is the only code of one bit.
                self.put(value as u64, more + 1);
                self.flush();
            });
            from = r.at + r.len;
        }
        self.literals(&bytes[from..n], &codes);
        self.code(codes[END]);
        self.flush();
        runs.clear();
        self.runs = runs;
        if last {
            self.count = self.count.next_multiple_of(8);
            self.flush();
            let [a, b] = self.sums;
            self.out.extend((b << 16 | a).to_be_bytes());
        }
    }

    #[inline(always)]
    fn put(&mut self, bits: u64, count: u32) {
        self.held |= bits << self.count;
        self.count += count;
    }

    #[inline(always)]
    fn code(&mut self, code: Code) {
        self.put((code & 0xffff) as u64, code >> 16);
    }

    /// Write down all whole bytes. Up to 56 bits may have come since the last time.
    #[inline(always)]
    fn flush(&mut self) {
        let whole = self.count / 8;
        let end = self.out.len() + whole as usize;
        self.out.extend_from_slice(&self.held.to_le_bytes());
        self.out.truncate(end);
        self.held >>= whole * 8;
        self.count -= whole * 8;
    }

    fn literals(&mut self, bytes: &[u8], codes: &[Code; CODES]) {
        let (fours, rest) = bytes.split_at(bytes.len() / 4 * 4);
        for four in fours.chunks_exact(4) {
            four.iter().for_each(|b| self.code(codes[*b as usize]));
            self.flush();
        }
        rest.iter().for_each(|b| self.code(codes[*b as usize]));
        self.flush();
    }

    /// Tell how long the codes are: from that they follow by themselves. The lengths are packed too.
    fn legend(&mut self, long: &[u8; CODES]) {
        /// The order in which the lengths of the codes for lengths are told.
        const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
        let used = long.iter().rposition(|d| *d > 0).map_or(0, |k| k + 1).max(END + 1);
        // The code for the way back comes last.
        let all: Vec<u8> = long[..used].iter().copied().chain([1]).collect();
        // A length, or that the last one or 0 is repeated, and how often.
        let mut told: Vec<(u8, u64, u32)> = vec![];
        let mut k = 0;
        while k < all.len() {
            let same = all[k..].iter().take_while(|d| **d == all[k]).count();
            let again = if k > 0 && all[k - 1] == all[k] { same } else { 0 };
            k += match (all[k], same) {
                (0, 11..) => {
                    let some = same.min(138);
                    told.push((18, some as u64 - 11, 7));
                    some
                },
                (0, 3..) => {
                    told.push((17, same as u64 - 3, 3));
                    same
                }
                _ if again > 2 => {
                    let some = again.min(6);
                    told.push((16, some as u64 - 3, 2));
                    some
                }
                (d, _) => {
                    told.push((d, 0, 0));
                    1
                }
            };
        }
        let mut wanted = [0; 19];
        told.iter().for_each(|t| wanted[t.0 as usize] += 1);
        let depths = depths(&wanted, 7);
        let codes = codes(&depths);
        let last = ORDER.iter().rposition(|k| depths[*k] > 0).map_or(4, |k| (k + 1).max(4));
        self.put((used - 257) as u64 | ((last - 4) as u64) << 10, 14);
        self.flush();
        for k in &ORDER[..last] {
            self.put(depths[*k] as u64, 3);
            self.flush();
        }
        for (code, value, more) in told {
            self.code(codes[code as usize]);
            self.put(value, more);
            self.flush();
        }
    }
}

/// How often every code is wanted.
fn wanted(bytes: &[u8], n: usize, runs: &[Run]) -> [u32; CODES] {
    // In four tallies: what has just been written to one cannot be added to again at once.
    let mut tallies = [[0u32; 256]; 4];
    let mut count = |bytes: &[u8]| {
        let (fours, rest) = bytes.split_at(bytes.len() / 4 * 4);
        for four in fours.chunks_exact(4) {
            tallies.iter_mut().zip(four).for_each(|(t, b)| t[*b as usize] += 1);
        }
        rest.iter().for_each(|b| tallies[0][*b as usize] += 1);
    };
    let mut wanted = [0; CODES];
    wanted[END] = 1;
    let mut from = 0;
    for r in runs {
        count(&bytes[from..r.at]);
        in_pieces(r.len, |len| wanted[told(len).0] += 1);
        from = r.at + r.len;
    }
    count(&bytes[from..n]);
    for (k, wanted) in wanted[..END].iter_mut().enumerate() {
        *wanted = tallies.iter().map(|t| t[k]).sum();
    }
    wanted
}

/// All runs that are worth being told.
fn find(bytes: &[u8], n: usize, runs: &mut Vec<Run>) {
    // A bit for each of 32 bytes that is as the one before.
    let same = |at: usize| Bx32::load(&bytes[at..]).eq(Bx32::load(&bytes[at - 1..])).bits();
    let mut at = 1;
    while at < n {
        let one = same(at);
        let two = one & one >> 1;
        let six = two & two >> 2 & two >> 4;
        if six == 0 {
            at += 32 - (LEAST - 1);
            continue;
        }
        at += six.trailing_zeros() as usize;
        let mut end = at;
        while end < n {
            let more = same(end).trailing_ones() as usize;
            end += more;
            if more < 32 {
                break;
            }
        }
        let end = end.min(n);
        if at + SHORTEST <= end {
            runs.push(Run { at, len: end - at });
        }
        at = end + 1;
    }
}

/// Divide a run into such as have a code.
#[inline(always)]
fn in_pieces(mut len: usize, mut each: impl FnMut(usize)) {
    while len > LONGEST {
        // What is left has to have one too.
        let some = LONGEST.min(len - SHORTEST);
        each(some);
        len -= some;
    }
    each(len);
}

/// The code for a length, and how many bits say by how much it is longer than the shortest that has this code.
#[inline(always)]
fn told(len: usize) -> (usize, u32, usize) {
    let l = len - SHORTEST;
    match l {
        0..8 => (END + 1 + l, 0, 0),
        255 => (END + 29, 0, 0),
        _ => {
            let more = l.ilog2() - 2;
            (END + 1 + 4 * more as usize + (l >> more), more, l & ((1 << more) - 1))
        }
    }
}

/// How long the code of each has to be, 0 for what is not wanted, so that all together take the least room and none is
/// longer than `most`.
fn depths<const N: usize>(wanted: &[u32; N], most: usize) -> [u8; N] {
    let mut leaves: Vec<(u32, usize)> = wanted.iter().enumerate().filter(|w| *w.1 > 0).map(|(k, w)| (*w, k)).collect();
    leaves.sort_unstable();
    let n = leaves.len();
    let mut depths = [0; N];
    if n < 2 {
        leaves.iter().for_each(|l| depths[l.1] = 1);
        return depths;
    }
    // The two that are wanted least hang together from here on, again and again. What comes of that is wanted more and more
    // often, so the least is the next leaf or the next knot.
    let (mut knots, mut above) = (Vec::with_capacity(n), vec![0; 2 * n - 1]);
    let (mut leaf, mut knot) = (0, 0);
    for k in 0..n - 1 {
        let mut sum = 0;
        for _ in 0..2 {
            let is_leaf = knot >= knots.len() || (leaf < n && leaves[leaf].0 <= knots[knot]);
            let (own, at) = if is_leaf { (leaves[leaf].0, leaf) } else { (knots[knot], n + knot) };
            if is_leaf { leaf += 1 } else { knot += 1 }
            above[at] = n + k;
            sum += own;
        }
        knots.push(sum);
    }
    let mut deep = vec![0; 2 * n - 1];
    let mut count = [0usize; 16];
    for k in (0..2 * n - 2).rev() {
        deep[k] = deep[above[k]] + 1;
        if k < n {
            count[deep[k].min(most)] += 1;
        }
    }
    // Where some were cut short, others have to make room: each code takes its share of all there are.
    let mut taken: usize = (1..=most).map(|d| count[d] << (most - d)).sum();
    while taken > 1 << most {
        let d = (1..most).rev().find(|d| count[*d] > 0).expect("not all are the longest");
        count[most] -= 1;
        count[d] -= 1;
        count[d + 1] += 2;
        taken -= 1;
    }
    let long = (1..=most).rev().flat_map(|d| std::iter::repeat_n(d as u8, count[d]));
    leaves.iter().zip(long).for_each(|(l, d)| depths[l.1] = d);
    depths
}

/// The codes that belong to such lengths, first bit lowest.
fn codes<const N: usize>(depths: &[u8; N]) -> [Code; N] {
    let mut next = [0u32; 16];
    let mut code = 0;
    for d in 1..16 {
        code = (code + depths.iter().filter(|x| **x as usize == d - 1 && d > 1).count() as u32) << 1;
        next[d] = code;
    }
    depths.map(|d| {
        let own = next[d as usize];
        next[d as usize] += 1;
        if d == 0 { 0 } else { own.reverse_bits() >> (32 - d as u32) | (d as u32) << 16 }
    })
}

/// The checksum of zlib over more bytes.
fn summed([a, b]: [u32; 2], bytes: &[u8]) -> [u32; 2] {
    const PRIME: u64 = 65_521;
    let (mut a, mut b) = (a as u64, b as u64);
    // Of so many the sums fit into every lane.
    for some in bytes.chunks(32 * 128) {
        let (blocks, rest) = some.split_at(some.len() / 32 * 32);
        let (mut sum, mut before, mut falling) = (Ix8::splat(0), Ix8::splat(0), Ix8::splat(0));
        for block in blocks.chunks_exact(32) {
            let block = Bx32::load(block);
            before += sum;
            sum += block.sums();
            falling += block.falling_sums();
        }
        let all = |v: Ix8| v.to_array().iter().map(|v| *v as u64).sum::<u64>();
        b += blocks.len() as u64 * a + 32 * all(before) + all(falling);
        a += all(sum);
        for x in rest {
            a += *x as u64;
            b += a;
        }
        (a, b) = (a % PRIME, b % PRIME);
    }
    [a as u32, b as u32]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Reads a stream bit by bit, as slowly as its definition has it.
    struct Reader<'a> {
        bytes: &'a [u8],
        at: usize,
    }

    impl Reader<'_> {
        fn bits(&mut self, n: usize) -> usize {
            let bit = |k: usize| (self.bytes[k / 8] >> (k % 8) & 1) as usize;
            let v = (0..n).map(|i| bit(self.at + i) << i).sum();
            self.at += n;
            v
        }

        /// The symbol whose code comes next, of all that have codes of each length.
        fn symbol(&mut self, long: &[Vec<usize>]) -> usize {
            let (mut code, mut first) = (0, 0);
            for own in long {
                code = code << 1 | self.bits(1);
                if code < first + own.len() {
                    return own[code - first];
                }
                first = (first + own.len()) << 1;
            }
            panic!("no such code")
        }
    }

    fn by_length(depths: &[u8]) -> Vec<Vec<usize>> {
        (1..16).map(|d| (0..depths.len()).filter(|k| depths[*k] == d).collect()).collect()
    }

    /// What a stream of zlib says, if all sums in it are right.
    pub fn unpacked(stream: &[u8]) -> Vec<u8> {
        assert_eq!((stream[0] & 15, u16::from_be_bytes([stream[0], stream[1]]) % 31), (8, 0));
        let mut r = Reader { bytes: stream, at: 16 };
        let mut all: Vec<u8> = vec![];
        loop {
            let (last, kind) = (r.bits(1), r.bits(2));
            assert_eq!(kind, 2, "no other blocks are written");
            let (codes, ways, lengths) = (257 + r.bits(5), 1 + r.bits(5), 4 + r.bits(4));
            let mut own = [0; 19];
            for k in [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15].into_iter().take(lengths) {
                own[k] = r.bits(3) as u8;
            }
            let own = by_length(&own);
            let mut depths: Vec<u8> = vec![];
            while depths.len() < codes + ways {
                let (d, n) = match r.symbol(&own) {
                    16 => (*depths.last().unwrap(), 3 + r.bits(2)),
                    17 => (0, 3 + r.bits(3)),
                    18 => (0, 11 + r.bits(7)),
                    d => (d as u8, 1),
                };
                depths.extend(std::iter::repeat_n(d, n));
            }
            assert_eq!((depths.len(), &depths[codes..]), (codes + ways, &[1][..]));
            let room: usize = depths[..codes].iter().filter(|d| **d > 0).map(|d| 1 << (15 - d)).sum();
            assert!(room == 1 << 15, "a code is missing or there is one too many");
            let long = by_length(&depths[..codes]);
            loop {
                match r.symbol(&long) {
                    256 => break,
                    b @ 0..256 => all.push(b as u8),
                    code => {
                        let k = code - 257;
                        let more = if k < 8 || k == 28 { 0 } else { k / 4 - 1 };
                        let least = if k < 8 { 3 + k } else if k == 28 { 258 } else { 3 + ((4 + k % 4) << more) };
                        let n = least + r.bits(more);
                        assert_eq!(r.bits(1), 0, "a run goes on from the byte before");
                        all.extend(std::iter::repeat_n(*all.last().unwrap(), n));
                    }
                }
            }
            if last == 1 {
                break;
            }
        }
        let sum = all.iter().fold([1u32, 0], |[a, b], x| [(a + *x as u32) % 65_521, (a + *x as u32 + b) % 65_521]);
        assert_eq!(stream[r.at.div_ceil(8)..], (sum[1] << 16 | sum[0]).to_be_bytes());
        all
    }

    fn packed(parts: &[&[u8]]) -> Vec<u8> {
        let mut packer = Packer::default();
        for (k, part) in parts.iter().enumerate() {
            // Whatever lies behind the end must not matter.
            let more = [part, &[*part.last().unwrap(); BEYOND][..]].concat();
            packer.pack(&more, part.len(), k + 1 == parts.len());
        }
        packer.out
    }

    #[test]
    fn what_is_packed_comes_out_again() {
        let noise: Vec<u8> = (0..70_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 21) as u8).collect();
        // Some bytes are so much more frequent than others that the best codes would be longer than any may be.
        let mut counts = vec![1, 1];
        (2..20).for_each(|k| counts.push(counts[k - 1] + counts[k - 2]));
        let steep: Vec<u8> = counts.iter().enumerate().flat_map(|(k, n)| std::iter::repeat_n([k as u8 * 3, 255], *n)).flatten().collect();
        let runs: Vec<u8> = (1..600usize).flat_map(|n| std::iter::repeat_n(n as u8, n)).collect();
        for parts in [&[&b"a"[..]][..], &[b"aaaaaaaaaaaa"], &[&noise], &[&steep], &[&runs], &[&runs, &noise[..100], &[0; 5000]], &[&[7; 258], &[7; 259], &[7; 517]]] {
            let stream = packed(parts);
            assert!(unpacked(&stream) == parts.concat(), "{} bytes", parts.concat().len());
        }
        // Noise cannot be packed, and what repeats itself nearly vanishes.
        assert!(packed(&[&noise]).len() < noise.len() + noise.len() / 100 + 200);
        assert!(packed(&[&[3; 100_000]]).len() < 250);
    }

    #[test]
    fn short_codes_are_for_what_is_frequent() {
        assert_eq!(depths(&[5, 0, 9, 1, 1], 14), [2, 0, 1, 3, 3]);
        assert_eq!(depths(&[0, 0, 4], 14), [0, 0, 1]);
        // None is longer than allowed, and all there is room for are given away.
        let steep: [u32; 24] = std::array::from_fn(|k| 1 << k);
        let short = depths(&steep, 7);
        assert_eq!(short.iter().map(|d| 1 << (7 - d)).sum::<usize>(), 1 << 7);
        assert!(short.windows(2).all(|d| d[0] >= d[1]) && short[0] == 7, "{short:?}");
        assert_eq!(codes(&[2, 0, 1, 3, 3]).map(|c| (c & 0xffff, c >> 16)), [(0b01, 2), (0, 0), (0, 1), (0b011, 3), (0b111, 3)]);
    }
}
