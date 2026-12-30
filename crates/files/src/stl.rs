//! STL [3D Systems 1989], in bytes: triangles and nothing else, as printers of
//! things take them. It knows no unit, but they all expect millimetres, and z
//! up.

use crate::model::Model;
use crate::space::PRINTED;
use crate::wide::{normal, unit, W3};

/// The text that a file begins with. The format has no meaning for it, but in
/// the kind made of letters the first word is "solid".
const HEAD: usize = 80;
/// A triangle: its normal, its corners and two bytes that mean nothing.
const EACH: usize = 50;

pub fn stl(model: &Model) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEAD + 4 + EACH * model.triangles());
    out.extend(format!("in millimetres, z up, by em {}: {}", env!("CARGO_PKG_VERSION"), model.name).bytes());
    out.resize(HEAD, b' ');
    out.extend([0; 4]);
    for (part, body) in model.placed() {
        let p: Vec<W3> = body.p.iter().map(|&p| PRINTED.placed(part, p)).collect();
        for t in body.outwards(part) {
            let t = t.map(|i| p[i as usize]);
            let [a, b, c] = t.map(|p| p.map(|c| c as f32));
            // What is too small for single precision leaves no gap.
            if a == b || b == c || c == a {
                continue;
            }
            let mut one = [0; EACH];
            let numbers = [unit(normal(t)).map(|c| c as f32), a, b, c];
            one.chunks_mut(4).zip(numbers.iter().flatten()).for_each(|(to, c)| to.copy_from_slice(&c.to_le_bytes()));
            out.extend_from_slice(&one);
        }
    }
    let count = (out.len() - HEAD - 4) / EACH;
    out[HEAD..HEAD + 4].copy_from_slice(&(count as u32).to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::{sample, Found};

    /// Every triangle, as centimetres with y up, and its normal.
    fn read(file: &[u8]) -> (Found, Vec<W3>) {
        assert!(!file.starts_with(b"solid"));
        let count = u32::from_le_bytes(file[80..84].try_into().unwrap()) as usize;
        assert_eq!(file.len(), 84 + 50 * count);
        let single = |b: &[u8]| f32::from_le_bytes(b.try_into().unwrap()) as f64;
        let up = |b: &[u8]| [single(&b[..4]), single(&b[8..12]), -single(&b[4..8])];
        let (mut p, mut n) = (vec![], vec![]);
        for t in file[84..].chunks(50) {
            n.push(up(&t[..12]));
            p.extend(t[12..48].chunks(12).map(|b| up(b).map(|c| c / 10.0)));
        }
        let tri: Vec<[usize; 3]> = (0..count).map(|t| [3 * t, 3 * t + 1, 3 * t + 2]).collect();
        (Found::new("all", &p, &tri), n)
    }

    #[test]
    fn printers_get_millimetres_with_z_up() {
        let mut model = sample();
        let (found, _) = read(&stl(&model));
        assert_eq!((found.tri.len(), found.open()), (model.triangles(), 4), "the note has four edges");
        model.parts.pop();
        let (found, normals) = read(&stl(&model));
        assert_eq!(found.open(), 0);
        let size = model.bounds().size().to_array();
        assert!(found.size().iter().zip(size).all(|(a, b)| (a - b as f64).abs() < 1e-4), "{:?} is not {size:?}", found.size());
        let volume: f64 = model.placed().map(|(p, b)| b.measure().0 * p.xf.det().abs() as f64).sum();
        assert!((found.volume() / volume - 1.0).abs() < 1e-4, "{} and not {volume}", found.volume());
        for (t, n) in found.tri.iter().zip(normals) {
            let face = unit(normal(t.map(|i| found.p[i])));
            assert!(crate::wide::dot(face, n) > 0.999, "{n:?} on a face to {face:?}");
        }
    }
}
