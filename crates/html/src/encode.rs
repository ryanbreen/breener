//! Text into bytes, after the Encoding Standard, for what a form sends. A character that the encoding does not have
//! becomes its number between `&#` and `;`, as the standard says for forms.

use crate::encoding::{tables, Encoding, HOLE};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Where each character of each index stands.
fn places(name: &str) -> Option<&'static HashMap<char, u16>> {
    static ALL: OnceLock<HashMap<&'static str, OnceLock<HashMap<char, u16>>>> = OnceLock::new();
    let all = ALL.get_or_init(|| tables().indexes.keys().map(|k| (*k, OnceLock::new())).chain([("shift_jis", OnceLock::new())]).collect());
    let place = all.get(name)?;
    Some(place.get_or_init(|| {
        let index = tables().indexes.get(if name == "shift_jis" { "jis0208" } else { name });
        let mut out = HashMap::new();
        for (n, &c) in index.into_iter().flatten().enumerate() {
            let skipped = match name {
                // What only Hong Kong has is read and not written.
                "big5" => n < (0xa1 - 0x81) * 157,
                "shift_jis" => (8272..=8835).contains(&n),
                _ => false,
            };
            if c == HOLE || skipped {
                continue;
            }
            // The first place counts, and the last one for six characters of Big5.
            let last = name == "big5" && matches!(c, '\u{2550}' | '\u{255e}' | '\u{2561}' | '\u{256a}' | '\u{5341}' | '\u{5345}');
            if last {
                out.insert(c, n as u16);
            } else {
                out.entry(c).or_insert(n as u16);
            }
        }
        out
    }))
}
fn pair(name: &str, c: char, row: usize, bytes: impl Fn(usize, usize) -> [u8; 2]) -> Option<Vec<u8>> {
    let n = usize::from(*places(name)?.get(&c)?);
    Some(bytes(n / row, n % row).to_vec())
}
/// Half a width of Japanese, for the encodings that have one byte for it.
fn half(c: char) -> Option<u8> {
    ('\u{ff61}'..='\u{ff9f}').contains(&c).then(|| (c as u32 - 0xff61) as u8 + 0xa1)
}

impl Encoding {
    /// The encoding that a form is sent with from a page with this one.
    pub fn to_send(self) -> Self {
        if matches!(self, Self::Utf16Le | Self::Utf16Be | Self::Replacement) { Self::Utf8 } else { self }
    }
    /// Its name in the standard.
    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
            Self::Single(own) => tables().labels.values().find(|n| n.eq_ignore_ascii_case(own)).copied().unwrap_or(own),
            Self::Gbk => "GBK",
            Self::Gb18030 => "gb18030",
            Self::Big5 => "Big5",
            Self::EucJp => "EUC-JP",
            Self::Iso2022Jp => "ISO-2022-JP",
            Self::ShiftJis => "Shift_JIS",
            Self::EucKr => "EUC-KR",
            Self::XUserDefined => "x-user-defined",
            Self::Replacement => "replacement",
        }
    }
    fn one(self, c: char) -> Option<Vec<u8>> {
        if c.is_ascii() {
            return Some(vec![c as u8]);
        }
        let code = c as u32;
        match self {
            Self::Single(name) => places(name)?.get(&c).map(|n| vec![0x80 + *n as u8]),
            Self::XUserDefined => (0xf780..=0xf7ff).contains(&code).then(|| vec![(code - 0xf780) as u8 + 0x80]),
            Self::Big5 => pair("big5", c, 157, |a, b| [a as u8 + 0x81, b as u8 + if b < 0x3f { 0x40 } else { 0x62 }]),
            Self::EucKr => pair("euc-kr", c, 190, |a, b| [a as u8 + 0x81, b as u8 + 0x41]),
            Self::EucJp | Self::ShiftJis if matches!(c, '\u{a5}' | '\u{203e}') => Some(vec![if c == '\u{a5}' { 0x5c } else { 0x7e }]),
            Self::EucJp => match half(c) {
                Some(b) => Some(vec![0x8e, b]),
                None => pair("jis0208", if c == '\u{2212}' { '\u{ff0d}' } else { c }, 94, |a, b| [a as u8 + 0xa1, b as u8 + 0xa1]),
            },
            Self::ShiftJis => match half(c) {
                _ if c == '\u{80}' => Some(vec![0x80]),
                Some(b) => Some(vec![b]),
                None => pair("shift_jis", if c == '\u{2212}' { '\u{ff0d}' } else { c }, 188, |a, b| [a as u8 + if a < 0x1f { 0x81 } else { 0xc1 }, b as u8 + if b < 0x3f { 0x40 } else { 0x41 }]),
            },
            Self::Gbk | Self::Gb18030 => {
                match c {
                    '\u{e5e5}' => return None,
                    '\u{20ac}' if self == Self::Gbk => return Some(vec![0x80]),
                    _ => {}
                }
                let two = pair("gb18030", c, 190, |a, b| [a as u8 + 0x81, b as u8 + if b < 0x3f { 0x40 } else { 0x41 }]);
                if two.is_some() || self == Self::Gbk {
                    return two;
                }
                let ranges = &tables().ranges;
                let n = match c {
                    '\u{e7c7}' => 7457,
                    _ => ranges.iter().rfind(|r| r.1 <= code).map(|r| r.0 + code - r.1)?,
                };
                Some(vec![(n / 12600) as u8 + 0x81, (n / 1260 % 10) as u8 + 0x30, (n / 10 % 126) as u8 + 0x81, (n % 10) as u8 + 0x30])
            }
            _ => Some(c.encode_utf8(&mut [0; 4]).as_bytes().to_vec()),
        }
    }
    pub fn encode(self, text: &str) -> Vec<u8> {
        match self.to_send() {
            Self::Utf8 => text.as_bytes().to_vec(),
            Self::Iso2022Jp => iso_2022_jp(text),
            own => {
                let mut out = Vec::with_capacity(text.len());
                for c in text.chars() {
                    match own.one(c) {
                        Some(b) => out.extend(b),
                        None => out.extend(format!("&#{};", c as u32).bytes()),
                    }
                }
                out
            }
        }
    }
}

