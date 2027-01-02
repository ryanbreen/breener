//! What the window, the pages, and the network say to each other, as bytes. Each side treats what it reads as the
//! words of a stranger: every length is checked against what is there, and a message that makes no sense ends the
//! talk and not the program.

use std::io::{self, Read, Write};
use std::sync::Arc;

/// No message is longer.
pub const MOST: usize = 256 << 20;

/// What is left of a message, and how many bytes of memory may still be made of it: a list of things that are nothing
/// but their number grows to a hundred times its length.
pub struct Reader<'a>(pub &'a [u8], pub usize);
impl<'a> Reader<'a> {
    fn charge(&mut self, count: usize, each: usize) -> Option<()> {
        let left = count.checked_mul(each).and_then(|n| self.1.checked_sub(n));
        self.1 = left.unwrap_or(0);
        left.map(drop)
    }
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let (own, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(own)
    }
}
/// A value that can go from one process to another.
pub trait Wire: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn take(r: &mut Reader) -> Option<Self>;
}

macro_rules! plain {
    ($($t:ty)*) => {$(
        impl Wire for $t {
            fn put(&self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_le_bytes());
            }
            fn take(r: &mut Reader) -> Option<Self> {
                Some(Self::from_le_bytes(r.bytes(size_of::<Self>())?.try_into().ok()?))
            }
        }
    )*};
}
plain!(u8 u16 u32 u64 i32 i64);
impl Wire for f32 {
    fn put(&self, out: &mut Vec<u8>) {
        self.to_bits().put(out);
    }
    /// A number that is none would go on into every sum.
    fn take(r: &mut Reader) -> Option<Self> {
        Some(Self::from_bits(u32::take(r)?)).filter(|n| n.is_finite())
    }
}
impl Wire for bool {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(u8::from(*self));
    }
    fn take(r: &mut Reader) -> Option<Self> {
        match u8::take(r)? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}
impl Wire for String {
    fn put(&self, out: &mut Vec<u8>) {
        Bytes::write(self.as_bytes(), out);
    }
    fn take(r: &mut Reader) -> Option<Self> {
        Self::from_utf8(Bytes::take(r)?.0).ok()
    }
}
impl Wire for Arc<str> {
    fn put(&self, out: &mut Vec<u8>) {
        Bytes::write(self.as_bytes(), out);
    }
    fn take(r: &mut Reader) -> Option<Self> {
        let n = u32::take(r)? as usize;
        r.charge(n.min(r.0.len()) + 16, 1)?;
        Some(std::str::from_utf8(r.bytes(n)?).ok()?.into())
    }
}
impl<T: Wire> Wire for Arc<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (**self).put(out);
    }
    fn take(r: &mut Reader) -> Option<Self> {
        T::take(r).map(Self::new)
    }
}
/// Many bytes at once, which a list of numbers would go through one by one.
#[derive(Clone, Default, PartialEq)]
pub struct Bytes(pub Vec<u8>);
impl Bytes {
    fn write(own: &[u8], out: &mut Vec<u8>) {
        (own.len() as u32).put(out);
        out.extend_from_slice(own);
    }
}
impl std::fmt::Debug for Bytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} bytes", self.0.len())
    }
}
impl Wire for Bytes {
    fn put(&self, out: &mut Vec<u8>) {
        Self::write(&self.0, out);
    }
    fn take(r: &mut Reader) -> Option<Self> {
        let n = u32::take(r)? as usize;
        r.charge(n.min(r.0.len()), 1)?;
        Some(Self(r.bytes(n)?.to_vec()))
    }
}
impl<T: Wire> Wire for Option<T> {
    fn put(&self, out: &mut Vec<u8>) {
        self.is_some().put(out);
        if let Some(own) = self {
            own.put(out);
        }
    }
    fn take(r: &mut Reader) -> Option<Self> {
        Some(if bool::take(r)? { Some(T::take(r)?) } else { None })
    }
}
impl<T: Wire> Wire for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (self.len() as u32).put(out);
        self.iter().for_each(|own| own.put(out));
    }
    fn take(r: &mut Reader) -> Option<Self> {
        let n = u32::take(r)? as usize;
        // Each one has a byte at least, so a length that lies makes no room for itself.
        if n > r.0.len() {
            return None;
        }
        r.charge(n, size_of::<T>())?;
        let mut out = Self::with_capacity(n);
        for _ in 0..n {
            out.push(T::take(r)?);
        }
        Some(out)
    }
}
impl<T: Wire + Copy + Default, const N: usize> Wire for [T; N] {
    fn put(&self, out: &mut Vec<u8>) {
        self.iter().for_each(|own| own.put(out));
    }
    fn take(r: &mut Reader) -> Option<Self> {
        let mut out = [T::default(); N];
        for own in &mut out {
            *own = T::take(r)?;
        }
        Some(out)
    }
}
impl<A: Wire, B: Wire> Wire for (A, B) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
    }
    fn take(r: &mut Reader) -> Option<Self> {
        Some((A::take(r)?, B::take(r)?))
    }
}

