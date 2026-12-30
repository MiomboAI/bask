//! Deflate [Deutsch 1996]: bytes in fewer bytes, by saying where the same ones
//! were before and by giving short codes to those that come often.

use em_base::par;

/// So many bytes are packed by themselves, whoever does it: the outcome does not
/// depend on how many threads there are.
const PIECE: usize = 1 << 18;
/// How far back one may point, and how many bytes are taken from there.
const BACK: usize = 1 << 15;
const LEAST: usize = 4;
const MOST: usize = 258;
/// Bits of the numbers by which places are looked up.
const HASH: u32 = 15;
/// Literals, lengths and the end; distances; and the codes for the lengths of
/// codes, in the order in which those are told.
const LETTERS: usize = 286;
const WAYS: usize = 30;
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
const END: usize = 256;

pub fn deflate(data: &[u8]) -> Vec<u8> {
    let count = data.len().div_ceil(PIECE).max(1);
    par::map(count, |k| piece(&data[k * PIECE..data.len().min((k + 1) * PIECE)], k + 1 == count)).concat()
}

/// Bits as they come, the lowest of a byte first.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    held: u64,
    count: u32,
}

impl Bits {
    fn put(&mut self, bits: u32, count: u32) {
        self.held |= (bits as u64) << self.count;
        self.count += count;
        while self.count >= 8 {
            self.out.push(self.held as u8);
            self.held >>= 8;
            self.count -= 8;
        }
    }
}

/// A byte as it is, or bytes that were there before.
#[derive(Copy, Clone)]
enum Token {
    Byte(u8),
    Copy { long: u16, back: u16 },
}

/// The code of a length, and the bits that go behind it.
fn long_code(long: usize) -> (usize, u32, u32) {
    let l = long as u32 - 3;
    match long {
        MOST => (285, 0, 0),
        _ if l < 8 => (257 + l as usize, 0, 0),
        _ => {
            let more = l.ilog2() - 2;
            (257 + (4 * more + (l >> more)) as usize, l & ((1 << more) - 1), more)
        }
    }
}

/// The same for how far back it is.
fn back_code(back: usize) -> (usize, u32, u32) {
    let d = back as u32 - 1;
    if d < 4 {
        return (d as usize, 0, 0);
    }
    let more = d.ilog2() - 1;
    ((2 * more + (d >> more)) as usize, d & ((1 << more) - 1), more)
}

/// Look for what was there before: at the last place that began alike.
fn tokens(data: &[u8]) -> Vec<Token> {
    let word = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().expect("four bytes"));
    let mut last = vec![u32::MAX; 1 << HASH];
    let mut out = Vec::with_capacity(data.len() / 3);
    let mut i = 0;
    while i < data.len() {
        let mut long = 0;
        let mut from = 0;
        if i + LEAST <= data.len() {
            let slot = &mut last[(word(i).wrapping_mul(0x9e37_79b1) >> (32 - HASH)) as usize];
            from = std::mem::replace(slot, i as u32) as usize;
            if from != u32::MAX as usize && i - from <= BACK {
                let (a, b) = (&data[from..], &data[i..data.len().min(i + MOST)]);
                long = a.iter().zip(b).take_while(|(x, y)| x == y).count();
            }
        }
        if long < LEAST {
            out.push(Token::Byte(data[i]));
            i += 1;
            continue;
        }
        out.push(Token::Copy { long: long as u16, back: (i - from) as u16 });
        // Half of the places on the way are worth remembering.
        for k in (i + 2..(i + long).min(data.len() - 3)).step_by(2) {
            last[(word(k).wrapping_mul(0x9e37_79b1) >> (32 - HASH)) as usize] = k as u32;
        }
        i += long;
    }
    out
}

