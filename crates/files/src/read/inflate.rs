//! Reading of zip files and of what is packed in them.

use crate::pack::crc32;

/// Bits of packed bytes, the lowest of each byte first.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

/// A code: how many symbols there are of every length, and the symbols by their
/// lengths.
struct Book {
    count: [usize; 16],
    symbols: Vec<usize>,
}

impl Book {
    fn new(long: &[usize]) -> Book {
        let mut count = [0; 16];
        long.iter().filter(|l| **l > 0).for_each(|&l| count[l] += 1);
        let symbols = (1..16).flat_map(|l| (0..long.len()).filter(move |&s| long[s] == l)).collect();
        Book { count, symbols }
    }
}

impl Bits<'_> {
    fn take(&mut self, n: usize) -> usize {
        let v = (0..n).map(|k| (self.data[(self.at + k) / 8] as usize >> ((self.at + k) % 8) & 1) << k).sum();
        self.at += n;
        v
    }

    fn symbol(&mut self, book: &Book) -> usize {
        let (mut code, mut first, mut before) = (0, 0, 0);
        for l in 1..16 {
            code = 2 * code + self.take(1);
            if code < first + book.count[l] {
                return book.symbols[before + code - first];
            }
            before += book.count[l];
            first = 2 * (first + book.count[l]);
        }
        panic!("there is no such code");
    }
}

/// What was packed by deflate.
pub fn inflate(data: &[u8]) -> Vec<u8> {
    const LONG: [usize; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
    const BACK: [usize; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let mut b = Bits { data, at: 0 };
    let mut out: Vec<u8> = vec![];
    loop {
        let (last, kind) = (b.take(1), b.take(2));
        if kind == 0 {
            b.at = b.at.next_multiple_of(8);
            let (long, not) = (b.take(16), b.take(16));
            assert_eq!(long ^ not, 0xffff);
            out.extend((0..long).map(|_| b.take(8) as u8).collect::<Vec<_>>());
        } else {
            assert_eq!(kind, 2, "a block with codes of its own");
            let (letters, ways, short) = (b.take(5) + 257, b.take(5) + 1, b.take(4) + 4);
            let mut long = [0; 19];
            (0..short).for_each(|k| long[ORDER[k]] = b.take(3));
            let book = Book::new(&long);
            let mut long: Vec<usize> = vec![];
            while long.len() < letters + ways {
                match b.symbol(&book) {
                    16 => (0..b.take(2) + 3).for_each(|_| long.push(long[long.len() - 1])),
                    17 => long.resize(long.len() + b.take(3) + 3, 0),
                    18 => long.resize(long.len() + b.take(7) + 11, 0),
                    l => long.push(l),
                }
            }
            let (letters, ways) = (Book::new(&long[..letters]), Book::new(&long[letters..]));
            loop {
                let s = b.symbol(&letters);
                match s {
                    0..256 => out.push(s as u8),
                    256 => break,
                    _ => {
                        let long = LONG[s - 257] + b.take(if s < 265 || s == 285 { 0 } else { (s - 261) / 4 });
                        let w = b.symbol(&ways);
                        let back = BACK[w] + b.take((w / 2).saturating_sub(1));
                        (0..long).for_each(|_| out.push(out[out.len() - back]));
                    }
                }
            }
        }
        if last == 1 {
            assert!(b.at.div_ceil(8) == data.len(), "nothing is left over");
            return out;
        }
    }
}

/// The files in a zip file: name, bytes and where these begin. What stands at its
/// end has to agree with what stands before each of them.
pub fn unzip(data: &[u8]) -> Vec<(String, Vec<u8>, usize)> {
    let two = |at: usize| u16::from_le_bytes(data[at..at + 2].try_into().unwrap()) as usize;
    let four = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
    let end = data.len() - 22;
    assert_eq!(&data[end..end + 4], b"PK\x05\x06");
    let mut at = four(end + 16);
    let mut out = vec![];
    for _ in 0..two(end + 10) {
        assert_eq!(&data[at..at + 4], b"PK\x01\x02");
        let (way, sum, packed, size, name) = (two(at + 10), four(at + 16), four(at + 20), four(at + 24), two(at + 28));
        let from = four(at + 42);
        assert_eq!(&data[from..from + 4], b"PK\x03\x04");
        assert_eq!(data[at + 6..at + 30], data[from + 4..from + 28]);
        assert_eq!(data[at + 46..at + 46 + name], data[from + 30..from + 30 + name]);
        let body = from + 30 + name + two(from + 28);
        let bytes = &data[body..body + packed];
        let bytes = if way == 8 { inflate(bytes) } else { bytes.to_vec() };
        assert_eq!((bytes.len(), crc32(&bytes) as usize), (size, sum));
        out.push((String::from_utf8(data[at + 46..at + 46 + name].to_vec()).unwrap(), bytes, body));
        at += 46 + name + two(at + 30) + two(at + 32);
    }
    assert_eq!(at, end);
    out
}
