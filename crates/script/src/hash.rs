//! Hashes (FIPS 180-4) for the policy of a page and for `crypto.subtle.digest`, and base64 (RFC 4648).

/// The first bits of the fractional parts of the roots of primes, which the standard takes its constants from.
fn root(n: u64, cube: bool, bits: u32) -> u64 {
    // The largest x with x^k <= n * 2^(k * bits), by halving, in numbers of many limbs.
    let power = |x: u128| -> [u64; 6] {
        let mut all = [x as u64, (x >> 64) as u64, 0, 0, 0, 0];
        for _ in 0..if cube { 2 } else { 1 } {
            let mut out = [0u64; 6];
            for (i, &a) in all.iter().enumerate() {
                let mut carry = 0u128;
                for (j, b) in [x as u64, (x >> 64) as u64].into_iter().enumerate() {
                    if i + j < 6 {
                        let t = u128::from(a) * u128::from(b) + u128::from(out[i + j]) + carry;
                        out[i + j] = t as u64;
                        carry = t >> 64;
                    }
                }
                let mut k = i + 2;
                while carry > 0 && k < 6 {
                    let t = u128::from(out[k]) + carry;
                    out[k] = t as u64;
                    carry = t >> 64;
                    k += 1;
                }
            }
            all = out;
        }
        all
    };
    let shift = bits * if cube { 3 } else { 2 };
    let mut want = [0u64; 6];
    let (limb, rest) = ((shift / 64) as usize, shift % 64);
    want[limb] = n << rest;
    if rest > 0 && limb + 1 < 6 {
        want[limb + 1] = n >> (64 - rest);
    }
    let fits = |x: u128| power(x).iter().rev().cmp(want.iter().rev()).is_le();
    let (mut low, mut high) = (0u128, 1u128 << (bits + 6));
    while low + 1 < high {
        let mid = (low + high) / 2;
        if fits(mid) { low = mid } else { high = mid }
    }
    low as u64
}
fn primes(count: usize) -> Vec<u64> {
    (2u64..).filter(|n| (2..*n).take_while(|d| d * d <= *n).all(|d| n % d != 0)).take(count).collect()
}