/// How many bits the code of each symbol has, by how often it comes [Huffman
/// 1952]: at most `most`, and none if it never does.
fn lengths(often: &[u32], most: u32) -> Vec<u8> {
    let mut long = vec![0u8; often.len()];
    let used: Vec<usize> = (0..often.len()).filter(|&s| often[s] > 0).collect();
    if used.len() < 2 {
        // A code of its own needs a bit, and a reader wants two of them.
        (0..2).for_each(|k| long[used.first().map_or(k, |&s| if k == 0 { s } else { (s == 0) as usize })] = 1);
        return long;
    }
    let mut weight: Vec<u32> = often.to_vec();
    loop {
        let mut leaves = used.clone();
        leaves.sort_by_key(|&s| (weight[s], s));
        // Join the two lightest until one is left. What is joined gets heavier
        // and heavier, so it stands in order too.
        let n = leaves.len();
        let mut all: Vec<u32> = leaves.iter().map(|&s| weight[s]).collect();
        let mut above = vec![0usize; 2 * n - 1];
        let (mut leaf, mut joint) = (0, n);
        for new in n..2 * n - 1 {
            let mut next = || {
                let k = if leaf < n && (joint >= new || all[leaf] <= all[joint]) { &mut leaf } else { &mut joint };
                *k += 1;
                *k - 1
            };
            let (a, b) = (next(), next());
            (above[a], above[b]) = (new, new);
            all.push(all[a] + all[b]);
        }
        let mut deep = vec![0u32; 2 * n - 1];
        (0..2 * n - 2).rev().for_each(|k| deep[k] = deep[above[k]] + 1);
        if deep[..n].iter().all(|d| *d <= most) {
            leaves.iter().zip(deep).for_each(|(&s, d)| long[s] = d as u8);
            return long;
        }
        // The rarest come a little too rarely.
        weight.iter_mut().filter(|w| **w > 0).for_each(|w| *w = (*w + 1) / 2);
    }
}

/// The codes for these lengths, turned round as they are written.
fn codes(long: &[u8]) -> Vec<(u32, u32)> {
    let mut next = [0u32; 17];
    for l in 1..16u8 {
        next[l as usize + 1] = (next[l as usize] + long.iter().filter(|x| **x == l).count() as u32) << 1;
    }
    let code = |&l: &u8| {
        let c = next[l as usize];
        next[l as usize] += 1;
        if l == 0 { (0, 0) } else { (c.reverse_bits() >> (32 - l as u32), l as u32) }
    };
    long.iter().map(code).collect()
}

/// Lengths of codes in short: runs of one are told by how long they are.
fn runs(long: &[u8]) -> Vec<(usize, u32, u32)> {
    let mut out = vec![];
    for run in long.chunk_by(|a, b| a == b) {
        let (l, mut left) = (run[0], run.len());
        if l > 0 {
            out.push((l as usize, 0, 0));
            left -= 1;
        }
        while left > 0 {
            let (symbol, least, most, bits) = if l > 0 { (16, 3, 6, 2) } else if left > 10 { (18, 11, 138, 7) } else { (17, 3, 10, 3) };
            let n = left.min(most);
            if n < least {
                out.extend((0..n).map(|_| (l as usize, 0, 0)));
            } else {
                out.push((symbol, (n - least) as u32, bits));
            }
            left -= n;
        }
    }
    out
}