/// A struct or an enum of values that all can go.
#[macro_export]
macro_rules! wire {
    ($(#[$note:meta])* struct $name:ident { $($(#[$n:meta])* $field:ident: $t:ty),* $(,)? }) => {
        $(#[$note])*
        #[derive(Clone, PartialEq, Debug)]
        pub struct $name { $($(#[$n])* pub $field: $t),* }
        impl $crate::Wire for $name {
            fn put(&self, out: &mut Vec<u8>) {
                $(self.$field.put(out);)*
            }
            fn take(r: &mut $crate::Reader) -> Option<Self> {
                Some(Self { $($field: $crate::Wire::take(r)?),* })
            }
        }
    };
    ($(#[$note:meta])* enum $name:ident { $($(#[$n:meta])* $variant:ident $({ $($field:ident: $t:ty),* $(,)? })? = $number:literal),* $(,)? }) => {
        $(#[$note])*
        #[derive(Clone, PartialEq, Debug)]
        pub enum $name { $($(#[$n])* $variant $({ $($field: $t),* })?),* }
        impl $crate::Wire for $name {
            fn put(&self, out: &mut Vec<u8>) {
                match self {
                    $(Self::$variant $({ $($field),* })? => {
                        out.push($number);
                        $($($field.put(out);)*)?
                    })*
                }
            }
            fn take(r: &mut $crate::Reader) -> Option<Self> {
                Some(match u8::take(r)? {
                    $($number => Self::$variant $({ $($field: $crate::Wire::take(r)?),* })?,)*
                    _ => return None,
                })
            }
        }
    };
}

/// One message as it goes through a pipe: its length, and itself.
pub fn pack(message: &impl Wire) -> Vec<u8> {
    let mut out = vec![0; 4];
    message.put(&mut out);
    let n = (out.len() - 4) as u32;
    out[..4].copy_from_slice(&n.to_le_bytes());
    out
}
pub fn send(to: &mut impl Write, message: &impl Wire) -> io::Result<()> {
    to.write_all(&pack(message))?;
    to.flush()
}
/// The next message, or None at the end of the talk.
pub fn receive<T: Wire>(from: &mut impl Read) -> io::Result<Option<T>> {
    let Some(n) = length(from)? else { return Ok(None) };
    Ok(Some(body(from, n, 4 * MOST)?.0))
}
/// How long the next message is, so that whoever reads it can make room for it, or not.
pub fn length(from: &mut impl Read) -> io::Result<Option<usize>> {
    let mut head = [0; 4];
    let mut have = 0;
    while have < 4 {
        match from.read(&mut head[have..]) {
            Ok(0) if have == 0 => return Ok(None),
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => have += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    let n = u32::from_le_bytes(head) as usize;
    if n > MOST {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a message is too long"));
    }
    Ok(Some(n))
}
/// A message of this length, and how much memory it takes, which is no more than ROOM.
pub fn body<T: Wire>(from: &mut impl Read, n: usize, room: usize) -> io::Result<(T, usize)> {
    let mut body = Vec::new();
    from.take(n as u64).read_to_end(&mut body)?;
    let mut r = Reader(&body, room);
    match T::take(&mut r) {
        Some(own) if body.len() == n && r.0.is_empty() => Ok((own, size_of::<T>() + room - r.1)),
        None if r.1 == 0 => Err(io::ErrorKind::OutOfMemory.into()),
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, "a message makes no sense")),
    }
}
