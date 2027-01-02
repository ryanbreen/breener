//! Who may ask for what. Every link, redirect, sheet, picture, and font goes through `may`, and nothing else decides.
//!
//! A person goes anywhere. A page goes to what is no nearer to this computer than the page itself: one from the
//! internet reaches no router and no other thing in the house, and nothing but a file, or what runs on this very
//! computer, reaches that computer. This is what "Private Network Access" of the WICG is about.

use breener_wire::wire;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

wire! {
    /// Where an address of the network is, as seen from here.
    enum Space {
        Public = 0,
        /// The house or the office: private and link-local addresses.
        Private = 1,
        /// This computer.
        Own = 2,
    }
}
wire! {
    enum Who {
        /// Somebody typed the address, or chose it outside of any page.
        Person = 0,
        /// A page that came from there.
        Page { space: Space } = 1,
        /// A page that is a file of this computer.
        File = 2,
    }
}

impl Who {
    /// For whom somebody asks who was sent on by a server that is there.
    pub(crate) fn through(&self, space: Space) -> Self {
        let space = if space.depth() > self.depth() { Space::Public } else { space };
        Self::Page { space }
    }
    pub(crate) fn depth(&self) -> u8 {
        match self {
            Self::Page { space } => space.depth(),
            _ => 3,
        }
    }
}
impl Space {
    fn depth(&self) -> u8 {
        match self {
            Self::Public => 0,
            Self::Private => 1,
            Self::Own => 2,
        }
    }
    pub fn of(address: IpAddr) -> Self {
        match address {
            IpAddr::V4(a) => four(a),
            IpAddr::V6(a) => six(a),
        }
    }
}
/// The registry of addresses with a special purpose (RFC 6890) says what none of these is.
fn four(a: Ipv4Addr) -> Space {
    match a.octets() {
        [0 | 127, ..] => Space::Own,
        [10, ..] | [172, 16..=31, ..] | [192, 168, ..] | [169, 254, ..] | [100, 64..=127, ..] => Space::Private,
        // For tests, for groups, and for later.
        [192, 0, 0 | 2, _] | [198, 18 | 19, ..] | [198, 51, 100, _] | [203, 0, 113, _] | [224..=255, ..] => Space::Private,
        _ => Space::Public,
    }
}
fn six(a: Ipv6Addr) -> Space {
    let s = a.segments();
    // Several kinds have one of the old addresses in them, and lead there.
    let old = |high: u16, low: u16| four(Ipv4Addr::from((u32::from(high) << 16) | u32::from(low)));
    match s {
        [0, 0, 0, 0, 0, 0, 0, 0 | 1] => Space::Own,
        [0, 0, 0, 0, 0, 0 | 0xffff, high, low] | [0, 0, 0, 0, 0xffff, 0, high, low] | [0x64, 0xff9b, 0, 0, 0, 0, high, low] => old(high, low),
        [0x2002, high, low, ..] => old(high, low),
        // The internet is in an eighth of all addresses, and without the tunnels at its start, which hide where they go.
        [0x2001, 0..=0x1ff, ..] | [0x2001, 0xdb8, ..] => Space::Private,
        [0x2000..=0x3fff, ..] => Space::Public,
        _ => Space::Private,
    }
}

/// Whether WHO may ask for an address with this scheme, or else the reason. SPACE is where the server is, as soon as
/// that is known: after the name was looked up, and for each connection anew.
pub fn may(who: &Who, scheme: &str, space: Option<&Space>) -> Result<(), &'static str> {
    let Who::Page { space: own } = who else { return Ok(()) };
    match (scheme, space) {
        ("file", _) => Err("This leads to a file of this computer\nA page from the network cannot lead there. Type the address if you want to see the file."),
        (_, Some(to)) if to.depth() > own.depth() => Err(match to {
            Space::Own => "This leads to this computer itself\nA page from elsewhere cannot lead there. Type the address if you want to go there.",
            _ => "This leads into your own network\nA page from the internet cannot lead there. Type the address if you want to go there.",
        }),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_of_addresses() {
        let of = |t: &str| Space::of(t.parse().unwrap());
        for a in ["127.0.0.1", "127.9.9.9", "0.0.0.0", "0.1.2.3", "::1", "::", "::ffff:127.0.0.1", "::127.0.0.1", "64:ff9b::7f00:1", "2002:7f00:1::"] {
            assert_eq!(of(a), Space::Own, "{a}");
        }
        for a in ["10.0.0.1", "172.16.0.1", "172.31.255.255", "192.168.1.1", "169.254.169.254", "100.64.0.1", "224.0.0.251", "255.255.255.255", "fe80::1", "fd00::1", "fc00::1", "ff02::1", "fec0::1",
            "::ffff:192.168.1.1", "64:ff9b::a00:1", "64:ff9b:1::1", "2002:c0a8:101::1", "2001:0:1::1", "100::1", "4000::1"] {
            assert_eq!(of(a), Space::Private, "{a}");
        }
        for a in ["1.1.1.1", "172.15.0.1", "172.32.0.1", "192.167.0.1", "100.128.0.1", "2606:4700::1111", "2a00:1450::1", "::ffff:8.8.8.8", "2001:4860:4860::8888", "126.255.255.255", "128.0.0.1"] {
            assert_eq!(of(a), Space::Public, "{a}");
        }
    }

    #[test]
    fn nobody_goes_nearer_than_they_are() {
        let all = [Space::Public, Space::Private, Space::Own];
        for (n, own) in all.iter().enumerate() {
            let who = Who::Page { space: own.clone() };
            assert!(may(&who, "file", None).is_err() && may(&who, "https", None).is_ok());
            for (m, to) in all.iter().enumerate() {
                assert_eq!(may(&who, "http", Some(to)).is_ok(), m <= n, "{own:?} to {to:?}");
            }
        }
        for who in [Who::Person, Who::File] {
            assert!(may(&who, "file", None).is_ok() && may(&who, "http", Some(&Space::Own)).is_ok());
        }
    }
}
