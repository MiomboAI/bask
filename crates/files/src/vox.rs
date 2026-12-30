//! VOX [ephtracy, MagicaVoxel]: cells of a grid, each with a colour. Every part
//! is a model of its own with its name; z is up. The format has no unit, so the
//! name of the whole says how large a cell is.

use crate::model::Model;
use crate::space::length;
use crate::stuff::Stuff;
use crate::voxels::{cells, grain, Cells};

/// Colours there may be. The first is none.
const COLORS: usize = 255;

pub fn vox(model: &Model) -> Vec<u8> {
    let grain = grain(model);
    let palette = &model.stuffs[..model.stuffs.len().min(COLORS)];
    let color = |stuff: usize| if stuff < COLORS { stuff + 1 } else { nearest(palette, &model.stuffs[stuff]) + 1 };
    let mut chunks = vec![];
    // The first three nodes hold the others together.
    let mut graph = vec![];
    let name = format!("{}, one voxel is {}", model.name, length(grain));
    graph.push(chunk(b"nTRN", &[number(0), dict(&[("_name", &name)]), number(1), number(-1), number(-1), number(1), dict(&[])]));
    let all: Vec<(Cells, &str, Vec<u8>)> = cells(model, grain).into_iter().zip(model.placed()).filter(|(c, _)| c.of.iter().any(|c| *c > 0)).map(|(c, (part, _))| (c, part.name.as_str(), part.stuffs.iter().map(|s| color(*s) as u8).collect())).collect();
    let children = (0..all.len() as i32).flat_map(|k| number(2 + 2 * k));
    graph.push(chunk(b"nGRP", &[number(1), dict(&[]), number(all.len() as i32), children.collect()]));
    for (k, (cells, name, colors)) in all.iter().enumerate() {
        let (width, depth) = (cells.size[0], cells.size[1]);
        let full = cells.of.iter().enumerate().filter(|(_, c)| **c > 0);
        let places: Vec<u8> = full.flat_map(|(i, c)| [(i % width) as u8, (i / width % depth) as u8, (i / width / depth) as u8, colors[*c as usize - 1]]).collect();
        chunks.push(chunk(b"SIZE", &cells.size.map(|s| number(s as i32))));
        chunks.push(chunk(b"XYZI", &[number(places.len() as i32 / 4), places]));
        // A model is told by where its middle is.
        let middle: [String; 3] = std::array::from_fn(|k| (cells.lo[k] + cells.size[k] as i32 / 2).to_string());
        let node = 2 + 2 * k as i32;
        graph.push(chunk(b"nTRN", &[number(node), dict(&[("_name", name)]), number(node + 1), number(-1), number(0), number(1), dict(&[("_t", &middle.join(" "))])]));
        graph.push(chunk(b"nSHP", &[number(node + 1), dict(&[]), number(1), number(k as i32), dict(&[])]));
    }
    chunks.append(&mut graph);
    let mut rgba = vec![0u8; 4 * 256];
    for (to, s) in rgba.chunks_mut(4).zip(palette) {
        let [r, g, b] = s.bytes();
        to.copy_from_slice(&[r, g, b, 255]);
    }
    chunks.push(chunk(b"RGBA", &[rgba]));
    chunks.extend(palette.iter().enumerate().filter_map(|(k, s)| Some(chunk(b"MATL", &[number(k as i32 + 1), dict(&looks(s)?)]))));
    let chunks = chunks.concat();
    let mut out = b"VOX \x96\0\0\0MAIN\0\0\0\0".to_vec();
    out.extend(number(chunks.len() as i32));
    out.extend(chunks);
    out
}

fn chunk(name: &[u8; 4], parts: &[Vec<u8>]) -> Vec<u8> {
    let size: usize = parts.iter().map(Vec::len).sum();
    let mut out = name.to_vec();
    out.extend(number(size as i32));
    out.extend(number(0));
    parts.iter().for_each(|p| out.extend(p));
    out
}

fn number(n: i32) -> Vec<u8> {
    n.to_le_bytes().to_vec()
}

fn dict(all: &[(&str, &str)]) -> Vec<u8> {
    let text = |s: &str| [number(s.len() as i32), s.bytes().collect()].concat();
    let mut out = number(all.len() as i32);
    all.iter().for_each(|(k, v)| out.extend([text(k), text(v)].concat()));
    out
}

/// What is more than a colour about a stuff.
fn looks(s: &Stuff) -> Option<Vec<(&'static str, &'static str)>> {
    let kind = if s.glow.max_comp() > 0.0 {
        "_emit"
    } else if s.clear > 0.5 {
        "_glass"
    } else if s.metal > 0.5 {
        "_metal"
    } else {
        return None;
    };
    Some(vec![("_type", kind)])
}

/// Which of `palette` looks most like `s`?
fn nearest(palette: &[Stuff], s: &Stuff) -> usize {
    let far = |o: &Stuff| s.bytes().iter().zip(o.bytes()).map(|(a, b)| (*a as i32 - b as i32).pow(2)).sum::<i32>();
    (0..palette.len()).min_by_key(|&k| far(&palette[k])).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::sample;

    fn whole(b: &[u8]) -> usize {
        i32::from_le_bytes(b[..4].try_into().unwrap()) as usize
    }

    /// The chunks of a file by their names.
    fn chunks(file: &[u8]) -> Vec<(&[u8], &[u8])> {
        assert_eq!((&file[..4], whole(&file[4..]), &file[8..12]), (&b"VOX "[..], 150, &b"MAIN"[..]));
        assert_eq!((whole(&file[12..]), 20 + whole(&file[16..])), (0, file.len()));
        let (mut rest, mut out) = (&file[20..], vec![]);
        while !rest.is_empty() {
            let end = 12 + whole(&rest[4..]);
            assert_eq!(whole(&rest[8..]), 0);
            out.push((&rest[..4], &rest[12..end]));
            rest = &rest[end..];
        }
        out
    }

    #[test]
    fn every_part_is_a_model_with_its_name() {
        let model = sample();
        let file = vox(&model);
        let chunks = chunks(&file);
        let of = |name: &[u8]| chunks.iter().filter(|c| c.0 == name).map(|c| c.1).collect::<Vec<_>>();
        let has = |b: &[u8], text: &str| b.windows(text.len()).any(|w| w == text.as_bytes());
        // The table is 1.15 m from end to end with the note, so a cell is half a
        // centimetre: 160 times 8 times 120 of them are its top.
        let told = of(b"nTRN");
        assert!(has(told[0], "a_table, one voxel is 5mm"));
        assert_eq!((told.len(), of(b"SIZE").len(), of(b"XYZI").len()), (1 + 7, 7, 7));
        assert!(has(told[1], "oak") && has(told[7], "note \"A & B\" <1>"));
        let (size, cells) = (of(b"SIZE")[0], of(b"XYZI")[0]);
        assert_eq!([whole(size), whole(&size[4..]), whole(&size[8..])], [160, 120, 8]);
        let full = whole(cells) as f64 / (160.0 * 120.0 * 8.0);
        assert!((0.99..=1.0).contains(&full) && cells.len() == 4 + 4 * whole(cells), "{full}");
        // Its middle is 72 cm above the ground, and it is oak: the first colour.
        assert!(has(told[1], "0 0 144"));
        assert_eq!((cells[7], &of(b"RGBA")[0][..4]), (1, &[188, 149, 89, 255][..]));
    }
}
