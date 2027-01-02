//! Bytes into text, after the Encoding Standard, and how a page's encoding is found (section 13.2.3 of HTML).

use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    /// One byte for a character. The name is that of its index.
    Single(&'static str),
    Gb18030,
    Big5,
    EucJp,
    Iso2022Jp,
    ShiftJis,
    EucKr,
    XUserDefined,
    Replacement,
}

struct Tables {
    labels: HashMap<&'static str, &'static str>,
    indexes: HashMap<&'static str, Vec<char>>,
    ranges: Vec<(u32, u32)>,
}
/// What an index has where it has no character.
const HOLE: char = '\u{ffff}';

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut indexes = HashMap::new();
        let mut ranges = Vec::new();
        for line in include_str!("indexes.txt").split('\n') {
            let Some((name, text)) = line.split_once('\t') else { continue };
            if name == "gb18030-ranges" {
                let number = |t| u32::from_str_radix(t, 16).unwrap_or(0);
                ranges = text.split(' ').filter_map(|pair| pair.split_once(':')).map(|(p, c)| (number(p), number(c))).collect();
            } else {
                indexes.insert(name, text.chars().collect());
            }
        }
        Tables { labels: include_str!("labels.txt").lines().filter_map(|l| l.split_once('\t')).collect(), indexes, ranges }
    })
}
fn index(name: &str, pointer: usize) -> Option<char> {
    tables().indexes.get(name)?.get(pointer).copied().filter(|&c| c != HOLE)
}

impl Encoding {
    /// The encoding of a label, such as `latin1`.
    pub fn of(label: &str) -> Option<Self> {
        let label = label.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\x0c' | '\r')).to_ascii_lowercase();
        let (_, &name) = tables().labels.get_key_value(label.as_str())?;
        Some(match name {
            "UTF-8" => Self::Utf8,
            "UTF-16LE" => Self::Utf16Le,
            "UTF-16BE" => Self::Utf16Be,
            "GBK" | "gb18030" => Self::Gb18030,
            "Big5" => Self::Big5,
            "EUC-JP" => Self::EucJp,
            "ISO-2022-JP" => Self::Iso2022Jp,
            "Shift_JIS" => Self::ShiftJis,
            "EUC-KR" => Self::EucKr,
            "x-user-defined" => Self::XUserDefined,
            "replacement" => Self::Replacement,
            "ISO-8859-8-I" => Self::Single("iso-8859-8"),
            name => Self::Single(tables().indexes.keys().find(|k| k.eq_ignore_ascii_case(name))?),
        })
    }

    /// The name that scripts see.
    pub fn title(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
            Self::Single(index) => tables().labels.values().find(|n| n.eq_ignore_ascii_case(index)).copied().unwrap_or(index),
            Self::Gb18030 => "GBK",
            Self::Big5 => "Big5",
            Self::EucJp => "EUC-JP",
            Self::Iso2022Jp => "ISO-2022-JP",
            Self::ShiftJis => "Shift_JIS",
            Self::EucKr => "EUC-KR",
            Self::XUserDefined => "x-user-defined",
            Self::Replacement => "replacement",
        }
    }
    /// The name of the encoding that a label stands for.
    pub fn name(label: &str) -> Option<&'static str> {
        let label = label.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\x0c' | '\r')).to_ascii_lowercase();
        tables().labels.get(label.as_str()).copied()
    }

    /// The encoding of a style sheet (CSS Syntax, section 3.2): by its first bytes, by what came with it, by its own first
    /// rule, and by what the page says of it.
    pub fn of_sheet(bytes: &[u8], charset: Option<&str>, page: Option<Self>) -> Self {
        if let [0xef, 0xbb, 0xbf, ..] | [0xfe, 0xff, ..] | [0xff, 0xfe, ..] = bytes {
            return Self::sniff(bytes, None);
        }
        let own = || {
            let rest = bytes.strip_prefix(b"@charset \"")?;
            let end = rest.iter().take(100).position(|b| *b == b'"')?;
            let name = std::str::from_utf8(&rest[..end]).ok().filter(|_| rest.get(end + 1) == Some(&b';'))?;
            // Whoever can read these bytes one by one does not read UTF-16.
            Self::of(name).map(|e| if matches!(e, Self::Utf16Be | Self::Utf16Le) { Self::Utf8 } else { e })
        };
        charset.and_then(Self::of).or_else(own).or(page).unwrap_or(Self::Utf8)
    }

    /// The encoding of a page by its first bytes, by what came with it, and by what it says itself.
    pub fn sniff(bytes: &[u8], charset: Option<&str>) -> Self {
        match bytes {
            [0xef, 0xbb, 0xbf, ..] => return Self::Utf8,
            [0xfe, 0xff, ..] => return Self::Utf16Be,
            [0xff, 0xfe, ..] => return Self::Utf16Le,
            _ => {}
        }
        if let Some(known) = charset.and_then(Self::of) {
            return known;
        }
        match bytes {
            [b'<', 0, b'?', 0, b'x', 0, ..] => return Self::Utf16Le,
            [0, b'<', 0, b'?', 0, b'x', ..] => return Self::Utf16Be,
            _ => {}
        }
        if let Some(said) = prescan(&bytes[..bytes.len().min(1024)]) {
            return said;
        }
        // Nobody says anything. What is good UTF-8 and has letters beyond ASCII is hardly anything else.
        let most = &bytes[..bytes.len().min(1 << 16)];
        let good = match std::str::from_utf8(most) {
            Ok(_) => true,
            Err(e) => e.error_len().is_none(),
        };
        if good && !most.is_ascii() { Self::Utf8 } else { Self::Single("windows-1252") }
    }
}