fn iso_2022_jp(text: &str) -> Vec<u8> {
    #[derive(Clone, Copy, PartialEq)]
    enum Set {
        Ascii,
        Roman,
        Two,
    }
    // Half widths become whole ones (the index of ISO-2022-JP for katakana).
    const WIDE: [char; 63] = [
        '。', '「', '」', '、', '・', 'ヲ', 'ァ', 'ィ', 'ゥ', 'ェ', 'ォ', 'ャ', 'ュ', 'ョ', 'ッ', 'ー', 'ア', 'イ', 'ウ', 'エ', 'オ', 'カ', 'キ', 'ク', 'ケ', 'コ', 'サ', 'シ', 'ス', 'セ', 'ソ', 'タ', 'チ', 'ツ', 'テ', 'ト',
        'ナ', 'ニ', 'ヌ', 'ネ', 'ノ', 'ハ', 'ヒ', 'フ', 'ヘ', 'ホ', 'マ', 'ミ', 'ム', 'メ', 'モ', 'ヤ', 'ユ', 'ヨ', 'ラ', 'リ', 'ル', 'レ', 'ロ', 'ワ', 'ン', '゛', '゜',
    ];
    let mut out = Vec::new();
    let mut set = Set::Ascii;
    let to = |out: &mut Vec<u8>, set: &mut Set, want: Set| {
        if *set != want {
            out.extend(match want {
                Set::Ascii => b"\x1b(B",
                Set::Roman => b"\x1b(J",
                Set::Two => b"\x1b$B",
            });
            *set = want;
        }
    };
    for mut c in text.chars() {
        let number = |out: &mut Vec<u8>, set: &mut Set, c: char| {
            if *set == Set::Two {
                to(out, set, Set::Ascii);
            }
            out.extend(format!("&#{};", c as u32).bytes());
        };
        if matches!(c, '\u{e}' | '\u{f}' | '\u{1b}') {
            number(&mut out, &mut set, '\u{fffd}');
            continue;
        }
        if c.is_ascii() {
            if set == Set::Two || set == Set::Roman && matches!(c, '\\' | '~') {
                to(&mut out, &mut set, Set::Ascii);
            }
            out.push(c as u8);
            continue;
        }
        if matches!(c, '\u{a5}' | '\u{203e}') {
            to(&mut out, &mut set, Set::Roman);
            out.push(if c == '\u{a5}' { 0x5c } else { 0x7e });
            continue;
        }
        if c == '\u{2212}' {
            c = '\u{ff0d}';
        }
        if let Some(n) = half(c) {
            c = WIDE[usize::from(n - 0xa1)];
        }
        match pair("jis0208", c, 94, |a, b| [a as u8 + 0x21, b as u8 + 0x21]) {
            Some(b) => {
                to(&mut out, &mut set, Set::Two);
                out.extend(b);
            }
            None => number(&mut out, &mut set, c),
        }
    }
    to(&mut out, &mut set, Set::Ascii);
    out
}

#[test]
fn what_is_written_reads_the_same() {
    use crate::encoding::Decoder;
    for (label, text) in [
        ("latin1", "café €"), ("sjis", "日本ｱ表"), ("euc-jp", "日本ｱ"), ("iso-2022-jp", "a日本b"), ("gbk", "中文€"), ("gb18030", "中文€\u{1f4a9}\u{e7c7}ß"), ("big5", "中文十"), ("euc-kr", "한글"),
        ("koi8-r", "ПР"), ("utf-16", "a\u{1f4a9}"), ("x-user-defined", "\u{f7ff}"), ("windows-1251", "Привет"),
    ] {
        let e = Encoding::of(label).unwrap().to_send();
        assert_eq!(Decoder::new(e).decode(&e.encode(text), true), text, "{label}");
        assert!(Encoding::of(e.name()).is_some_and(|o| o == e), "{label}");
    }
    assert_eq!(Encoding::of("latin1").unwrap().encode("日"), b"&#26085;");
    assert_eq!(Encoding::of("gbk").unwrap().encode("€\u{1f4a9}"), b"\x80&#128169;");
    assert_eq!(Encoding::of("iso-2022-jp").unwrap().encode("¥ｱ"), b"\x1b(J\x5c\x1b$B%\"\x1b(B");
    // Each character that an index has comes back, or has another place with the same one.
    for name in ["big5", "euc-kr", "gbk", "sjis", "euc-jp"] {
        let e = Encoding::of(name).unwrap();
        let index = match name { "gbk" => "gb18030", "sjis" | "euc-jp" => "jis0208", n => n };
        for c in tables().indexes[index].iter().filter(|c| **c != HOLE) {
            let b = e.encode(&c.to_string());
            if !b.starts_with(b"&#") {
                assert_eq!(Decoder::new(e).decode(&b, true), c.to_string(), "{name}");
            }
        }
    }
}
