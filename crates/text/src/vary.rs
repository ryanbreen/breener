//! Fonts that hold all their weights and sizes at once (OpenType's font variations): one of them as a plain font. It
//! follows the chapters `fvar`, `avar`, and `gvar` of OpenType, and `trak` of Apple's reference of TrueType.

type Table = ([u8; 4], Vec<u8>);

/// A table of our own, for what reads the kerning: where the font is on each axis.
pub const PLACE: &[u8; 4] = b"plac";

/// What the font should be made for.
#[derive(Clone, Copy, Debug)]
pub struct Want {
    pub weight: f32,
    /// In pixels of CSS.
    pub size: f32,
}

fn u8_at(b: &[u8], at: usize) -> Option<u8> {
    b.get(at).copied()
}
fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}
fn i16_at(b: &[u8], at: usize) -> Option<i16> {
    u16_at(b, at).map(|v| v as i16)
}
fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}
/// A number with 16 bits behind its point.
fn fixed(b: &[u8], at: usize) -> Option<f32> {
    Some(u32_at(b, at)? as u32 as i32 as f32 / 65536.0)
}
/// A number with 14 bits behind its point.
fn part(b: &[u8], at: usize) -> Option<f32> {
    Some(f32::from(i16_at(b, at)?) / 16384.0)
}