/// The encoding that a `meta` in the first bytes names (section 13.2.3.3).
fn prescan(bytes: &[u8]) -> Option<Encoding> {
    let mut at = 0;
    let blank = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\x0c' | b'\r');
    while at < bytes.len() {
        let rest = &bytes[at..];
        if rest.starts_with(b"<!--") {
            at += 2 + rest[2..].windows(3).position(|w| w == b"-->")? + 3;
            continue;
        }
        let meta = rest.len() > 5 && rest[..5].eq_ignore_ascii_case(b"<meta") && (blank(rest[5]) || rest[5] == b'/');
        let tag = rest[0] == b'<' && rest.get(if rest.get(1) == Some(&b'/') { 2 } else { 1 }).is_some_and(u8::is_ascii_alphabetic);
        if !meta && !tag {
            at += match rest {
                [b'<', b'!' | b'/' | b'?', ..] => rest.iter().position(|&b| b == b'>')? + 1,
                _ => 1,
            };
            continue;
        }
        if meta {
            at += 5;
        } else {
            at += rest.iter().position(|&b| blank(b) || b == b'>')?;
        }
        let (mut seen, mut pragma, mut need, mut found) = (Vec::new(), false, None, None);
        while let Some((name, value)) = attribute(bytes, &mut at) {
            if seen.contains(&name) {
                continue;
            }
            match &*name {
                "http-equiv" => pragma |= value == "content-type",
                "content" if found.is_none() => {
                    if let Some(said) = from_content(&value).and_then(|label| Encoding::of(&label)) {
                        (found, need) = (Some(said), Some(true));
                    }
                }
                "charset" => (found, need) = (Encoding::of(&value), Some(false)),
                _ => {}
            }
            seen.push(name);
        }
        if meta && (need == Some(false) || need == Some(true) && pragma) {
            if let Some(found) = found {
                return Some(match found {
                    Encoding::Utf16Be | Encoding::Utf16Le => Encoding::Utf8,
                    Encoding::XUserDefined => Encoding::Single("windows-1252"),
                    found => found,
                });
            }
        }
        at += 1;
    }
    None
}

