//! Fonts as pages send them: WOFF 1.0 and 2.0 back into the plain tables that libfont reads. What a font says for
//! the grid of small screens is left out, since nothing here runs it.

/// The most that a font may be when it is unpacked.
const MOST: u64 = 64 << 20;

/// The plain font in a file of any of the three kinds. None for a file that is broken or of another kind.
pub fn unpack(bytes: &[u8]) -> Option<Vec<u8>> {
    match bytes.get(..4)? {
        b"wOFF" => one(bytes),
        b"wOF2" => two(bytes),
        [0, 1, 0, 0] | b"true" => Some(bytes.to_vec()),
        b"OTTO" => {
            let all = crate::kerning::tables(bytes)?.into_iter();
            build(all.map(|(tag, at, len)| Some((tag, bytes.get(at..at.checked_add(len)?)?.to_vec()))).collect::<Option<_>>()?)
        }
        _ => None,
    }
}

struct Bytes<'a> {
    b: &'a [u8],
    at: usize,
}
impl<'a> Bytes<'a> {
    fn new(b: &'a [u8]) -> Self {
        Self { b, at: 0 }
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let out = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(out)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }
    fn i16(&mut self) -> Option<i16> {
        self.u16().map(|n| n as i16)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    /// UIntBase128.
    fn long(&mut self) -> Option<u32> {
        let mut out = 0u32;
        for n in 0..5 {
            let b = self.u8()?;
            if n == 0 && b == 0x80 || out & 0xfe00_0000 != 0 {
                return None;
            }
            out = out << 7 | u32::from(b & 0x7f);
            if b & 0x80 == 0 {
                return Some(out);
            }
        }
        None
    }
    /// 255UInt16.
    fn short(&mut self) -> Option<u16> {
        Some(match self.u8()? {
            253 => self.u16()?,
            254 => u16::from(self.u8()?) + 506,
            255 => u16::from(self.u8()?) + 253,
            n => u16::from(n),
        })
    }
}

pub type Table = ([u8; 4], Vec<u8>);

pub(crate) fn build(mut tables: Vec<Table>) -> Option<Vec<u8>> {
    if tables.iter().any(|t| &t.0 == b"CFF ") {
        tables = crate::cff::convert(tables, |_| true)?;
    }
    tables.sort_by_key(|t| t.0);
    let count = u16::try_from(tables.len()).ok().filter(|n| (1..1000).contains(n))?;
    let mut out = vec![0, 1, 0, 0];
    let log = 15 - count.leading_zeros() as u16;
    for n in [count, 16 << log, log, count * 16 - (16 << log)] {
        out.extend(n.to_be_bytes());
    }
    let mut at = 12 + 16 * tables.len();
    for (tag, data) in &tables {
        let mut sum = 0u32;
        for four in data.chunks(4) {
            let mut word = [0; 4];
            word[..four.len()].copy_from_slice(four);
            sum = sum.wrapping_add(u32::from_be_bytes(word));
        }
        out.extend(tag);
        for n in [sum, u32::try_from(at).ok()?, u32::try_from(data.len()).ok()?] {
            out.extend(n.to_be_bytes());
        }
        at += data.len().next_multiple_of(4);
    }
    for (_, data) in &tables {
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    Some(out)
}

fn one(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut b = Bytes::new(bytes);
    b.take(12)?;
    let count = b.u16()?;
    b.take(44 - 14)?;
    let (mut tables, mut total) = (Vec::new(), 0u64);
    for _ in 0..count {
        let tag = b.take(4)?.try_into().ok()?;
        let (from, packed, size) = (b.u32()? as usize, b.u32()? as usize, b.u32()? as usize);
        b.u32()?;
        total += size as u64;
        if total > MOST {
            return None;
        }
        let data = bytes.get(from..from.checked_add(packed)?)?;
        let data = if packed < size {
            let mut out = Vec::new();
            let mut work = bu_flate::Work::limited(MOST * 2);
            bu_flate::decode(&mut &*data, &mut out, bu_flate::Format::Zlib, &mut work).ok()?;
            out
        } else {
            data.to_vec()
        };
        if data.len() != size {
            return None;
        }
        tables.push((tag, data));
    }
    build(tables)
}

const TAGS: [&[u8; 4]; 63] = [
    b"cmap", b"head", b"hhea", b"hmtx", b"maxp", b"name", b"OS/2", b"post", b"cvt ", b"fpgm", b"glyf", b"loca", b"prep", b"CFF ", b"VORG", b"EBDT",
    b"EBLC", b"gasp", b"hdmx", b"kern", b"LTSH", b"PCLT", b"VDMX", b"vhea", b"vmtx", b"BASE", b"GDEF", b"GPOS", b"GSUB", b"EBSC", b"JSTF", b"MATH",
    b"CBDT", b"CBLC", b"COLR", b"CPAL", b"SVG ", b"sbix", b"acnt", b"avar", b"bdat", b"bloc", b"bsln", b"cvar", b"fdsc", b"feat", b"fmtx", b"fvar",
    b"gvar", b"hsty", b"just", b"lcar", b"mort", b"morx", b"opbd", b"prop", b"trak", b"Zapf", b"Silf", b"Glat", b"Gloc", b"Feat", b"Sill",
];

/// A writer that stops when it was given more than a font may be.
struct Limited(Vec<u8>);
impl std::io::Write for Limited {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if (self.0.len() + b.len()) as u64 > MOST {
            return Err(std::io::Error::other("a font that is too large"));
        }
        self.0.extend(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn two(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut b = Bytes::new(bytes);
    b.take(4)?;
    if b.u32()? == u32::from_be_bytes(*b"ttcf") {
        return None;
    }
    b.take(4)?;
    let count = b.u16()?;
    b.take(6)?;
    let packed = b.u32()? as usize;
    b.take(24)?;
    let mut list = Vec::new();
    for _ in 0..count {
        let flags = b.u8()?;
        let tag: [u8; 4] = match flags & 63 {
            63 => b.take(4)?.try_into().ok()?,
            n => *TAGS[n as usize],
        };
        let size = b.long()?;
        let version = flags >> 6;
        let plain = if matches!(&tag, b"glyf" | b"loca") { 3 } else { 0 };
        let inside = if version == plain { size } else { b.long()? };
        if version != plain && !matches!((&tag, version), (b"glyf" | b"loca", 0) | (b"hmtx", 1)) {
            return None;
        }
        list.push((tag, version != plain, inside as usize));
    }
    let mut out = Limited(Vec::new());
    bu_brotli::decode(b.take(packed)?, &mut out).ok()?;
    let mut data = Bytes::new(&out.0);
    let mut tables: Vec<Table> = Vec::new();
    let (mut glyphs, mut metrics) = (None, None);
    for (tag, changed, size) in list {
        let t = data.take(size)?;
        match (&tag, changed) {
            (b"glyf", true) => glyphs = Some(outlines(t)?),
            (b"loca", true) => {}
            (b"hmtx", true) => metrics = Some(t),
            _ => tables.push((tag, t.to_vec())),
        }
    }
    let Some(glyphs) = glyphs else { return if metrics.is_none() { build(tables) } else { None } };
    if let Some(t) = metrics {
        let hhea = &tables.iter().find(|t| &t.0 == b"hhea")?.1;
        let long = u16::from_be_bytes([*hhea.get(34)?, *hhea.get(35)?]) as usize;
        let mut t = Bytes::new(t);
        let flags = t.u8()?;
        let count = glyphs.left.len();
        if long == 0 || long > count {
            return None;
        }
        let advances: Vec<u16> = (0..long).map(|_| t.u16()).collect::<Option<_>>()?;
        let mut out = Vec::new();
        for n in 0..count {
            let kept = if n < long { flags & 1 == 0 } else { flags & 2 == 0 };
            let left = if kept { t.i16()? } else { glyphs.left[n] };
            if n < long {
                out.extend(advances[n].to_be_bytes());
            }
            out.extend(left.to_be_bytes());
        }
        tables.push((*b"hmtx", out));
    }
    // The places of the glyphs are always written the long way.
    let head = &mut tables.iter_mut().find(|t| &t.0 == b"head")?.1;
    *head.get_mut(50)? = 0;
    *head.get_mut(51)? = 1;
    tables.push((*b"glyf", glyphs.glyf));
    tables.push((*b"loca", glyphs.loca));
    build(tables)
}

struct Outlines {
    glyf: Vec<u8>,
    loca: Vec<u8>,
    /// The left edge of each glyph.
    left: Vec<i16>,
}

fn outlines(t: &[u8]) -> Option<Outlines> {
    let mut b = Bytes::new(t);
    b.take(4)?;
    let count = b.u16()? as usize;
    b.take(2)?;
    let sizes: Vec<usize> = (0..7).map(|_| b.u32().map(|n| n as usize)).collect::<Option<_>>()?;
    let mut parts = sizes.into_iter().map(|n| b.take(n).map(Bytes::new)).collect::<Option<Vec<_>>>()?.into_iter();
    let (mut contours, mut points, mut flags, mut coords, mut composite, mut boxes) =
        (parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let bitmap = boxes.take(count.div_ceil(32) * 4)?;
    let mut out = Outlines { glyf: Vec::new(), loca: Vec::new(), left: Vec::with_capacity(count) };
    for n in 0..count {
        out.loca.extend((out.glyf.len() as u32).to_be_bytes());
        let has_box = bitmap[n / 8] & (0x80 >> (n % 8)) != 0;
        let number = contours.i16()?;
        let edges = |boxes: &mut Bytes| -> Option<[i16; 4]> { Some([boxes.i16()?, boxes.i16()?, boxes.i16()?, boxes.i16()?]) };
        match number {
            0 => {
                if has_box {
                    return None;
                }
                out.left.push(0);
            }
            -1 => {
                if !has_box {
                    return None;
                }
                let edges = edges(&mut boxes)?;
                out.left.push(edges[0]);
                out.glyf.extend((-1i16).to_be_bytes());
                edges.iter().for_each(|e| out.glyf.extend(e.to_be_bytes()));
                let mut instructions = false;
                loop {
                    let kind = composite.u16()?;
                    instructions |= kind & 0x100 != 0;
                    // No instructions follow: their flag goes.
                    out.glyf.extend((kind & !0x100).to_be_bytes());
                    let size = 2 + if kind & 1 != 0 { 4 } else { 2 } + if kind & 8 != 0 { 2 } else if kind & 0x40 != 0 { 4 } else if kind & 0x80 != 0 { 8 } else { 0 };
                    out.glyf.extend(composite.take(size)?);
                    if kind & 0x20 == 0 {
                        break;
                    }
                }
                if instructions {
                    coords.short()?;
                }
            }
            number if number > 0 => {
                let mut ends = Vec::new();
                let mut total = 0usize;
                for _ in 0..number {
                    total += points.short()? as usize;
                    ends.push(u16::try_from(total.checked_sub(1)?).ok()?);
                }
                let (mut x, mut y) = (0i32, 0i32);
                let (mut kinds, mut xs, mut ys) = (Vec::new(), Vec::new(), Vec::new());
                let mut own = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
                for _ in 0..total {
                    let flag = flags.u8()?;
                    let f = i32::from(flag & 0x7f);
                    let mut next = || coords.u8().map(i32::from);
                    let sign = |plus: bool, n: i32| if plus { n } else { -n };
                    let (dx, dy) = match f {
                        0..=9 => (0, sign(f & 1 != 0, ((f & 14) << 7) + next()?)),
                        10..=19 => (sign(f & 1 != 0, (((f - 10) & 14) << 7) + next()?), 0),
                        _ => {
                            let (ax, ay) = match f {
                                20..=83 => {
                                    let (k, b) = (f - 20, next()?);
                                    (1 + (k & 0x30) + (b >> 4), 1 + ((k & 0x0c) << 2) + (b & 15))
                                }
                                84..=119 => {
                                    let (k, b, c) = (f - 84, next()?, next()?);
                                    (1 + ((k / 12) << 8) + b, 1 + (((k % 12) >> 2) << 8) + c)
                                }
                                120..=123 => {
                                    let (a, b, c) = (next()?, next()?, next()?);
                                    ((a << 4) + (b >> 4), ((b & 15) << 8) + c)
                                }
                                _ => {
                                    let (a, b, c, d) = (next()?, next()?, next()?, next()?);
                                    ((a << 8) + b, (c << 8) + d)
                                }
                            };
                            (sign(f & 1 != 0, ax), sign(f & 2 != 0, ay))
                        }
                    };
                    x += dx;
                    y += dy;
                    own = [own[0].min(x), own[1].min(y), own[2].max(x), own[3].max(y)];
                    kinds.push(u8::from(flag & 0x80 == 0));
                    xs.extend(i16::try_from(dx).ok()?.to_be_bytes());
                    ys.extend(i16::try_from(dy).ok()?.to_be_bytes());
                }
                coords.short()?;
                let edges = if has_box { edges(&mut boxes)? } else { [i16::try_from(own[0]).ok()?, i16::try_from(own[1]).ok()?, i16::try_from(own[2]).ok()?, i16::try_from(own[3]).ok()?] };
                out.left.push(edges[0]);
                out.glyf.extend(number.to_be_bytes());
                edges.iter().for_each(|e| out.glyf.extend(e.to_be_bytes()));
                ends.iter().for_each(|e| out.glyf.extend(e.to_be_bytes()));
                out.glyf.extend([0, 0]);
                out.glyf.extend(kinds);
                out.glyf.extend(xs);
                out.glyf.extend(ys);
            }
            _ => return None,
        }
        out.glyf.resize(out.glyf.len().next_multiple_of(4), 0);
        if out.glyf.len() as u64 > MOST {
            return None;
        }
    }
    out.loca.extend((out.glyf.len() as u32).to_be_bytes());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Any font with WOFF 1.0 or 2.0 in the folder that `BREENER_FONTS` names has to open.
    #[test]
    fn fonts_open() {
        let Ok(folder) = std::env::var("BREENER_FONTS") else { return };
        let mut count = 0;
        for file in std::fs::read_dir(folder).expect("the folder").flatten() {
            let bytes = std::fs::read(file.path()).expect("a file");
            if !bytes.starts_with(b"wOF") && !bytes.starts_with(b"OTTO") {
                continue;
            }
            let plain = unpack(&bytes);
            let font = plain.as_deref().map(libfont::Font::parse);
            assert!(matches!(font, Some(Ok(_))), "{:?}: {:?}", file.path(), font.map(|f| f.err()));
            let font = font.and_then(Result::ok).expect("a font");
            for g in 0..font.num_glyphs() {
                font.glyph_outline(g).unwrap_or_else(|e| panic!("{:?}, glyph {g}: {e:?}", file.path()));
            }
            count += 1;
        }
        eprintln!("{count} fonts open");
    }

    #[test]
    fn damaged_ones_end() {
        let mut seed = 7u64;
        for _ in 0..20_000 {
            let mut b: Vec<u8> = (0..120).map(|_| { seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1); (seed >> 56) as u8 & if seed & 1 << 40 == 0 { 3 } else { 255 } }).collect();
            b[..4].copy_from_slice(if seed & 1 << 50 == 0 { b"wOFF" } else { b"wOF2" });
            unpack(&b);
            outlines(&b);
        }
    }
}
