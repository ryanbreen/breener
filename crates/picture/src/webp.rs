//! WebP by RFC 9649: the chunks of a file, and the transparency of a lossy picture. Of a moving
//! picture, the first one is read.
mod lossless;
mod lossy;

mod smooth;
mod tables;
use crate::{Colors, Error, Pixel, Result, Rows, Shape, ENDS};

/// The chunks behind the head of the file: section 2.3.
struct Chunks<'a> {
    bytes: &'a [u8],
}
impl<'a> Iterator for Chunks<'a> {
    /// The name of a chunk, what it has, and whether the file has all of it.
    type Item = (&'a [u8; 4], &'a [u8], bool);
    fn next(&mut self) -> Option<Self::Item> {
        let name = self.bytes.first_chunk::<4>()?;
        let length = self.bytes[4..].first_chunk::<4>()?;
        let length = u32::from_le_bytes(*length) as usize;
        let rest = &self.bytes[8..];
        let body = &rest[..length.min(rest.len())];
        self.bytes = rest.get(length + length % 2..).unwrap_or_default();
        Some((name, body, length <= rest.len()))
    }
}
fn chunks(bytes: &[u8]) -> Chunks<'_> {
    let bytes = bytes.get(12..).unwrap_or_default();
    Chunks { bytes }
}
fn three(body: &[u8], at: usize) -> Option<usize> {
    let own = body.get(at..at + 3)?;
    Some(usize::from(own[0]) | usize::from(own[1]) << 8 | usize::from(own[2]) << 16)
}

pub fn size(bytes: &[u8]) -> Option<(usize, usize)> {
    let (name, body, _) = chunks(bytes).next()?;
    match name {
        b"VP8X" => Some((three(body, 4)? + 1, three(body, 7)? + 1)),
        b"VP8 " => lossy::size(body),
        b"VP8L" => lossless::size(body),
        _ => None,
    }
}


/// Puts the first picture of a moving one into its place. What it leaves of the whole is clear:
/// section 2.7.1.1.
struct Placed<'a> {
    rows: &'a mut dyn Rows,
    most: u64,
    whole: (usize, usize),
    /// The left end, the top, the width, and the height.
    place: [usize; 4],
    line: Vec<Pixel>,
}
impl Placed<'_> {
    fn covers(&self) -> bool {
        self.whole == (self.place[2], self.place[3])
    }
    fn clear(&mut self, count: usize) {
        self.line.fill([0; 4]);
        (0..count).for_each(|_| self.rows.row(&self.line));
    }
}
impl Rows for Placed<'_> {
    fn start(&mut self, shape: Shape, most: usize) -> Result<usize> {
        let (width, height) = self.whole;
        let top = self.place[1];
        if self.covers() {
            return self.rows.start(shape, most);
        }
        let shape = Shape {
            width,
            height,
            colors: Colors::Alpha,
        };
        self.rows.start(shape.check(self.most)?, 1)?;
        self.line = vec![[0; 4]; width];
        self.clear(top);
        Ok(1)
    }
    fn row(&mut self, pixels: &[Pixel]) {
        if self.covers() {
            return self.rows.row(pixels);
        }
        self.line[self.place[0]..][..pixels.len()].copy_from_slice(pixels);
        self.rows.row(&self.line);
    }
}
const BROKEN: Error = Error("the picture is damaged");

pub fn read(bytes: &[u8], most: u64, rows: &mut dyn Rows) -> Result<()> {
    let whole = size(bytes).ok_or(ENDS)?;
    let mut all = chunks(bytes);
    // Only behind this head can there be several pictures: section 2.7.
    let can_move = all.next().is_some_and(|(name, ..)| name == b"VP8X");
    let first = all.find(|(name, ..)| can_move && *name == b"ANMF");
    let Some((_, body, is_whole)) = first else {
        return still(chunks(bytes), whole, most, rows);
    };
    if !is_whole || body.len() < 16 {
        return Err(ENDS);
    }
    let own = |at: usize| three(body, at).ok_or(ENDS);
    let place = [own(0)? * 2, own(3)? * 2, own(6)? + 1, own(9)? + 1];
    let [left, top, wide, high] = place;
    if left + wide > whole.0 || top + high > whole.1 {
        return Err(BROKEN);
    }
    let mut placed = Placed {
        rows,
        most,
        whole,
        place,
        line: Vec::new(),
    };
    let own = Chunks { bytes: &body[16..] };
    still(own, (wide, high), most, &mut placed)?;
    if !placed.covers() {
        placed.clear(whole.1 - top - high);
    }
    Ok(())
}

