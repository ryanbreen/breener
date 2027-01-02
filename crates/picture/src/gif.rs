//! GIF by the version 89a of its specification. Of a moving picture, the first one is read.
use crate::{grow, two_little, Colors, Error, Pixel, Result, Rows, Shape, ENDS};

/// A code is a string: the code of all but its last byte, and that. Codes have 12 bits at most.
const MOST: usize = 4096;

pub fn size(bytes: &[u8]) -> Option<(usize, usize)> {
    Some((two_little(bytes, 6)?, two_little(bytes, 8)?))
}

fn colors(bytes: &[u8], at: &mut usize, flags: u8) -> Result<Vec<Pixel>> {
    if flags & 0x80 == 0 {
        return Ok(Vec::new());
    }
    let count = 3 * (2usize << (flags & 7));
    let body = bytes.get(*at..*at + count).ok_or(ENDS)?;
    *at += count;
    Ok(body
        .chunks_exact(3)
        .map(|own| [own[0], own[1], own[2], 255])
        .collect())
}

/// The first picture of a file.
struct Frame {
    /// The left end, the top, the width, and the height.
    place: [usize; 4],
    is_interlaced: bool,
    palette: Vec<Pixel>,
    /// Where its codes begin.
    start: usize,
}
fn frame(bytes: &[u8]) -> Result<Frame> {
    let flags = *bytes.get(10).ok_or(ENDS)?;
    let mut at = 13;
    let all = colors(bytes, &mut at, flags)?;
    let mut hole = None;
    loop {
        match *bytes.get(at).ok_or(ENDS)? {
            // An extension. Of these, only the one about the next picture matters here.
            0x21 => {
                let label = *bytes.get(at + 1).ok_or(ENDS)?;
                at += 2;
                let first = at;
                while let Some(count @ 1..) = bytes.get(at) {
                    at += usize::from(*count) + 1;
                }
                at += 1;
                if label == 0xf9 {
                    let body = bytes.get(first + 1..first + 5).ok_or(ENDS)?;
                    hole = (body[0] & 1 != 0).then_some(body[3]);
                }
            }
            0x2c => break,
            _ => return Err(Error("the file has no picture")),
        }
    }
    let mut place = [0; 4];
    for (to, own) in place.iter_mut().zip([1, 3, 5, 7]) {
        *to = two_little(bytes, at + own).ok_or(ENDS)?;
    }
    let flags = *bytes.get(at + 9).ok_or(ENDS)?;
    at += 10;
    let own = colors(bytes, &mut at, flags)?;
    let mut palette = if own.is_empty() { all } else { own };
    // An index without a color is black.
    palette.resize(256, [0, 0, 0, 255]);
    if let Some(hole) = hole {
        palette[usize::from(hole)][3] = 0;
    }
    Ok(Frame {
        place,
        is_interlaced: flags & 0x40 != 0,
        palette,
        start: at,
    })
}

pub fn read(bytes: &[u8], most: u64, rows: &mut dyn Rows) -> Result<()> {
    let (width, height) = size(bytes).ok_or(ENDS)?;
    let shape = Shape {
        width,
        height,
        colors: Colors::Palette,
    };
    let shape = shape.check(most)?;
    let Frame {
        place: [left, top, wide, high],
        is_interlaced,
        palette,
        start,
    } = frame(bytes)?;
    let count = wide as u64 * high as u64;
    if count > most.min(1 << 32) {
        return Err(crate::TOO_LARGE);
    }
    // A code has 12 bits where it stands for 4096 pixels, the most that one can.
    let held = bytes.len() as u64 * 2731;
    if count.max(width as u64 * height as u64) > held {
        return Err(ENDS);
    }
    let places = unpack(bytes, start, wide * high)?;
    rows.start(shape, 1)?;
    // The four passes of appendix E one behind the other: where each row of the picture is.
    let order: Vec<usize> = match is_interlaced {
        true => {
            let mut order = vec![0; high];
            let passes = [(0, 8), (4, 8), (2, 4), (1, 2)];
            let rows = passes
                .iter()
                .flat_map(|(first, step)| (*first..high).step_by(*step));
            for (at, y) in rows.enumerate() {
                order[y] = at;
            }
            order
        }
        false => (0..high).collect(),
    };
    // What the picture does not cover shows what is behind it.
    let around = [0, 0, 0, 0];
    let mut line = vec![around; width];
    for y in 0..height {
        line.fill(around);
        if let Some(own) = y.checked_sub(top).and_then(|y| order.get(y)) {
            let own = places.get(own * wide..).unwrap_or_default();
            let to = line.get_mut(left..).unwrap_or_default();
            for (to, own) in to.iter_mut().zip(own.iter().take(wide)) {
                *to = palette[usize::from(*own)];
            }
        }
        rows.row(&line);
    }
    Ok(())
}

/// Unpack up to COUNT bytes: appendix F. A file that ends early gives what it has.
fn unpack(bytes: &[u8], mut at: usize, count: usize) -> Result<Vec<u8>> {
    let first = u32::from(*bytes.get(at).ok_or(ENDS)?);
    if !(1..=11).contains(&first) {
        return Err(Error("the codes of the picture have no usable size"));
    }
    at += 1;
    let (clear, end) = (1usize << first, (1usize << first) + 1);
    // The data comes in blocks, each with its length ahead of it.
    let mut data: &[u8] = &[];
    let mut next = || {
        if data.is_empty() {
            let length = usize::from(*bytes.get(at)?);
            data = &bytes[at + 1..(at + 1 + length).min(bytes.len())];
            at += 1 + length;
        }
        let (first, rest) = data.split_first()?;
        data = rest;
        Some(*first)
    };
    let mut out: Vec<u8> = Vec::new();
    // Where the string of each code stands in what came out, and how long it is.
    let mut strings = vec![(0usize, 0u32); MOST];
    let (mut free, mut size) = (end + 1, first + 1);
    let mut last: Option<(usize, u32)> = None;
    let (mut hold, mut held) = (0u64, 0u32);
    while out.len() < count {
        while held < size {
            let Some(byte) = next() else {
                return Ok(out);
            };
            hold |= u64::from(byte) << held;
            held += 8;
        }
        let code = (hold & ((1 << size) - 1)) as usize;
        hold >>= size;
        held -= size;
        if code == clear {
            (free, size, last) = (end + 1, first + 1, None);
            continue;
        }
        if code == end {
            break;
        }
        let start = out.len();
        grow(&mut out, MOST, count);
        let length = if code < clear {
            out.push(code as u8);
            1
        } else {
            // The code that is about to be made is the last string and its own first byte.
            let (from, length) = match last {
                Some((from, length)) if code == free => (from, length + 1),
                _ if code < free => strings[code],
                _ => return Ok(out),
            };
            let length = length.min((count - start) as u32);
            copy(&mut out, from, length as usize);
            length
        };
        if let Some((from, length)) = last {
            if free < MOST {
                strings[free] = (from, length + 1);
                free += 1;
                if free == 1 << size && size < 12 {
                    size += 1;
                }
            }
        }
        last = Some((start, length));
    }
    Ok(out)
}
fn copy(out: &mut Vec<u8>, from: usize, length: usize) {
    if from + length <= out.len() {
        out.extend_from_within(from..from + length);
    } else {
        for at in from..from + length {
            out.push(out[at]);
        }
    }
}

