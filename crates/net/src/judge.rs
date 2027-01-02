//! Whether an answer of another site is what a page asked for. A page's process can be in the hands of whoever wrote the
//! page, so it gets nothing of another site but what a picture, a font, or a sheet of styles is by its type and its first
//! bytes, and never the text of a page. The Fetch standard has this as the blocking of opaque answers.

use crate::ask::Need;

/// How many bytes of room at the start of a text are looked at.
const MOST: usize = 1024;

/// None as long as more bytes are needed, which ENDS says will not come. STRICT says that the server wants its type to
/// be believed.
pub fn fits(need: &Need, kind: &str, strict: bool, start: &[u8], ends: bool) -> Option<bool> {
    let kind = kind.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    match need {
        Need::Page => Some(true),
        Need::Font => {
            if start.len() < 4 && !ends {
                return None;
            }
            Some([&b"wOFF"[..], b"wOF2", b"OTTO", b"true", b"ttcf", b"\0\x01\0\0"].iter().any(|m| start.starts_with(m)))
        }
        Need::Sheet if kind != "text/css" => Some(false),
        Need::Sheet => begins(start, ends, |t| !t.starts_with(b"<") || t.starts_with(b"<!--")),
        Need::Picture if kind == "image/svg+xml" => begins(start, ends, |t| t.starts_with(b"<") && !is_html(t)),
        Need::Picture => {
            if start.len() < 14 && !ends {
                return None;
            }
            let text = kind.starts_with("text/") || kind.ends_with("json") || kind.ends_with("xml");
            let webp = start.starts_with(b"RIFF") && start.get(8..14) == Some(b"WEBPVP");
            let picture = webp || [&b"\x89PNG\r\n\x1a\n"[..], b"\xff\xd8\xff", b"GIF87a", b"GIF89a"].iter().any(|m| start.starts_with(m));
            Some(picture && !(strict && text))
        }
    }
}
/// Look at a text behind its mark of order and the room before its first sign.
fn begins(start: &[u8], ends: bool, good: impl Fn(&[u8]) -> bool) -> Option<bool> {
    let text = start.strip_prefix(b"\xef\xbb\xbf").unwrap_or(start);
    let at = text.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(text.len());
    // So much that no name of a tag is cut.
    (ends || text.len() - at >= 16 || at > MOST).then(|| good(&text[at..]))
}
fn is_html(text: &[u8]) -> bool {
    [&b"<!doctype html"[..], b"<html", b"<head", b"<body", b"<script"].iter().any(|t| text.get(..t.len()).is_some_and(|s| s.eq_ignore_ascii_case(t)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_was_asked_for() {
        let (png, page) = (&b"\x89PNG\r\n\x1a\n0000IHDR"[..], &b" \n<!DOCTYPE html><p>your letters"[..]);
        let all = |need: Need, kind: &str, strict: bool, start: &[u8]| {
            // However it arrives, the word is the same.
            let whole = fits(&need, kind, strict, start, true).unwrap();
            for n in 0..start.len() {
                assert!(fits(&need, kind, strict, &start[..n], false).is_none_or(|f| f == whole), "{kind} {n}");
            }
            whole
        };
        for (need, kind, strict, start, is) in [
            (Need::Picture, "image/png", false, png, true), (Need::Picture, "text/plain", false, png, true), (Need::Picture, "text/plain", true, png, false),
            (Need::Picture, "application/json", true, png, false), (Need::Picture, "image/png", true, png, true),
            (Need::Picture, "image/png", false, page, false), (Need::Picture, "text/html", false, page, false), (Need::Picture, "image/svg+xml", false, page, false),
            (Need::Picture, "image/svg+xml", false, b"\xef\xbb\xbf<?xml version='1.0'?><svg/>", true), (Need::Picture, "application/xml", false, b"<?xml version='1.0'?><svg/>", false),
            (Need::Picture, "image/jpeg", false, b"\xff\xd8\xff\xe000000000000", true), (Need::Picture, "image/webp", false, b"RIFF0000WEBPVP8 00", true),
            (Need::Picture, "", false, b"RIFF0000WAVEfmt 00", false), (Need::Picture, "image/gif", false, b"GIF89a", true), (Need::Picture, "image/png", false, b"", false),
            (Need::Font, "font/woff2", false, b"wOF2....", true), (Need::Font, "text/html", false, b"\0\x01\0\0....", true), (Need::Font, "font/woff2", false, page, false), (Need::Font, "", false, b"{\"a\":1}", false),
            (Need::Sheet, "Text/CSS; charset=utf-8", true, b"  body { color: red }", true), (Need::Sheet, "text/css", false, b"", true), (Need::Sheet, "text/css", false, b"<!-- p { top: 0 } -->", true),
            (Need::Sheet, "text/css", false, page, false), (Need::Sheet, "text/plain", false, b"body { color: red }", false), (Need::Sheet, "", false, b"body { color: red }", false),
        ] {
            assert_eq!(all(need.clone(), kind, strict, start), is, "{need:?} {kind} {strict} {:?}", String::from_utf8_lossy(start));
        }
        assert_eq!(fits(&Need::Sheet, "text/css", false, &[b' '; 2000], false), Some(true));
    }
}
