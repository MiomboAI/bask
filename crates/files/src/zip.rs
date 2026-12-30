//! Zip [PKWARE 2012]: several files in one.

use crate::pack::{crc32, deflate};

pub struct Member {
    pub name: &'static str,
    pub data: Vec<u8>,
}

/// How the bytes of the members lie in it.
#[derive(Copy, Clone, PartialEq)]
pub enum Lies {
    /// In as few bytes as may be.
    Packed,
    /// As they are, each member from a multiple of so many bytes on: it can be
    /// read where it lies.
    Aligned(usize),
}

/// The first day that the format knows: a file does not tell when it was made.
const DAY: u16 = 1 << 5 | 1;
/// Marks a field that nobody needs to understand.
const PADDING: u16 = 0x1986;

pub fn zip(members: Vec<Member>, lies: Lies) -> Vec<u8> {
    let mut out: Vec<u8> = vec![];
    let mut list: Vec<u8> = vec![];
    let count = members.len() as u16;
    for m in members {
        let (sum, size) = (crc32(&m.data), m.data.len() as u32);
        let (way, data) = if lies == Lies::Packed { (8u16, deflate(&m.data)) } else { (0, m.data) };
        let from = out.len();
        let mut padding = vec![];
        if let Lies::Aligned(to) = lies {
            // A field takes four bytes at the least.
            let body = from + 30 + m.name.len() + 4;
            let room = body.next_multiple_of(to) - body;
            padding.extend([PADDING, room as u16].map(u16::to_le_bytes).concat());
            padding.resize(4 + room, 0);
        }
        let mut told: Vec<u8> = vec![];
        [20, 0, way, 0, DAY].iter().for_each(|n| told.extend(n.to_le_bytes()));
        [sum, data.len() as u32, size].iter().for_each(|n| told.extend(n.to_le_bytes()));
        told.extend((m.name.len() as u16).to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&told);
        out.extend((padding.len() as u16).to_le_bytes());
        out.extend(m.name.bytes());
        out.extend(padding);
        out.extend(data);
        // At the end stands the same again, and where to find each.
        list.extend(b"PK\x01\x02\x14\0");
        list.extend(told);
        list.extend([0; 12]);
        list.extend((from as u32).to_le_bytes());
        list.extend(m.name.bytes());
    }
    let from = out.len() as u32;
    out.append(&mut list);
    let size = out.len() as u32 - from;
    out.extend(b"PK\x05\x06\0\0\0\0");
    [count; 2].iter().for_each(|n| out.extend(n.to_le_bytes()));
    [size, from].iter().for_each(|n| out.extend(n.to_le_bytes()));
    out.extend([0; 2]);
    out
}
