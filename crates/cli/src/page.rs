//! Pictures of shapes side by side on one page, written to a file as they are painted.

use em_base::png::Png;
use em_paint::{Painter, ROWS};
use std::io::{self, Write};

/// How dark the line is that parts two pictures.
const LINE: u8 = 0x60;

/// What belongs to one moment: a picture, or four in two rows. All that are on a page are equally large, and each of their pictures
/// is `w` by `h` pixels.
pub struct Page {
    pub moments: Vec<Vec<Painter>>,
    /// What there is to be seen of each.
    pub shows: Vec<String>,
    pub w: usize,
    pub h: usize,
    /// How many moments stand side by side.
    pub cols: usize,
}

impl Page {
    /// Bytes of a pixel.
    fn bytes(&self) -> usize {
        self.moments[0][0].bytes()
    }

    /// How many pictures of a moment stand side by side, and how many below one another.
    fn each(&self) -> (usize, usize) {
        let count = self.moments[0].len();
        let across = if count == 1 { 1 } else { 2 };
        (across, count / across)
    }

    pub fn size(&self) -> (usize, usize) {
        let (across, down) = self.each();
        (self.cols * across * self.w, self.moments.len().div_ceil(self.cols) * down * self.h)
    }

    /// Its size, and what stands where.
    pub fn told(&self) -> String {
        let (wide, high) = self.size();
        let order = if self.shows.len() > 1 { "row by row " } else { "" };
        format!("{wide}x{high} shows {order}{}", self.shows.join(", "))
    }

    pub fn write(self, out: impl Write) -> io::Result<()> {
        let (wide, high) = self.size();
        let mut png = if self.bytes() == 4 { Png::clear(out, wide, high)? } else { Png::new(out, wide, high)? };
        self.paint(|row| png.row([row]))?;
        png.end()
    }

    /// Paint it from the top down, a few rows at a time, and hand on each of them.
    pub fn paint(mut self, mut to: impl FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
        let (n, (across, down)) = (self.bytes(), self.each());
        let (wide, own) = (self.size().0 * n, self.w * n);
        let mut strip = vec![0; ROWS * wide];
        let rule = |px: &mut [u8]| px.chunks_exact_mut(n).for_each(|px| px.copy_from_slice(&[LINE, LINE, LINE, 255][..n]));
        for abreast in self.moments.chunks_mut(self.cols) {
            for line in 0..down {
                // Places without a picture stay black, or clear.
                strip.fill(0);
                for top in (0..self.h).step_by(ROWS) {
                    let pictures = abreast.iter_mut().flat_map(|m| &mut m[line * across..(line + 1) * across]);
                    for (k, p) in pictures.enumerate() {
                        p.paint(&mut strip[k * own..], wide);
                        // Pictures of one moment have the same colours up to where they meet.
                        let rows = strip.chunks_exact_mut(wide).map(|row| &mut row[k * own..(k + 1) * own]);
                        rows.enumerate().for_each(|(y, row)| match (k % across, line, top + y) {
                            (_, 1, 0) => rule(row),
                            (1, ..) => rule(&mut row[..n]),
                            _ => {}
                        });
                    }
                    strip.chunks_exact(wide).take(self.h - top).try_for_each(&mut to)?;
                }
            }
        }
        Ok(())
    }
}