macro_rules! sha2 {
    ($name:ident, $word:ty, $block:expr, $rounds:expr, $bits:expr, $len:ty, $s:expr) => {
        fn $name(data: &[u8], mut h: [$word; 8]) -> [$word; 8] {
            thread_local!(static K: Vec<$word> = primes($rounds).into_iter().map(|p| root(p, true, $bits) as $word).collect());
            let s: [[u32; 3]; 4] = $s;
            let mut all = data.to_vec();
            all.push(0x80);
            while all.len() % $block != $block - size_of::<$len>() {
                all.push(0);
            }
            all.extend_from_slice(&((data.len() as $len) * 8).to_be_bytes());
            K.with(|k| {
                for block in all.chunks_exact($block) {
                    let mut w: Vec<$word> = block.chunks_exact(size_of::<$word>()).map(|c| c.iter().fold(0, |a, b| a << 8 | <$word>::from(*b))).collect();
                    for t in 16..$rounds {
                        let (a, b) = (w[t - 15], w[t - 2]);
                        let x = a.rotate_right(s[0][0]) ^ a.rotate_right(s[0][1]) ^ (a >> s[0][2]);
                        let y = b.rotate_right(s[1][0]) ^ b.rotate_right(s[1][1]) ^ (b >> s[1][2]);
                        w.push(w[t - 16].wrapping_add(x).wrapping_add(w[t - 7]).wrapping_add(y));
                    }
                    let mut v = h;
                    for t in 0..$rounds {
                        let (a, e) = (v[0], v[4]);
                        let x = e.rotate_right(s[3][0]) ^ e.rotate_right(s[3][1]) ^ e.rotate_right(s[3][2]);
                        let one = v[7].wrapping_add(x).wrapping_add((e & v[5]) ^ (!e & v[6])).wrapping_add(k[t]).wrapping_add(w[t]);
                        let y = a.rotate_right(s[2][0]) ^ a.rotate_right(s[2][1]) ^ a.rotate_right(s[2][2]);
                        let two = y.wrapping_add((a & v[1]) ^ (a & v[2]) ^ (v[1] & v[2]));
                        v = [one.wrapping_add(two), v[0], v[1], v[2], v[3].wrapping_add(one), v[4], v[5], v[6]];
                    }
                    for (a, b) in h.iter_mut().zip(v) {
                        *a = a.wrapping_add(b);
                    }
                }
            });
            h
        }
    };
}
sha2!(small, u32, 64, 64, 32, u64, [[7, 18, 3], [17, 19, 10], [2, 13, 22], [6, 11, 25]]);
sha2!(large, u64, 128, 80, 64, u128, [[1, 8, 7], [19, 61, 6], [28, 34, 39], [14, 18, 41]]);

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let p = primes(8);
    let h = small(data, std::array::from_fn(|n| root(p[n], false, 32) as u32));
    std::array::from_fn(|n| h[n / 4].to_be_bytes()[n % 4])
}
pub fn sha512(data: &[u8]) -> Vec<u8> {
    let p = primes(8);
    large(data, std::array::from_fn(|n| root(p[n], false, 64))).iter().flat_map(|w| w.to_be_bytes()).collect()
}
pub fn sha384(data: &[u8]) -> Vec<u8> {
    let p = primes(16);
    let all = large(data, std::array::from_fn(|n| root(p[n + 8], false, 64)));
    all[..6].iter().flat_map(|w| w.to_be_bytes()).collect()
}
pub fn sha1(data: &[u8]) -> Vec<u8> {
    let mut h: [u32; 5] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0];
    let mut all = data.to_vec();
    all.push(0x80);
    while all.len() % 64 != 56 {
        all.push(0);
    }
    all.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in all.chunks_exact(64) {
        let mut w: Vec<u32> = block.chunks_exact(4).map(|c| c.iter().fold(0, |a, b| a << 8 | u32::from(*b))).collect();
        for t in 16..80 {
            w.push((w[t - 3] ^ w[t - 8] ^ w[t - 14] ^ w[t - 16]).rotate_left(1));
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (t, own) in w.iter().enumerate() {
            let (f, k) = match t / 20 {
                0 => ((b & c) | (!b & d), 0x5a82_7999),
                1 => (b ^ c ^ d, 0x6ed9_eba1),
                2 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc_u32),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*own);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter().flat_map(|w| w.to_be_bytes()).collect()
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
        for k in 0..4 {
            out.push(if k > c.len() { '=' } else { LETTERS[(n >> (18 - 6 * k) & 63) as usize] as char });
        }
    }
    out
}
/// The bytes of a base64 text as `atob` takes it: blanks do not count, and the padding can be away.
pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let mut t: Vec<u8> = text.bytes().filter(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\x0c' | b'\r')).collect();
    if t.len() % 4 == 0 {
        for _ in 0..2 {
            if t.last() == Some(&b'=') {
                t.pop();
            }
        }
    }
    if t.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(t.len() * 3 / 4);
    let (mut all, mut bits) = (0u32, 0);
    for b in t {
        let v = LETTERS.iter().position(|l| *l == b)? as u32;
        all = (all << 6 | v) & 0xff_ffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((all >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }
    /// The examples of the standard.
    #[test]
    fn hashes_are_those_of_the_standard() {
        assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(&sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert!(hex(&sha512(b"abc")).starts_with("ddaf35a193617abacc417349ae20413112e6fa4e89a97ea2"));
        assert!(hex(&sha384(b"abc")).starts_with("cb00753f45a35e8bb5a03d699ac65007272c32ab0eded163"));
    }
    #[test]
    fn base64_goes_there_and_back() {
        for n in 0..20u8 {
            let data: Vec<u8> = (0..n).map(|b| b.wrapping_mul(77)).collect();
            assert_eq!(unbase64(&base64(&data)), Some(data));
        }
        assert_eq!(unbase64("a"), None);
        assert_eq!(unbase64(" YQ "), Some(b"a".to_vec()));
    }
}