/// Read a picture of this size. One of another size is not what the file said before it.
fn still(chunks: Chunks<'_>, size: (usize, usize), most: u64, rows: &mut dyn Rows) -> Result<()> {
    let mut alpha = None;
    for (name, body, is_whole) in chunks {
        if !is_whole {
            break;
        }
        match name {
            b"VP8L" => {
                let (width, height) = lossless::size(body).ok_or(ENDS)?;
                if (width, height) != size {
                    return Err(BROKEN);
                }
                let shape = Shape {
                    width,
                    height,
                    colors: Colors::Alpha,
                };
                rows.start(shape.check(most)?, 1)?;
                let pixels = lossless::read(&body[5..], width, height)?;
                pixels.chunks_exact(width).for_each(|row| rows.row(row));
                return Ok(());
            }
            b"VP8 " => {
                let (width, height) = lossy::size(body).ok_or(ENDS)?;
                if (width, height) != size {
                    return Err(BROKEN);
                }
                let colors = match alpha {
                    Some(_) => Colors::Alpha,
                    None => Colors::Full,
                };
                let shape = Shape {
                    width,
                    height,
                    colors,
                };
                let shape = shape.check(most)?;
                // The modes of a square take two bits at least: section 11.2 of RFC 6386.
                if width.div_ceil(16) * height.div_ceil(16) / 4 > body.len() {
                    return Err(ENDS);
                }
                let alpha = match alpha {
                    Some(own) => Some(unpack_alpha(own, width, height)?),
                    None => None,
                };
                let step = rows.start(shape, if alpha.is_some() { 1 } else { 2 })?;
                return lossy::read(body, alpha.as_deref(), step, rows);
            }
            b"ALPH" => alpha = Some(body),
            _ => (),
        }
    }
    Err(ENDS)
}

/// Read ALPH: section 2.7.1.2.
fn unpack_alpha(body: &[u8], width: usize, height: usize) -> Result<Vec<u8>> {
    let (flags, body) = body.split_first().ok_or(ENDS)?;
    let mut alpha = match flags & 3 {
        0 => body.get(..width * height).ok_or(ENDS)?.to_vec(),
        1 => {
            let pixels = lossless::read(body, width, height)?;
            pixels.iter().map(|pixel| pixel[1]).collect()
        }
        _ => {
            return Err(Error(
                "the transparency is packed in a way that is not known",
            ))
        }
    };
    let method = flags >> 2 & 3;
    if method == 0 {
        return Ok(alpha);
    }
    for y in 0..height {
        let (above, row) = alpha.split_at_mut(y * width);
        let row = &mut row[..width];
        let above = y.checked_sub(1).map(|y| &above[y * width..]);
        for x in 0..width {
            let guess = guess(method, x, row, above);
            row[x] = row[x].wrapping_add(guess);
        }
    }
    Ok(alpha)
}
/// What a filter expects of a value: that of its neighbors.
fn guess(method: u8, x: usize, row: &[u8], above: Option<&[u8]>) -> u8 {
    match (x, above) {
        (0, None) => 0,
        (_, None) => row[x - 1],
        (0, Some(above)) => above[0],
        (_, Some(above)) => match method {
            1 => row[x - 1],
            2 => above[x],
            _ => {
                let sum = i16::from(row[x - 1]) + i16::from(above[x]) - i16::from(above[x - 1]);
                sum.clamp(0, 255) as u8
            }
        },
    }
}

