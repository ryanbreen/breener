//! Files that are not shown but kept: what they are called, and how they get into their folder.
//!
//! A name comes from a stranger. It says nothing of folders, hides nothing, and never takes the place of a file that is
//! there. Until all of it came, a file has another ending, so nobody opens the half of it.

use crate::connect::Answer;
use crate::header;
use breener_url::{unescape, Url};
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

/// The ending of a file that is not there as a whole.
pub const PART: &str = "part";

/// Whether a page's process can show a thing of this type.
pub fn is_shown(kind: &str) -> bool {
    let kind = kind.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let (first, second) = kind.split_once('/').unwrap_or((&kind, ""));
    match first {
        "" => true,
        "text" => !matches!(second, "csv" | "calendar" | "vcard" | "x-vcard" | "rtf"),
        "image" => matches!(second, "png" | "jpeg" | "jpg" | "gif" | "webp" | "svg+xml"),
        "application" => matches!(second, "xhtml+xml" | "xml" | "json" | "javascript" | "x-javascript" | "ecmascript") || second.ends_with("+xml") || second.ends_with("+json"),
        _ => false,
    }
}
/// Whether the server wants it to be saved.
pub fn is_attached(answer: &Answer) -> bool {
    header(answer, "content-disposition").is_some_and(|d| !d.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("inline") && !d.trim_start().to_ascii_lowercase().starts_with("filename"))
}