/// One block with codes of its own.
fn piece(data: &[u8], last: bool) -> Vec<u8> {
    let tokens = tokens(data);
    let (mut letters, mut ways) = ([0u32; LETTERS], [0u32; WAYS]);
    letters[END] = 1;
    for t in &tokens {
        match *t {
            Token::Byte(b) => letters[b as usize] += 1,
            Token::Copy { long, back } => {
                letters[long_code(long as usize).0] += 1;
                ways[back_code(back as usize).0] += 1;
            }
        }
    }
    let (letters, ways) = (lengths(&letters, 15), lengths(&ways, 15));
    let told = runs(&[&letters[..], &ways[..]].concat());
    let mut often = [0u32; 19];
    told.iter().for_each(|r| often[r.0] += 1);
    let short = lengths(&often, 7);
    let count = ORDER.iter().rposition(|&s| short[s] > 0).map_or(4, |k| (k + 1).max(4));

    let mut b = Bits { out: Vec::with_capacity(data.len() / 3), ..Bits::default() };
    b.put(last as u32 | 2 << 1, 3);
    b.put((LETTERS - 257) as u32, 5);
    b.put((WAYS - 1) as u32, 5);
    b.put((count - 4) as u32, 4);
    ORDER[..count].iter().for_each(|&s| b.put(short[s] as u32, 3));
    let short = codes(&short);
    for (symbol, more, bits) in told {
        b.put(short[symbol].0, short[symbol].1);
        b.put(more, bits);
    }
    let (letters, ways) = (codes(&letters), codes(&ways));
    let mut put = |(code, long): (u32, u32), more: u32, bits: u32| b.put(code | more << long, long + bits);
    for t in &tokens {
        match *t {
            Token::Byte(c) => put(letters[c as usize], 0, 0),
            Token::Copy { long, back } => {
                let (symbol, more, bits) = long_code(long as usize);
                put(letters[symbol], more, bits);
                let (symbol, more, bits) = back_code(back as usize);
                put(ways[symbol], more, bits);
            }
        }
    }
    put(letters[END], 0, 0);
    if last {
        b.put(0, 7);
    } else {
        // An empty block without codes ends at a whole byte, where the next
        // piece begins.
        b.put(0, 3);
        b.put(0, (8 - b.count) % 8);
        b.out.extend([0, 0, 0xff, 0xff]);
    }
    b.out
}

/// What tells whether bytes have changed: the remainder of a division by the
/// polynomial 0x04C11DB7, eight bytes at a time.
pub fn crc32(data: &[u8]) -> u32 {
    const TABLE: [[u32; 256]; 8] = tables();
    let mut c = u32::MAX;
    let mut eights = data.chunks_exact(8);
    for e in &mut eights {
        let e = u64::from_le_bytes(e.try_into().expect("eight bytes")) ^ c as u64;
        c = (0..8).fold(0, |x, k| x ^ TABLE[7 - k][(e >> (8 * k)) as usize & 255]);
    }
    !eights.remainder().iter().fold(c, |c, b| TABLE[0][(c ^ *b as u32) as usize & 255] ^ c >> 8)
}

const fn tables() -> [[u32; 256]; 8] {
    let mut all = [[0; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let (mut c, mut k) = (i as u32, 0);
        while k < 8 {
            c = if c & 1 == 1 { 0xedb8_8320 ^ c >> 1 } else { c >> 1 };
            k += 1;
        }
        all[0][i] = c;
        i += 1;
    }
    let mut i = 256;
    while i < 8 * 256 {
        let before = all[i / 256 - 1][i % 256];
        all[i / 256][i % 256] = all[0][before as usize & 255] ^ before >> 8;
        i += 1;
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::inflate::inflate;
    use em_base::hash;

    #[test]
    fn packed_bytes_come_back() {
        let numbers: String = (0..40_000).map(|k| format!("<vertex x=\"{}\" y=\"{}\"/>\n", hash::mix32(k) % 1000, k)).collect();
        let noise: Vec<u8> = (0..300_000).map(|k| hash::mix32(k) as u8).collect();
        let once: Vec<u8> = (0..=255).collect();
        for (name, data, most) in [("text", numbers.as_bytes(), 0.35), ("noise", &noise, 1.01), ("zeros", &vec![0; 600_000], 0.002), ("every byte once", &once, 1.5), ("nothing", b"", f64::INFINITY), ("a letter", b"a", 20.0), ("two", b"ab", 10.0)] {
            let packed = deflate(data);
            assert!(inflate(&packed) == data, "{name} is not what it was");
            assert!(packed.len() as f64 <= most * data.len().max(1) as f64, "{name}: {} of {}", packed.len(), data.len());
        }
    }

    /// The remainder that the description of zip files is checked by.
    #[test]
    fn remainders_are_the_known_ones() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }
}
