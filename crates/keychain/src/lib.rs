//! Passwords of web sites in the keychain of macOS, through its keychain items (Security framework, "Keychain items"). An
//! item of ours is an internet password whose security domain is `Breener`, so that it stands beside those of other
//! programs and never takes their place.
//!
//! This is the only crate of Breener with unsafe code. What it offers is safe: texts go in, and texts come out. On other
//! systems it has nothing in it.
#![cfg(target_os = "macos")]

use std::ffi::c_void;
use std::ptr::{null, null_mut};

type Ref = *const c_void;
type Status = i32;

const NOT_FOUND: Status = -25300;
const UTF8: u32 = 0x0800_0100;
const NUMBER_OF_32_BITS: isize = 3;
/// Who made an item.
const OURS: &str = "Breener";

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    static kCFBooleanTrue: Ref;
    fn CFRelease(of: Ref);
    fn CFGetTypeID(of: Ref) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFDataGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFStringCreateWithBytes(with: Ref, bytes: *const u8, count: isize, encoding: u32, external: u8) -> Ref;
    fn CFStringCreateExternalRepresentation(with: Ref, text: Ref, encoding: u32, instead: u8) -> Ref;
    fn CFDataCreate(with: Ref, bytes: *const u8, count: isize) -> Ref;
    fn CFDataGetLength(data: Ref) -> isize;
    fn CFDataGetBytePtr(data: Ref) -> *const u8;
    fn CFNumberCreate(with: Ref, kind: isize, value: *const c_void) -> Ref;
    fn CFDictionaryCreateMutable(with: Ref, most: isize, keys: *const c_void, values: *const c_void) -> *mut c_void;
    fn CFDictionarySetValue(to: *mut c_void, key: Ref, value: Ref);
    fn CFDictionaryGetValue(of: Ref, key: Ref) -> Ref;
    fn CFArrayGetCount(of: Ref) -> isize;
    fn CFArrayGetValueAtIndex(of: Ref, at: isize) -> Ref;
}
#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecClass: Ref;
    static kSecClassInternetPassword: Ref;
    static kSecAttrServer: Ref;
    static kSecAttrPort: Ref;
    static kSecAttrProtocol: Ref;
    static kSecAttrProtocolHTTP: Ref;
    static kSecAttrProtocolHTTPS: Ref;
    static kSecAttrAccount: Ref;
    static kSecAttrSecurityDomain: Ref;
    static kSecAttrLabel: Ref;
    static kSecAttrDescription: Ref;
    static kSecValueData: Ref;
    static kSecReturnData: Ref;
    static kSecReturnAttributes: Ref;
    static kSecMatchLimit: Ref;
    static kSecMatchLimitOne: Ref;
    static kSecMatchLimitAll: Ref;
    fn SecItemAdd(item: Ref, result: *mut Ref) -> Status;
    fn SecItemCopyMatching(query: Ref, result: *mut Ref) -> Status;
    fn SecItemUpdate(query: Ref, to: Ref) -> Status;
    fn SecItemDelete(query: Ref) -> Status;
    fn SecCopyErrorMessageString(status: Status, reserved: *mut c_void) -> Ref;
}

/// A value of the system that is ours, and is let go at the end. It is never null.
struct Own(Ref);
impl Drop for Own {
    fn drop(&mut self) {
        // SAFETY: it came from a function that gives its result away, and nobody lets go of it twice.
        unsafe { CFRelease(self.0) }
    }
}
/// The name of a thing that the system has, which is there from the start to the end of the program.
macro_rules! name {
    ($name:ident) => {{
        // SAFETY: the system sets it before the program starts, and never changes it.
        unsafe { $name }
    }};
}

impl Own {
    fn new(r: Ref) -> Option<Self> {
        (!r.is_null()).then_some(Self(r))
    }
    fn text(t: &str) -> Option<Self> {
        // SAFETY: the pointer and the count are those of a text that lives until the call is over. It copies them.
        Self::new(unsafe { CFStringCreateWithBytes(null(), t.as_ptr(), t.len() as isize, UTF8, 0) })
    }
    fn data(b: &[u8]) -> Option<Self> {
        // SAFETY: as above.
        Self::new(unsafe { CFDataCreate(null(), b.as_ptr(), b.len() as isize) })
    }
    fn number(n: i32) -> Option<Self> {
        // SAFETY: the kind says 32 bits with a sign, which is what N is, and it is copied.
        Self::new(unsafe { CFNumberCreate(null(), NUMBER_OF_32_BITS, (&raw const n).cast()) })
    }
}