fn attribute(bytes: &[u8], at: &mut usize) -> Option<(String, String)> {
    let blank = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\x0c' | b'\r');
    let lower = |b: &[u8]| b.iter().map(|b| b.to_ascii_lowercase() as char).collect::<String>();
    while bytes.get(*at).is_some_and(|&b| blank(b) || b == b'/') {
        *at += 1;
    }
    if *bytes.get(*at)? == b'>' {
        return None;
    }
    let start = *at;
    *at += 1;
    while !matches!(bytes.get(*at)?, b'=' | b'/' | b'>') && !blank(bytes[*at]) {
        *at += 1;
    }
    let name = lower(&bytes[start..*at]);
    while blank(*bytes.get(*at)?) {
        *at += 1;
    }
    if bytes[*at] != b'=' {
        return Some((name, String::new()));
    }
    *at += 1;
    while blank(*bytes.get(*at)?) {
        *at += 1;
    }
    let quote = bytes[*at];
    if matches!(quote, b'"' | b'\'') {
        let start = *at + 1;
        let end = start + bytes[start..].iter().position(|&b| b == quote)?;
        *at = end + 1;
        return Some((name, lower(&bytes[start..end])));
    }
    let start = *at;
    while !(blank(*bytes.get(*at)?) || bytes[*at] == b'>') {
        *at += 1;
    }
    Some((name, lower(&bytes[start..*at])))
}