/// The name in a field such as `filename*=UTF-8''a%20b` (RFC 8187).
fn extended(field: &str) -> Option<String> {
    let value = field.split(';').find_map(|p| {
        let (key, value) = p.split_once('=')?;
        key.trim().eq_ignore_ascii_case("filename*").then(|| value.trim())
    })?;
    let mut parts = value.splitn(3, '\'');
    let (charset, text) = (parts.next()?, parts.nth(1)?);
    let bytes = unescape(text);
    match charset.to_ascii_lowercase().as_str() {
        "utf-8" => String::from_utf8(bytes).ok(),
        "iso-8859-1" => Some(bytes.iter().map(|b| char::from(*b)).collect()),
        _ => None,
    }
}
/// What a file is called that came from there.
pub fn name(answer: &Answer, url: &Url, kind: &str) -> String {
    let told = header(answer, "content-disposition").and_then(extended);
    let told = told.or_else(|| answer.name().map(|n| String::from_utf8(n).unwrap_or_else(|e| e.into_bytes().iter().map(|b| char::from(*b)).collect())));
    let last = || String::from_utf8_lossy(&unescape(url.path.rsplit('/').next().unwrap_or(""))).into_owned();
    let name = clean(&told.filter(|n| !n.trim().is_empty()).unwrap_or_else(last));
    if name.contains('.') {
        return name;
    }
    let end = match kind.split(';').next().unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "application/pdf" => ".pdf",
        "application/zip" => ".zip",
        "text/html" => ".html",
        "text/plain" => ".txt",
        "text/csv" => ".csv",
        "image/png" => ".png",
        "image/jpeg" => ".jpg",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        "image/svg+xml" => ".svg",
        "application/json" => ".json",
        _ => "",
    };
    name + end
}
/// A name without anything that could lead elsewhere, hide the file, or show another ending than it has.
pub fn clean(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}' | '\u{200b}'..='\u{200d}' | '\u{2028}' | '\u{2029}');
    let text: String = last.chars().filter(|c| !turns(*c)).map(|c| if c.is_control() || ":*?\"<>|".contains(c) { '_' } else { c }).collect();
    let text = text.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if text.is_empty() {
        return "download".to_owned();
    }
    // Room for a number and the other ending, in a name of 255 bytes.
    const MOST: usize = 200;
    if text.len() <= MOST {
        return text.to_owned();
    }
    let end = text.rfind('.').filter(|n| text.len() - n < 20).unwrap_or(text.len());
    let (stem, end) = text.split_at(end);
    let mut cut = MOST - end.len();
    while !stem.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}{end}", stem[..cut].trim_end())
}
/// The names to try for a file: its own, and then the same with a number.
fn names(dir: &Path, name: &str) -> impl Iterator<Item = PathBuf> {
    let at = name.rfind('.').filter(|n| *n > 0).unwrap_or(name.len());
    // As a whole, `.tar.gz` is one ending.
    let at = if name[..at].ends_with(".tar") { at - 4 } else { at };
    let (stem, end) = (name[..at].to_owned(), name[at..].to_owned());
    let dir = dir.to_owned();
    (1..10_000).map(move |n| dir.join(if n == 1 { format!("{stem}{end}") } else { format!("{stem} {n}{end}") }))
}
fn partial(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".");
    name.push(PART);
    path.with_file_name(name)
}
/// Make a file for what comes, which nobody had before. What it is called until the end, and then.
pub fn begin(dir: &Path, name: &str) -> io::Result<(File, PathBuf, PathBuf)> {
    for path in names(dir, name) {
        if path.symlink_metadata().is_ok() {
            continue;
        }
        let part = partial(&path);
        match OpenOptions::new().write(true).create_new(true).open(&part) {
            Ok(file) => return Ok((file, part, path)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}
/// All of it is there: give the file its name, or the next one that is free. A link fails where a name is taken.
pub fn finish(part: &Path, path: &Path) -> io::Result<PathBuf> {
    let (dir, name) = (path.parent().unwrap_or(Path::new("/")), path.file_name().unwrap_or_default().to_string_lossy());
    for path in names(dir, &name) {
        match std::fs::hard_link(part, &path) {
            Ok(()) => return std::fs::remove_file(part).map(|()| path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            // A disk without links.
            Err(_) if path.symlink_metadata().is_err() => return std::fs::rename(part, &path).map(|()| path),
            Err(_) => {}
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}
/// Say on macOS that a file came from elsewhere, so that the system looks at it before it runs. The form is that of
/// the files which programs of the system leave: flags, the time, and who saved it.
pub fn mark(file: &File, now: i64) -> io::Result<()> {
    if cfg!(target_os = "macos") {
        return bu_sys::xattr::set(file, MARK, format!("0081;{now:08x};Breener;").as_bytes());
    }
    Ok(())
}
const MARK: &[u8] = b"com.apple.quarantine";
/// What is missing at a file that is there as a whole, if something is: on macOS the mark that it came from elsewhere. It
/// is read back, as some disks take it and keep nothing.
pub fn lacks(path: &Path, now: i64) -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let look = || {
        let file = File::open(path)?;
        let mut value = [0; 256];
        match bu_sys::xattr::get(&file, MARK, &mut value) {
            Ok(n) if value[..n].ends_with(b";Breener;") => Ok(()),
            _ => mark(&file, now).and_then(|()| bu_sys::xattr::get(&file, MARK, &mut value).map(drop)),
        }
    };
    look().err().map(|e| format!("It has no mark that it came from the internet, so macOS would not look at it before it runs: {e}."))
}

/// How much of a disk stays free, whatever is saved: a twentieth of it, and never less or more than these. The system, other
/// programs, and Breener's own files need room to go on, and a page can send files without an end.
#[derive(Clone, Copy)]
pub struct Reserve {
    pub least: u64,
    pub most: u64,
}
impl Default for Reserve {
    fn default() -> Self {
        Self { least: 200_000_000, most: 2_000_000_000 }
    }
}
/// The room that a download may still take, looked up again after every few bytes of it.
pub struct Room {
    dir: PathBuf,
    reserve: Reserve,
    left: u64,
}
impl Room {
    pub fn new(path: &Path, reserve: Reserve) -> Self {
        Self { dir: path.parent().unwrap_or(path).to_owned(), reserve, left: 0 }
    }
    /// How many bytes may still come, and how many stay free. None if the system does not say.
    fn look(&self) -> Option<(u64, u64)> {
        let s = bu_sys::statfs(&self.dir).ok()?;
        let unit = u64::try_from(s.f_frsize).ok().filter(|u| *u > 0)?;
        let keeps = (s.f_blocks.saturating_mul(unit) / 20).clamp(self.reserve.least, self.reserve.most);
        Some((s.f_bavail.saturating_mul(unit).saturating_sub(keeps), keeps))
    }
    /// Take so many bytes of it, or say why not.
    pub fn take(&mut self, bytes: u64) -> Result<(), String> {
        const STEP: u64 = 4 << 20;
        if self.left < bytes {
            let Some((room, keeps)) = self.look() else { return Ok(()) };
            self.fits(bytes, room, keeps)?;
            self.left = room.min(STEP.max(bytes));
        }
        self.left -= bytes;
        Ok(())
    }
    /// Whether all of a file would fit, before it begins.
    pub fn all(&self, bytes: u64) -> Result<(), String> {
        self.look().map_or(Ok(()), |(room, keeps)| self.fits(bytes, room, keeps))
    }
    fn fits(&self, bytes: u64, room: u64, keeps: u64) -> Result<(), String> {
        if bytes <= room {
            return Ok(());
        }
        Err(format!("Breener leaves {} of the disk free, as the system and other programs need that to go on. Remove something, and try again.", size(keeps)))
    }
}
/// A number of bytes as people say it.
fn size(n: u64) -> String {
    if n >= 1_000_000_000 { format!("{:.1} GB", n as f64 / 1e9) } else { format!("{} MB", n / 1_000_000) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_strangers() {
        for (name, is) in [
            ("a b.txt", "a b.txt"), ("../../etc/passwd", "passwd"), ("C:\\x\\y.exe", "y.exe"), (".bashrc", "bashrc"), ("..", "download"), ("", "download"), ("a/", "download"),
            ("x\u{202e}fdp.exe", "xfdp.exe"), ("a\nb:c", "a_b_c"), ("name. ", "name"), ("\u{200b}.zip", "zip"),
        ] {
            assert_eq!(clean(name), is, "{name:?}");
        }
        let long = clean(&format!("{}.pdf", "ä".repeat(300)));
        assert!(long.len() <= 200 && long.ends_with("ä.pdf"));
        assert_eq!(extended("attachment; filename=x; filename*=UTF-8''a%20%E2%82%AC.txt").as_deref(), Some("a \u{20ac}.txt"));
        assert_eq!(extended("attachment; filename*=UTF-8''%ff"), None);
    }

    #[test]
    fn nothing_is_overwritten() {
        let dir = std::env::temp_dir().join(format!("breener-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.tar.gz"), "old").unwrap();
        std::os::unix::fs::symlink("/nowhere", dir.join("a 2.tar.gz")).unwrap();
        let (_, part, path) = begin(&dir, "a.tar.gz").unwrap();
        assert_eq!((&path, &part), (&dir.join("a 3.tar.gz"), &dir.join("a 3.tar.gz.part")));
        // Two at once have two names, and one that somebody made meanwhile stays.
        let (_, other, _) = begin(&dir, "a.tar.gz").unwrap();
        assert_eq!(other, dir.join("a 4.tar.gz.part"));
        std::fs::write(&path, "mine").unwrap();
        assert_eq!(finish(&part, &path).unwrap(), dir.join("a 3 2.tar.gz"));
        assert!(!part.exists() && std::fs::read(&path).unwrap() == b"mine");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_is_shown() {
        for k in ["text/html; charset=utf-8", "", "TEXT/plain", "image/svg+xml", "application/rss+xml", "application/json"] {
            assert!(is_shown(k), "{k}");
        }
        for k in ["application/octet-stream", "application/pdf", "image/heic", "video/mp4", "text/csv", "font/woff2"] {
            assert!(!is_shown(k), "{k}");
        }
    }
}
