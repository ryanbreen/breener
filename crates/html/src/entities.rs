//! The named character references, and what the numbers of old pages mean.

use std::collections::HashMap;
use std::sync::OnceLock;

/// The length of the longest name, without its semicolon.
pub const LONGEST: usize = 32;

fn table() -> &'static HashMap<&'static str, String> {
    static TABLE: OnceLock<HashMap<&'static str, String>> = OnceLock::new();
    TABLE.get_or_init(|| {
        include_str!("entities.txt").lines().filter_map(|line| {
            let (name, codes) = line.split_once(' ')?;
            let text = codes.split(' ').filter_map(|c| char::from_u32(u32::from_str_radix(c, 16).ok()?)).collect();
            Some((name, text))
        }).collect()
    })
}

/// The longest name that TEXT starts with: its length and what it stands for.
pub fn find(text: &str) -> Option<(usize, &'static str)> {
    let table = table();
    (2..=text.len()).rev().find_map(|n| Some((n, table.get(text.get(..n)?)?.as_str())))
}

/// The character of a number, where old pages mean Windows's table by 128 to 159.
pub fn number(n: u32) -> char {
    const OLD: [u16; 32] = [
        0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039, 0x152, 0x8d, 0x17d, 0x8f,
        0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc, 0x2122, 0x161, 0x203a, 0x153, 0x9d, 0x17e, 0x178,
    ];
    let n = match n {
        0 => 0xfffd,
        0x80..=0x9f => OLD[n as usize - 0x80].into(),
        n => n,
    };
    char::from_u32(n).unwrap_or('\u{fffd}')
}