/// Where the font is between its ends, from -1 to 1 on each axis.
fn place(fvar: &[u8], avar: Option<&[u8]>, want: Want) -> Option<Vec<f32>> {
    let (from, count, long) = (u16_at(fvar, 4)? as usize, u16_at(fvar, 8)? as usize, u16_at(fvar, 10)? as usize);
    let mut out = Vec::new();
    // How high the small letters of a weight are, as the fonts that the file names have it, by their weights.
    let (names, one) = (from + count * long, u16_at(fvar, 14)? as usize);
    let axis = |name: &[u8; 4]| (0..count).find(|n| fvar.get(from + n * long..from + n * long + 4) == Some(name));
    let mut heights: Vec<(f32, f32)> = Vec::new();
    if let (Some(w), Some(y)) = (axis(b"wght"), axis(b"YAXS")) {
        heights = (0..u16_at(fvar, 12)? as usize).filter_map(|n| Some((fixed(fvar, names + n * one + 4 + 4 * w)?, fixed(fvar, names + n * one + 4 + 4 * y)?))).collect();
        heights.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    for n in 0..count {
        let at = from + n * long;
        let (low, usual, high) = (fixed(fvar, at + 4)?, fixed(fvar, at + 8)?, fixed(fvar, at + 12)?);
        let v = match fvar.get(at..at + 4)? {
            b"wght" => want.weight,
            b"opsz" => want.size,
            b"YAXS" if !heights.is_empty() => between(&heights, want.weight),
            _ => usual,
        }.clamp(low, high);
        out.push(if v < usual { (v - usual) / (usual - low) } else if v > usual { (v - usual) / (high - usual) } else { 0.0 });
    }
    if let Some(map) = avar {
        let mut at = 8;
        for v in &mut out {
            let many = u16_at(map, at)? as usize;
            let point = |n: usize| Some((part(map, at + 2 + 4 * n)?, part(map, at + 4 + 4 * n)?));
            for n in 1..many {
                let ((a, x), (b, y)) = (point(n - 1)?, point(n)?);
                if *v <= b {
                    *v = if b > a { x + (*v - a) * (y - x) / (b - a) } else { y };
                    break;
                }
            }
            at += 2 + 4 * many;
        }
    }
    Some(out)
}

/// The value at a place of a line through these points, which stand in order.
fn between(points: &[(f32, f32)], at: f32) -> f32 {
    let next = points.partition_point(|p| p.0 < at);
    match (next.checked_sub(1).and_then(|n| points.get(n)), points.get(next)) {
        (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (at - a.0) / (b.0 - a.0),
        (a, b) => a.or(b).map_or(0.0, |p| p.1),
    }
}

/// How much one of the tuples counts here.
pub fn share(at: &[f32], peak: &[f32], ends: Option<(&[f32], &[f32])>) -> f32 {
    let mut out = 1.0;
    for (n, (&v, &p)) in at.iter().zip(peak).enumerate() {
        if p == 0.0 || v == p {
            continue;
        }
        let (low, high) = ends.map_or((p.min(0.0), p.max(0.0)), |e| (e.0[n], e.1[n]));
        if v <= low || v >= high || v == 0.0 {
            return 0.0;
        }
        out *= if v < p { (v - low) / (p - low) } else { (high - v) / (high - p) };
    }
    out
}

/// The numbers of points that a tuple names. None for all of them. And where it ends.
fn points(b: &[u8], mut at: usize) -> Option<(Option<Vec<u16>>, usize)> {
    let mut count = u8_at(b, at)? as usize;
    at += 1;
    if count & 0x80 != 0 {
        count = (count & 0x7f) << 8 | u8_at(b, at)? as usize;
        at += 1;
    }
    if count == 0 {
        return Some((None, at));
    }
    let (mut out, mut last) = (Vec::with_capacity(count), 0u16);
    while out.len() < count {
        let run = u8_at(b, at)?;
        at += 1;
        for _ in 0..=(run & 0x7f) {
            let step = if run & 0x80 != 0 { u16_at(b, at)? } else { u16::from(u8_at(b, at)?) };
            at += if run & 0x80 != 0 { 2 } else { 1 };
            last = last.wrapping_add(step);
            out.push(last);
        }
    }
    Some((Some(out), at))
}
fn steps(b: &[u8], mut at: usize, count: usize) -> Option<(Vec<f32>, usize)> {
    let mut out = Vec::with_capacity(count);
    while out.len() < count {
        let run = u8_at(b, at)?;
        at += 1;
        for _ in 0..=(run & 0x3f) {
            out.push(match run & 0xc0 {
                0x80 => 0.0,
                0x40 => {
                    at += 2;
                    f32::from(i16_at(b, at - 2)?)
                }
                _ => {
                    at += 1;
                    f32::from(u8_at(b, at - 1)? as i8)
                }
            });
        }
    }
    out.truncate(count);
    Some((out, at))
}

/// Points between those that a tuple names go with them, along each outline.
fn fill(moves: &mut [f32], known: &[bool], was: &[f32], ends: &[u16]) {
    let mut first = 0;
    for &end in ends {
        let all = first..=usize::from(end);
        first = usize::from(end) + 1;
        let named: Vec<usize> = all.clone().filter(|n| known.get(*n) == Some(&true)).collect();
        if named.is_empty() {
            continue;
        }
        for n in all.filter(|n| known.get(*n) == Some(&false)) {
            let after = named.iter().position(|k| *k > n).unwrap_or(0);
            let (a, b) = (named[(after + named.len() - 1) % named.len()], named[after]);
            let ((a, b), v) = (if was[a] <= was[b] { (a, b) } else { (b, a) }, was[n]);
            moves[n] = if was[a] == was[b] {
                if moves[a] == moves[b] { moves[a] } else { 0.0 }
            } else if v <= was[a] {
                moves[a]
            } else if v >= was[b] {
                moves[b]
            } else {
                moves[a] + (moves[b] - moves[a]) * (v - was[a]) / (was[b] - was[a])
            };
        }
    }
}

/// How far each point of a glyph moves, with the four behind them that say how wide it is.
fn moves(gvar: &[u8], glyph: usize, at: &[f32], was: [&[f32]; 2], ends: &[u16]) -> Option<[Vec<f32>; 2]> {
    let count = was[0].len();
    let mut out = [vec![0.0; count], vec![0.0; count]];
    let (axes, shared, tuples, long) = (u16_at(gvar, 4)? as usize, u16_at(gvar, 6)? as usize, u32_at(gvar, 8)?, u16_at(gvar, 14)? & 1 == 1);
    let from = u32_at(gvar, 16)?;
    let offset = |n: usize| if long { u32_at(gvar, 20 + 4 * n) } else { Some(u16_at(gvar, 20 + 2 * n)? as usize * 2) };
    let (start, end) = (from + offset(glyph)?, from + offset(glyph + 1)?);
    if axes != at.len() || start >= end {
        return (axes == at.len()).then_some(out);
    }
    let b = gvar.get(start..end)?;
    let (flags, mut data) = (u16_at(b, 0)?, u16_at(b, 2)? as usize);
    let (common, next) = if flags & 0x8000 != 0 { points(b, data)? } else { (None, data) };
    data = next;
    let mut head = 4;
    let coords = |b: &[u8], at: usize| (0..axes).map(|n| part(b, at + 2 * n)).collect::<Option<Vec<f32>>>();
    for _ in 0..flags & 0xfff {
        let (size, which) = (u16_at(b, head)? as usize, u16_at(b, head + 2)?);
        head += 4;
        let peak = if which & 0x8000 != 0 {
            head += 2 * axes;
            coords(b, head - 2 * axes)?
        } else {
            let n = usize::from(which & 0xfff);
            if n >= shared {
                return None;
            }
            coords(gvar, tuples + 2 * axes * n)?
        };
        let mut ends_of = None;
        if which & 0x4000 != 0 {
            ends_of = Some((coords(b, head)?, coords(b, head + 2 * axes)?));
            head += 4 * axes;
        }
        let much = share(at, &peak, ends_of.as_ref().map(|e| (&*e.0, &*e.1)));
        let here = data;
        data += size;
        if much == 0.0 {
            continue;
        }
        let (named, here) = if which & 0x2000 != 0 { points(b, here)? } else { (common.clone(), here) };
        let many = named.as_ref().map_or(count, Vec::len);
        let (x, here) = steps(b, here, many)?;
        let (y, _) = steps(b, here, many)?;
        for (side, moved) in [x, y].into_iter().enumerate() {
            match &named {
                None => out[side].iter_mut().zip(moved).for_each(|(o, m)| *o += m * much),
                Some(named) => {
                    let (mut own, mut known) = (vec![0.0; count], vec![false; count]);
                    for (n, m) in named.iter().zip(moved) {
                        if let Some(o) = own.get_mut(usize::from(*n)) {
                            *o += m;
                            known[usize::from(*n)] = true;
                        }
                    }
                    fill(&mut own, &known, was[side], ends);
                    out[side].iter_mut().zip(own).for_each(|(o, m)| *o += m * much);
                }
            }
        }
    }
    Some(out)
}

/// How much wider a glyph with so many points becomes, without a look at where they stand.
fn wider(gvar: &[u8], glyph: usize, at: &[f32], count: usize) -> Option<f32> {
    let none = vec![0.0; count + 4];
    let [x, _] = moves(gvar, glyph, at, [&none, &none], &[])?;
    Some(x[count + 1] - x[count])
}
/// How many points a glyph has, or parts that it is made of.
fn size(b: &[u8]) -> Option<usize> {
    let count = i16_at(b, 0)?;
    if count >= 0 {
        return Some(if count == 0 { 0 } else { usize::from(u16_at(b, 8 + 2 * count as usize)?) + 1 });
    }
    let (mut parts, mut at) = (0, 10);
    loop {
        let flags = u16_at(b, at)?;
        parts += 1;
        at += if flags & 1 != 0 { 8 } else { 6 } + if flags & 8 != 0 { 2 } else if flags & 0x40 != 0 { 4 } else if flags & 0x80 != 0 { 8 } else { 0 };
        if flags & 0x20 == 0 {
            return Some(parts);
        }
    }
}

/// A glyph with its points moved, and how much wider it became. None when it is broken, or has no outline.
fn glyph(b: &[u8], wide: f32, gvar: &[u8], n: usize, at: &[f32]) -> Option<(Vec<u8>, f32)> {
    let count = i16_at(b, 0)?;
    let mut out = b.get(..10)?.to_vec();
    if count < 0 {
        // It is made of others: one point says where each of them goes.
        let (mut at_part, mut parts, mut xs, mut ys) = (10, Vec::new(), Vec::new(), Vec::new());
        loop {
            let (flags, other) = (u16_at(b, at_part)?, u16_at(b, at_part + 2)?);
            let words = flags & 1 != 0;
            let (x, y) = if words { (i16_at(b, at_part + 4)?, i16_at(b, at_part + 6)?) } else { (i16::from(u8_at(b, at_part + 4)? as i8), i16::from(u8_at(b, at_part + 5)? as i8)) };
            let turn = at_part + if words { 8 } else { 6 };
            let long = if flags & 8 != 0 { 2 } else if flags & 0x40 != 0 { 4 } else if flags & 0x80 != 0 { 8 } else { 0 };
            parts.push((flags, other, b.get(turn..turn + long)?));
            xs.push(f32::from(x));
            ys.push(f32::from(y));
            at_part = turn + long;
            if flags & 0x20 == 0 {
                break;
            }
        }
        for v in [&mut xs, &mut ys] {
            v.extend([0.0; 4]);
        }
        let all = xs.len() - 4;
        xs[all + 1] = wide;
        let [dx, dy] = moves(gvar, n, at, [&xs, &ys], &[])?;
        for (k, (flags, other, turn)) in parts.into_iter().enumerate() {
            // Places as words, and without the program that may follow.
            out.extend((flags & !0x100 | 1).to_be_bytes());
            out.extend(other.to_be_bytes());
            let by = |v: f32, d: f32| if flags & 2 != 0 { (v + d).round() as i16 } else { v as i16 };
            out.extend(by(xs[k], dx[k]).to_be_bytes());
            out.extend(by(ys[k], dy[k]).to_be_bytes());
            out.extend(turn);
        }
        return Some((out, dx[all + 1] - dx[all]));
    }
    let ends = (0..count as usize).map(|k| u16_at(b, 10 + 2 * k)).collect::<Option<Vec<u16>>>()?;
    let many = ends.last().map_or(0, |e| usize::from(*e) + 1);
    let mut from = 12 + 2 * ends.len() + u16_at(b, 10 + 2 * ends.len())? as usize;
    let mut flags = Vec::with_capacity(many);
    while flags.len() < many {
        let f = u8_at(b, from)?;
        from += 1;
        flags.push(f);
        if f & 8 != 0 {
            flags.extend(vec![f; usize::from(u8_at(b, from)?)]);
            from += 1;
        }
    }
    flags.truncate(many);
    let mut side = |short: u8, same: u8| -> Option<Vec<f32>> {
        let (mut all, mut v) = (Vec::with_capacity(many + 4), 0i32);
        for f in &flags {
            if f & short != 0 {
                let step = i32::from(u8_at(b, from)?);
                from += 1;
                v += if f & same != 0 { step } else { -step };
            } else if f & same == 0 {
                v += i32::from(i16_at(b, from)?);
                from += 2;
            }
            all.push(v as f32);
        }
        Some(all)
    };
    let (mut xs, mut ys) = (side(2, 16)?, side(4, 32)?);
    xs.extend([0.0, wide, 0.0, 0.0]);
    ys.extend([0.0; 4]);
    let [dx, dy] = moves(gvar, n, at, [&xs, &ys], &ends)?;
    // The pen begins where the first of the points behind the outline stands.
    let pen = dx[many];
    let x: Vec<i32> = (0..many).map(|k| (xs[k] + dx[k] - pen).round() as i32).collect();
    let y: Vec<i32> = (0..many).map(|k| (ys[k] + dy[k]).round() as i32).collect();
    for (k, v) in [x.iter().min(), y.iter().min(), x.iter().max(), y.iter().max()].into_iter().enumerate() {
        out[2 + 2 * k..4 + 2 * k].copy_from_slice(&(*v.unwrap_or(&0) as i16).to_be_bytes());
    }
    for e in &ends {
        out.extend(e.to_be_bytes());
    }
    out.extend([0, 0]);
    out.extend(flags.iter().map(|f| f & 0x41));
    for all in [x, y] {
        let mut last = 0;
        for v in all {
            out.extend(((v - last) as i16).to_be_bytes());
            last = v;
        }
    }
    Some((out, dx[many + 1] - pen))
}

/// How much is added behind each glyph at a size, in units of the font.
fn track(trak: &[u8], size: f32) -> Option<f32> {
    let from = u16_at(trak, 6)? as usize;
    let (tracks, count, sizes) = (u16_at(trak, from)? as usize, u16_at(trak, from + 2)? as usize, u32_at(trak, from + 4)?);
    let usual = (0..tracks).map(|n| from + 8 + 8 * n).find(|at| fixed(trak, *at) == Some(0.0))?;
    let values = u16_at(trak, usual + 6)? as usize;
    let points: Option<Vec<_>> = (0..count).map(|n| Some((fixed(trak, sizes + 4 * n)?, f32::from(i16_at(trak, values + 2 * n)?)))).collect();
    Some(between(&points?, size))
}

/// The glyphs of these characters and those that they are made of.
pub(crate) fn used(count: usize, glyf: impl Fn(usize) -> Option<(usize, usize)>, data: &[u8], letters: &[(u32, u16)]) -> Vec<bool> {
    let mut out = vec![false; count];
    let mut todo: Vec<usize> = letters.iter().map(|l| usize::from(l.1)).chain([0]).collect();
    while let Some(n) = todo.pop() {
        if out.get(n) != Some(&false) {
            continue;
        }
        out[n] = true;
        let mut parts = || {
            let b = glyf(n).and_then(|(a, e)| data.get(a..e))?;
            let mut at = 10;
            while i16_at(b, 0)? < 0 {
                let flags = u16_at(b, at)?;
                todo.push(u16_at(b, at + 2)?.into());
                at += if flags & 1 != 0 { 8 } else { 6 } + if flags & 8 != 0 { 2 } else if flags & 0x40 != 0 { 4 } else if flags & 0x80 != 0 { 8 } else { 0 };
                if flags & 0x20 == 0 {
                    break;
                }
            }
            Some(())
        };
        parts();
    }
    out
}
/// A table that says which glyph each of these characters has.
pub fn cmap(letters: &[(u32, u16)]) -> Vec<u8> {
    let mut out = Vec::new();
    [0u16, 1, 3, 10, 0, 12, 12, 0].iter().for_each(|v| out.extend(v.to_be_bytes()));
    [16 + 12 * letters.len() as u32, 0, letters.len() as u32].iter().for_each(|v| out.extend(v.to_be_bytes()));
    for (c, g) in letters {
        [*c, *c, u32::from(*g)].iter().for_each(|v| out.extend(v.to_be_bytes()));
    }
    out
}

/// The glyph of each of these characters that the font has.
pub fn letters(tables: &[Table], characters: impl Iterator<Item = u32>) -> Option<Vec<(u32, u16)>> {
    let needed = |t: &&Table| matches!(&t.0, b"head" | b"hhea" | b"maxp" | b"cmap" | b"hmtx");
    let mut own: Vec<Table> = tables.iter().filter(needed).cloned().collect();
    // The lines of the glyphs are not asked for, and can have many MB.
    let of = |name: &[u8; 4], at| tables.iter().find(|t| &t.0 == name).and_then(|t| u16_at(&t.1, at));
    own.extend([(*b"glyf", Vec::new()), (*b"loca", vec![0; (usize::from(of(b"maxp", 4)?) + 1) * if of(b"head", 50)? == 0 { 2 } else { 4 }])]);
    let font = libfont::Font::parse(&crate::woff::build(own)?).ok()?;
    Some(characters.map(|c| (c, font.glyph_for(c))).filter(|l| l.1 != 0).collect())
}

/// The tables of the plain font with these letters. The rest of its glyphs are empty. If ONLY some are drawn, the others
/// have no more than their width.
pub fn vary(mut tables: Vec<Table>, want: Want, letters: &[(u32, u16)], only: Option<&crate::Letters>) -> Option<Vec<Table>> {
    let of = |name: &[u8; 4]| tables.iter().find(|t| &t.0 == name).map(|t| &*t.1);
    let at = place(of(b"fvar")?, of(b"avar"), want)?;
    let (gvar, glyf, loca, hmtx) = (of(b"gvar")?, of(b"glyf")?, of(b"loca")?, of(b"hmtx")?);
    let count = u16_at(of(b"maxp")?, 4)? as usize;
    let long = u16_at(of(b"head")?, 50)? != 0;
    let wide = (u16_at(of(b"hhea")?, 34)? as usize).max(1);
    let more = of(b"trak").and_then(|t| track(t, want.size)).unwrap_or(0.0);
    let offset = |n: usize| if long { u32_at(loca, 4 * n) } else { Some(u16_at(loca, 2 * n)? as usize * 2) };
    let all = used(count, |n| Some((offset(n)?, offset(n + 1)?)), glyf, letters);
    let drawn = only.map(|o| {
        let some: Vec<(u32, u16)> = letters.iter().filter(|l| o.has(l.0)).copied().collect();
        used(count, |n| Some((offset(n)?, offset(n + 1)?)), glyf, &some)
    });
    let one = |n: usize| -> Option<(Vec<u8>, f32, f32)> {
        let was = f32::from(u16_at(hmtx, 4 * n.min(wide - 1))?);
        let b = glyf.get(offset(n)?..offset(n + 1)?)?;
        let plain = at.iter().all(|v| *v == 0.0);
        if drawn.as_ref().is_some_and(|d| !d[n]) {
            return Some((Vec::new(), was, if plain { 0.0 } else { size(b).or(b.is_empty().then_some(0)).and_then(|count| wider(gvar, n, &at, count)).unwrap_or(0.0) }));
        }
        let (bytes, grown) = if plain {
            (b.to_vec(), 0.0)
        } else if b.is_empty() {
            let xs = [0.0, was, 0.0, 0.0];
            (Vec::new(), moves(gvar, n, &at, [&xs, &[0.0; 4]], &[]).map_or(0.0, |m| m[0][1] - m[0][0]))
        } else {
            glyph(b, was, gvar, n, &at).unwrap_or_else(|| (b.to_vec(), 0.0))
        };
        Some((bytes, was, grown))
    };
    // Each glyph is made by itself, so all processors can do some of them.
    let wanted: Vec<usize> = (0..count).filter(|n| all[*n]).collect();
    let hands = std::thread::available_parallelism().map_or(1, usize::from).min(8).min(wanted.len().div_ceil(64)).max(1);
    let made: Vec<Option<(Vec<u8>, f32, f32)>> = std::thread::scope(|s| {
        let one = &one;
        let parts: Vec<_> = wanted.chunks(wanted.len().div_ceil(hands).max(1)).map(|some| s.spawn(move || some.iter().map(|n| one(*n)).collect::<Vec<_>>())).collect();
        parts.into_iter().map(std::thread::ScopedJoinHandle::join).collect::<Result<Vec<_>, _>>()
    }).ok()?.into_iter().flatten().collect();
    let (mut new, mut places, mut widths) = (Vec::new(), Vec::with_capacity(4 * count + 4), Vec::with_capacity(4 * count));
    let mut made = made.into_iter();
    for n in 0..count {
        places.extend((new.len() as u32).to_be_bytes());
        if !all[n] {
            widths.extend([0; 4]);
            continue;
        }
        let (bytes, was, grown) = made.next()??;
        let left = if bytes.is_empty() { 0 } else { i16_at(&bytes, 2)? };
        // A mark has no width, and gets none.
        let now = if was == 0.0 { 0.0 } else { (was + grown + more).max(0.0) };
        widths.extend((now.round() as u16).to_be_bytes());
        widths.extend(left.to_be_bytes());
        new.extend(bytes);
        new.resize(new.len().next_multiple_of(2), 0);
    }
    places.extend((new.len() as u32).to_be_bytes());
    for (name, data) in &mut tables {
        match &*name {
            b"glyf" => *data = std::mem::take(&mut new),
            b"loca" => *data = std::mem::take(&mut places),
            b"cmap" => *data = cmap(letters),
            b"hmtx" => *data = std::mem::take(&mut widths),
            b"head" => data.get_mut(50..52)?.copy_from_slice(&[0, 1]),
            b"hhea" => data.get_mut(34..36)?.copy_from_slice(&(count as u16).to_be_bytes()),
            _ => {}
        }
    }
    tables.push((*PLACE, at.iter().flat_map(|v| ((v * 16384.0).round() as i16).to_be_bytes()).collect()));
    Some(tables)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tuple_counts_by_its_place() {
        assert_eq!(share(&[0.5, 0.0], &[1.0, 0.0], None), 0.5);
        assert_eq!(share(&[-0.5], &[1.0], None), 0.0);
        assert_eq!(share(&[0.75], &[0.5], Some((&[0.0], &[1.0]))), 0.5);
        assert_eq!(share(&[0.0], &[1.0], None), 0.0);
    }
    #[test]
    fn points_between_go_along() {
        // A line with its ends moved by 0 and 10: the middle one goes half as far, and the one beyond as far as the end.
        let mut m = [0.0, 0.0, 10.0, 0.0];
        fill(&mut m, &[true, false, true, false], &[0.0, 50.0, 100.0, 120.0], &[3]);
        assert_eq!(m, [0.0, 5.0, 10.0, 10.0]);
    }
    #[test]
    fn numbers_in_runs() {
        assert_eq!(points(&[3, 2, 1, 2, 3], 0), Some((Some(vec![1, 3, 6]), 5)));
        assert_eq!(steps(&[0x81, 0x40, 1, 0, 0x01, 5, 0xff], 0, 5), Some((vec![0.0, 0.0, 256.0, 5.0, -1.0], 7)));
    }
}