/// A set of names with values, which holds on to both.
struct Words(Own);
impl Words {
    fn new() -> Option<Self> {
        // SAFETY: the two tables of functions are those of the system for values that it counts itself.
        let d = unsafe { CFDictionaryCreateMutable(null(), 0, &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks) };
        Some(Self(Own::new(d)?))
    }
    fn set(&mut self, key: Ref, value: Ref) {
        // SAFETY: the first is a set that can change, made above, and the other two are values of the system that are alive. The
        // set holds on to them.
        unsafe { CFDictionarySetValue(self.0 .0.cast_mut(), key, value) }
    }
    fn with(mut self, key: Ref, value: Option<Own>) -> Option<Self> {
        self.set(key, value?.0);
        Some(self)
    }
}

/// The bytes of a value, if it is data.
fn bytes(of: Ref) -> Option<Vec<u8>> {
    // SAFETY: OF is null, or a value that is alive, which is asked for its kind before it is read as that. The pointer that it gives
    // is good for as many bytes as it says while it is alive, and they are copied at once.
    unsafe {
        if of.is_null() || CFGetTypeID(of) != CFDataGetTypeID() {
            return None;
        }
        let (at, count) = (CFDataGetBytePtr(of), usize::try_from(CFDataGetLength(of)).ok()?);
        Some(if at.is_null() || count == 0 { Vec::new() } else { std::slice::from_raw_parts(at, count).to_vec() })
    }
}
fn text(of: Ref) -> Option<String> {
    // SAFETY: OF is null, or a value that is alive, and a text when it is read as one. What comes back is ours.
    let data = unsafe {
        if of.is_null() || CFGetTypeID(of) != CFStringGetTypeID() {
            return None;
        }
        Own::new(CFStringCreateExternalRepresentation(null(), of, UTF8, b'?'))?
    };
    String::from_utf8(bytes(data.0)?).ok()
}
fn why(status: Status) -> String {
    // SAFETY: the second argument is null, as it has to be, and what comes back is ours.
    let own = Own::new(unsafe { SecCopyErrorMessageString(status, null_mut()) });
    own.and_then(|o| text(o.0)).unwrap_or_else(|| format!("The keychain says {status}"))
}
fn done(status: Status) -> Result<(), String> {
    if status == 0 { Ok(()) } else { Err(why(status)) }
}

/// A web site, which is its scheme, its host, and its port.
#[derive(Clone, Copy)]
pub struct Site<'a> {
    pub secure: bool,
    pub host: &'a str,
    pub port: u16,
}
const NO_ROOM: &str = "There is no memory for it";