/// The label in a text such as `text/html; charset=utf-8`.
pub fn from_content(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    loop {
        from += lower[from..].find("charset")? + 7;
        let rest = lower[from..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else { continue };
        let rest = rest.trim_start();
        return match rest.chars().next()? {
            q @ ('"' | '\'') => rest[1..].find(q).map(|end| rest[1..=end].to_owned()),
            _ => Some(rest.split(|c: char| c.is_ascii_whitespace() || c == ';').next()?.to_owned()),
        };
    }
}

/// Bytes that arrive in parts, and the text that they are.
pub struct Decoder {
    encoding: Encoding,
    /// Bytes of a character whose end is not there yet.
    held: Vec<u8>,
    first: bool,
    /// What ISO-2022-JP is in now: 0 ASCII, 1 Roman, 2 Katakana, 3 two bytes.
    shift: u8,
    /// An escape came last there, and no character after it.
    just: bool,
}

/// What a few bytes are.
enum Got {
    /// A character, and how many bytes it has.
    Char(char, usize),
    /// Two of them.
    Pair([char; 2], usize),
    /// Nothing that is text, but these bytes are done with.
    Skip(usize),
    Bad(usize),
    /// The rest is not there.
    More,
}

impl Decoder {
    pub fn new(encoding: Encoding) -> Self {
        Self { encoding, held: Vec::new(), first: true, shift: 0, just: false }
    }

    /// The text of these bytes. LAST says that no more come.
    pub fn decode(&mut self, part: &[u8], last: bool) -> String {
        let joined;
        let mut bytes = if self.held.is_empty() { part } else {
            self.held.extend_from_slice(part);
            joined = std::mem::take(&mut self.held);
            &joined[..]
        };
        if self.first {
            let mark: &[u8] = match self.encoding {
                Encoding::Utf8 => &[0xef, 0xbb, 0xbf],
                Encoding::Utf16Be => &[0xfe, 0xff],
                Encoding::Utf16Le => &[0xff, 0xfe],
                _ => &[],
            };
            if !last && bytes.len() < mark.len() {
                self.held = bytes.to_vec();
                return String::new();
            }
            bytes = bytes.strip_prefix(mark).unwrap_or(bytes);
            self.first = false;
        }
        let mut out = String::with_capacity(bytes.len());
        if self.encoding == Encoding::Utf8 {
            self.utf8(bytes, last, &mut out);
            return out;
        }
        if self.encoding == Encoding::Replacement {
            // One sign for the whole, however long it is.
            if !bytes.is_empty() && self.shift == 0 {
                self.shift = 1;
                out.push('\u{fffd}');
            }
            return out;
        }
        let mut at = 0;
        while at < bytes.len() {
            let (got, n) = match self.step(&bytes[at..]) {
                Got::Char(c, n) => (c, n),
                Got::Pair([a, b], n) => {
                    out.push(a);
                    (b, n)
                }
                Got::Skip(n) => {
                    at += n;
                    continue;
                }
                Got::Bad(n) => ('\u{fffd}', n),
                Got::More if last => ('\u{fffd}', bytes.len() - at),
                Got::More => {
                    self.held = bytes[at..].to_vec();
                    break;
                }
            };
            out.push(got);
            at += n;
        }
        out
    }

    fn utf8(&mut self, mut bytes: &[u8], last: bool, out: &mut String) {
        loop {
            match std::str::from_utf8(bytes) {
                Ok(text) => return out.push_str(text),
                Err(e) => {
                    let (good, rest) = bytes.split_at(e.valid_up_to());
                    out.push_str(std::str::from_utf8(good).unwrap_or(""));
                    match e.error_len() {
                        Some(n) => {
                            out.push('\u{fffd}');
                            bytes = &rest[n..];
                        }
                        None if last => return out.push('\u{fffd}'),
                        None => return self.held = rest.to_vec(),
                    }
                }
            }
        }
    }

    fn step(&mut self, b: &[u8]) -> Got {
        let one = b[0];
        let two = b.get(1).copied();
        // A second byte that is ASCII stays when the two are nothing.
        let bad = |second: u8| Got::Bad(if second < 0x80 { 1 } else { 2 });
        match self.encoding {
            Encoding::Utf16Le | Encoding::Utf16Be => {
                let unit = |at: usize| {
                    let pair = [*b.get(at)?, *b.get(at + 1)?];
                    Some(if self.encoding == Encoding::Utf16Le { u16::from_le_bytes(pair) } else { u16::from_be_bytes(pair) })
                };
                let Some(high) = unit(0) else { return Got::More };
                match high {
                    0xd800..=0xdbff => match unit(2) {
                        None => Got::More,
                        Some(low @ 0xdc00..=0xdfff) => {
                            let code = 0x10000 + ((u32::from(high) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
                            Got::Char(char::from_u32(code).unwrap_or('\u{fffd}'), 4)
                        }
                        Some(_) => Got::Bad(2),
                    },
                    _ => char::from_u32(high.into()).map_or(Got::Bad(2), |c| Got::Char(c, 2)),
                }
            }
            Encoding::Iso2022Jp => self.iso_2022_jp(b),
            _ if one < 0x80 => Got::Char(one as char, 1),
            Encoding::Single(name) => index(name, one as usize - 0x80).map_or(Got::Bad(1), |c| Got::Char(c, 1)),
            Encoding::XUserDefined => Got::Char(char::from_u32(0xf780 + u32::from(one) - 0x80).unwrap_or('\u{fffd}'), 1),
            Encoding::ShiftJis => match one {
                0x80 => Got::Char('\u{80}', 1),
                0xa1..=0xdf => Got::Char(char::from_u32(0xff61 + u32::from(one) - 0xa1).unwrap_or('\u{fffd}'), 1),
                0x81..=0x9f | 0xe0..=0xfc => {
                    let Some(second) = two else { return Got::More };
                    if !matches!(second, 0x40..=0x7e | 0x80..=0xfc) {
                        return bad(second);
                    }
                    let lead = one as usize - if one < 0xa0 { 0x81 } else { 0xc1 };
                    let pointer = lead * 188 + second as usize - if second < 0x7f { 0x40 } else { 0x41 };
                    if (8836..=10715).contains(&pointer) {
                        return Got::Char(char::from_u32(0xe000 - 8836 + pointer as u32).unwrap_or('\u{fffd}'), 2);
                    }
                    index("jis0208", pointer).map_or_else(|| bad(second), |c| Got::Char(c, 2))
                }
                _ => Got::Bad(1),
            },
            Encoding::EucJp => match (one, two) {
                (0x8e | 0x8f | 0xa1..=0xfe, None) => Got::More,
                (0x8e, Some(second @ 0xa1..=0xdf)) => Got::Char(char::from_u32(0xff61 + u32::from(second) - 0xa1).unwrap_or('\u{fffd}'), 2),
                (0x8f, Some(second @ 0xa1..=0xfe)) => match b.get(2) {
                    None => Got::More,
                    Some(&third @ 0xa1..=0xfe) => {
                        index("jis0212", (second as usize - 0xa1) * 94 + third as usize - 0xa1).map_or(Got::Bad(3), |c| Got::Char(c, 3))
                    }
                    Some(&third) => Got::Bad(if third < 0x80 { 2 } else { 3 }),
                },
                (0xa1..=0xfe, Some(second @ 0xa1..=0xfe)) => {
                    index("jis0208", (one as usize - 0xa1) * 94 + second as usize - 0xa1).map_or(Got::Bad(2), |c| Got::Char(c, 2))
                }
                (0x8e | 0x8f | 0xa1..=0xfe, Some(second)) => bad(second),
                _ => Got::Bad(1),
            },
            Encoding::EucKr => match (one, two) {
                (0x81..=0xfe, None) => Got::More,
                (0x81..=0xfe, Some(second)) => {
                    let pointer = (0x41..=0xfe).contains(&second).then(|| (one as usize - 0x81) * 190 + second as usize - 0x41);
                    pointer.and_then(|p| index("euc-kr", p)).map_or_else(|| bad(second), |c| Got::Char(c, 2))
                }
                _ => Got::Bad(1),
            },
            Encoding::Big5 => match (one, two) {
                (0x81..=0xfe, None) => Got::More,
                (0x81..=0xfe, Some(second)) => {
                    if !matches!(second, 0x40..=0x7e | 0xa1..=0xfe) {
                        return bad(second);
                    }
                    let pointer = (one as usize - 0x81) * 157 + second as usize - if second < 0x7f { 0x40 } else { 0x62 };
                    match pointer {
                        1133 => Got::Pair(['\u{ca}', '\u{304}'], 2),
                        1135 => Got::Pair(['\u{ca}', '\u{30c}'], 2),
                        1164 => Got::Pair(['\u{ea}', '\u{304}'], 2),
                        1166 => Got::Pair(['\u{ea}', '\u{30c}'], 2),
                        _ => index("big5", pointer).map_or_else(|| bad(second), |c| Got::Char(c, 2)),
                    }
                }
                _ => Got::Bad(1),
            },
            Encoding::Gb18030 => match (one, two) {
                (0x80, _) => Got::Char('\u{20ac}', 1),
                (0xff, _) => Got::Bad(1),
                (_, None) => Got::More,
                (_, Some(second @ 0x30..=0x39)) => match (b.get(2), b.get(3)) {
                    (None, _) | (Some(0x81..=0xfe), None) => Got::More,
                    (Some(&third @ 0x81..=0xfe), Some(&fourth @ 0x30..=0x39)) => {
                        let pointer = (((u32::from(one) - 0x81) * 10 + u32::from(second) - 0x30) * 126 + u32::from(third) - 0x81) * 10 + u32::from(fourth) - 0x30;
                        gb_range(pointer).map_or(Got::Bad(1), |c| Got::Char(c, 4))
                    }
                    _ => Got::Bad(1),
                },
                (_, Some(second)) => {
                    let pointer = matches!(second, 0x40..=0x7e | 0x80..=0xfe)
                        .then(|| (one as usize - 0x81) * 190 + second as usize - if second < 0x7f { 0x40 } else { 0x41 });
                    pointer.and_then(|p| index("gb18030", p)).map_or_else(|| bad(second), |c| Got::Char(c, 2))
                }
            },
            Encoding::Utf8 | Encoding::Replacement => Got::Bad(1),
        }
    }

    fn iso_2022_jp(&mut self, b: &[u8]) -> Got {
        if b[0] == 0x1b {
            let Some(&second) = b.get(1) else { return Got::More };
            let Some(&third) = b.get(2) else { return if matches!(second, b'(' | b'$') { Got::More } else { Got::Bad(1) } };
            let shift = match (second, third) {
                (b'(', b'B') => 0,
                (b'(', b'J') => 1,
                (b'(', b'I') => 2,
                (b'$', b'@' | b'B') => 3,
                _ => return Got::Bad(1),
            };
            self.shift = shift;
            // Two escapes in a row hide something.
            return if std::mem::replace(&mut self.just, true) { Got::Bad(3) } else { Got::Skip(3) };
        }
        self.just = false;
        match (self.shift, b[0]) {
            (0 | 1, 0x0e | 0x0f | 0x80..) => Got::Bad(1),
            (1, 0x5c) => Got::Char('\u{a5}', 1),
            (1, 0x7e) => Got::Char('\u{203e}', 1),
            (0 | 1, one) => Got::Char(one as char, 1),
            (2, one @ 0x21..=0x5f) => Got::Char(char::from_u32(0xff61 + u32::from(one) - 0x21).unwrap_or('\u{fffd}'), 1),
            (3, one @ 0x21..=0x7e) => match b.get(1) {
                None => Got::More,
                Some(&0x1b) => Got::Bad(1),
                Some(&second @ 0x21..=0x7e) => {
                    index("jis0208", (one as usize - 0x21) * 94 + second as usize - 0x21).map_or(Got::Bad(2), |c| Got::Char(c, 2))
                }
                Some(_) => Got::Bad(2),
            },
            _ => Got::Bad(1),
        }
    }
}

fn gb_range(pointer: u32) -> Option<char> {
    if (39420..189_000).contains(&pointer) || pointer > 1_237_575 {
        return None;
    }
    if pointer == 7457 {
        return Some('\u{e7c7}');
    }
    let ranges = &tables().ranges;
    let at = ranges.partition_point(|r| r.0 <= pointer).checked_sub(1)?;
    char::from_u32(ranges[at].1 + pointer - ranges[at].0)
}

/// The text of a whole file, with the label that came with it, if any.
pub fn decode(bytes: &[u8], charset: Option<&str>) -> String {
    Decoder::new(Encoding::sniff(bytes, charset)).decode(bytes, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(label: &str, bytes: &[u8]) -> String {
        let encoding = Encoding::of(label).unwrap();
        let whole = Decoder::new(encoding).decode(bytes, true);
        let mut slow = Decoder::new(encoding);
        let mut parts: String = bytes.iter().map(|b| slow.decode(&[*b], false)).collect();
        parts += &slow.decode(&[], true);
        // What a page sends in parts reads like the whole, but for a last character without its end.
        if !whole.ends_with('\u{fffd}') {
            assert_eq!(whole, parts, "{label}");
        }
        whole
    }

    #[test]
    fn each_kind_of_encoding_reads_its_text() {
        assert_eq!(read("latin1", b"caf\xe9 \x80"), "café €");
        assert_eq!(read("sjis", b"\x93\xfa\x96\x7b\xb1"), "日本ｱ");
        assert_eq!(read("euc-jp", b"\xc6\xfc\xcb\xdc"), "日本");
        assert_eq!(read("iso-2022-jp", b"\x1b$BF|K\\\x1b(B."), "日本.");
        assert_eq!(read("gbk", b"\xd6\xd0\xce\xc4"), "中文");
        assert_eq!(read("gb18030", b"\x81\x30\x81\x30\x94\x39\xda\x33"), "\u{80}\u{1f4a9}");
        assert_eq!(read("big5", b"\xa4\xa4\xa4\xe5"), "中文");
        assert_eq!(read("euc-kr", b"\xc7\xd1\xb1\xdb"), "한글");
        assert_eq!(read("koi8-r", b"\xf0\xf2"), "ПР");
        assert_eq!(read("utf-16", b"a\0\x3d\xd8\xa9\xdc"), "a\u{1f4a9}");
        assert_eq!(read("utf-8", b"\xef\xbb\xbfa\xf0\x9f\x92\xa9\xff"), "a\u{1f4a9}\u{fffd}");
    }

    #[test]
    fn a_page_says_its_encoding() {
        for (page, label) in [
            (&b"<meta charset=koi8-r>"[..], "koi8-r"),
            (b"<!-- <meta charset=big5> --><meta http-equiv=Content-Type content='text/html; charset=\"sjis\"'>", "sjis"),
            (b"<p><meta content='text/html; charset=sjis'>", "windows-1252"),
            (b"<meta charset=utf-16>", "utf-8"),
            (b"caf\xc3\xa9", "utf-8"),
        ] {
            assert_eq!(Encoding::sniff(page, None), Encoding::of(label).unwrap(), "{label}");
        }
        assert_eq!(Encoding::sniff(b"<meta charset=big5>", Some("utf8")), Encoding::Utf8);
    }
}