impl Site<'_> {
    /// What finds the items of ours for this site, or the one with this name.
    fn query(&self, name: Option<&str>) -> Option<Words> {
        let mut q = Words::new()?;
        q.set(name!(kSecClass), name!(kSecClassInternetPassword));
        q.set(name!(kSecAttrProtocol), if self.secure { name!(kSecAttrProtocolHTTPS) } else { name!(kSecAttrProtocolHTTP) });
        let q = q.with(name!(kSecAttrServer), Own::text(self.host))?.with(name!(kSecAttrPort), Own::number(self.port.into()))?.with(name!(kSecAttrSecurityDomain), Own::text(OURS))?;
        match name {
            Some(n) => q.with(name!(kSecAttrAccount), Own::text(n)),
            None => Some(q),
        }
    }
    fn find(q: &Words) -> Result<Option<Own>, String> {
        let mut out = null();
        // SAFETY: the query is alive, and the result goes into a place of ours for one pointer. It is ours then, or null.
        let status = unsafe { SecItemCopyMatching(q.0 .0, &raw mut out) };
        match status {
            NOT_FOUND => Ok(None),
            0 => Ok(Own::new(out)),
            _ => Err(why(status)),
        }
    }
    /// The names that have a password here. The system does not ask anybody for that.
    pub fn names(&self) -> Result<Vec<String>, String> {
        let mut q = self.query(None).ok_or(NO_ROOM)?;
        q.set(name!(kSecReturnAttributes), name!(kCFBooleanTrue));
        q.set(name!(kSecMatchLimit), name!(kSecMatchLimitAll));
        let Some(all) = Self::find(&q)? else { return Ok(Vec::new()) };
        let mut out = Vec::new();
        let account = name!(kSecAttrAccount);
        // SAFETY: each value is asked for its kind before it is read as that, no place is beyond the count, and what is in a list or a
        // set lives as long as that, which is until the end of this function.
        unsafe {
            if CFGetTypeID(all.0) != CFArrayGetTypeID() {
                return Ok(out);
            }
            for n in 0..CFArrayGetCount(all.0) {
                let item = CFArrayGetValueAtIndex(all.0, n);
                if !item.is_null() && CFGetTypeID(item) == CFDictionaryGetTypeID() {
                    out.extend(text(CFDictionaryGetValue(item, account)));
                }
            }
        }
        out.sort();
        Ok(out)
    }
    /// The password of a name. The system may ask the person first, and this waits for the answer.
    pub fn get(&self, name: &str) -> Result<Option<String>, String> {
        let mut q = self.query(Some(name)).ok_or(NO_ROOM)?;
        q.set(name!(kSecReturnData), name!(kCFBooleanTrue));
        q.set(name!(kSecMatchLimit), name!(kSecMatchLimitOne));
        Ok(Self::find(&q)?.and_then(|d| String::from_utf8(bytes(d.0)?).ok()))
    }
    /// Keep a password, in place of the one before if there is one.
    pub fn put(&self, name: &str, password: &str) -> Result<(), String> {
        let q = self.query(Some(name)).ok_or(NO_ROOM)?;
        let secret = || Own::data(password.as_bytes());
        let new = Words::new().and_then(|w| w.with(name!(kSecValueData), secret())).ok_or(NO_ROOM)?;
        // SAFETY: both sets are alive.
        let status = unsafe { SecItemUpdate(q.0 .0, new.0 .0) };
        if status != NOT_FOUND {
            return done(status);
        }
        let label = format!("{} ({name})", self.host);
        let item = q.with(name!(kSecValueData), secret()).and_then(|q| q.with(name!(kSecAttrLabel), Own::text(&label))?.with(name!(kSecAttrDescription), Own::text("web site password")));
        let item = item.ok_or(NO_ROOM)?;
        // SAFETY: the set is alive, and nobody wants the result.
        done(unsafe { SecItemAdd(item.0 .0, null_mut()) })
    }
    /// Forget a password. It is no error if there is none.
    pub fn forget(&self, name: &str) -> Result<(), String> {
        let q = self.query(Some(name)).ok_or(NO_ROOM)?;
        // SAFETY: the set is alive.
        match unsafe { SecItemDelete(q.0 .0) } {
            NOT_FOUND => Ok(()),
            status => done(status),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This writes into the keychain of whoever runs it, so it only does when it is asked to.
    #[test]
    fn a_password_there_and_back() {
        if std::env::var_os("BREENER_KEYCHAIN_TEST").is_none() {
            return;
        }
        let site = Site { secure: true, host: "keychain-test.invalid", port: 443 };
        let other = [Site { secure: false, ..site }, Site { port: 8443, ..site }, Site { host: "other.invalid", ..site }];
        for n in ["ann", "b\u{e9}a \u{4e2d}"] {
            site.forget(n).unwrap();
            assert_eq!(site.get(n), Ok(None));
            site.put(n, "first").unwrap();
            site.put(n, &format!("s\u{e9}cret of {n}")).unwrap();
            assert_eq!(site.get(n), Ok(Some(format!("s\u{e9}cret of {n}"))));
        }
        assert_eq!(site.names().unwrap(), ["ann", "b\u{e9}a \u{4e2d}"]);
        for o in other {
            assert_eq!((o.names(), o.get("ann")), (Ok(vec![]), Ok(None)));
        }
        // What we made many times is let go each time.
        for _ in 0..200 {
            site.names().unwrap();
        }
        for n in site.names().unwrap() {
            site.forget(&n).unwrap();
        }
        assert_eq!(site.names(), Ok(vec![]));
    }
}
