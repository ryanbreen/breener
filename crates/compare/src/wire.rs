//! The two ways to talk to another browser: requests of HTTP, as WebDriver has them, and a WebSocket (RFC 6455), which
//! Chrome's remote interface goes through. Both only ever go to this computer.

use crate::Failed;
use libjson::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

/// Longer than any page may take.
const PATIENCE: Duration = Duration::from_secs(90);

/// One request, and the JSON of its answer.
pub fn ask(port: u16, method: &str, path: &str, body: Option<&Value>) -> Result<Value, Failed> {
    let mut to = TcpStream::connect(("127.0.0.1", port))?;
    to.set_read_timeout(Some(PATIENCE))?;
    let body = body.map(libjson::to_string).unwrap_or_default();
    write!(to, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len())?;
    let mut from = BufReader::new(to);
    let (mut line, mut long) = (String::new(), None);
    loop {
        line.clear();
        if from.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                long = value.trim().parse::<usize>().ok();
            }
        }
    }
    let mut bytes = Vec::new();
    match long {
        Some(n) => {
            bytes.resize(n, 0);
            from.read_exact(&mut bytes)?;
        }
        None => drop(from.read_to_end(&mut bytes)?),
    }
    Ok(libjson::from_slice(&bytes)?)
}

pub struct Socket {
    to: TcpStream,
    from: BufReader<TcpStream>,
}
impl Socket {
    pub fn open(port: u16, path: &str) -> Result<Self, Failed> {
        let mut to = TcpStream::connect(("127.0.0.1", port))?;
        to.set_nodelay(true)?;
        to.set_read_timeout(Some(PATIENCE))?;
        write!(to, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\r\nSec-WebSocket-Version: 13\r\n\r\n")?;
        let mut from = BufReader::new(to.try_clone()?);
        let mut line = String::new();
        from.read_line(&mut line)?;
        if !line.contains(" 101 ") {
            return Err(format!("no WebSocket: {}", line.trim()).into());
        }
        while line.trim() != "" {
            line.clear();
            from.read_line(&mut line)?;
        }
        Ok(Self { to, from })
    }
    fn frame(&mut self, kind: u8, body: &[u8]) -> Result<(), Failed> {
        let mut out = vec![0x80 | kind];
        match body.len() {
            n @ 0..126 => out.push(0x80 | n as u8),
            n @ 126..65536 => {
                out.push(0x80 | 126);
                out.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                out.push(0x80 | 127);
                out.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        // The mask is there for proxies between the two, and there are none.
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(body);
        Ok(self.to.write_all(&out)?)
    }
    pub fn say(&mut self, text: &str) -> Result<(), Failed> {
        self.frame(1, text.as_bytes())
    }
    pub fn hear(&mut self) -> Result<Vec<u8>, Failed> {
        let mut whole = Vec::new();
        loop {
            let mut head = [0; 2];
            self.from.read_exact(&mut head)?;
            let long = match head[1] & 127 {
                126 => {
                    let mut n = [0; 2];
                    self.from.read_exact(&mut n)?;
                    u16::from_be_bytes(n).into()
                }
                127 => {
                    let mut n = [0; 8];
                    self.from.read_exact(&mut n)?;
                    u64::from_be_bytes(n)
                }
                n => n.into(),
            };
            if long > 1 << 30 {
                return Err("a message that is far too long".into());
            }
            let at = whole.len();
            whole.resize(at + long as usize, 0);
            self.from.read_exact(&mut whole[at..])?;
            match head[0] & 15 {
                0..=2 if head[0] & 128 != 0 => return Ok(whole),
                0..=2 => {}
                8 => return Err("the browser hung up".into()),
                kind => {
                    let body = whole.split_off(at);
                    if kind == 9 {
                        self.frame(10, &body)?;
                    }
                }
            }
        }
    }
}

/// The bytes of a text in Base64 (RFC 4648).
pub fn unbase64(text: &str) -> Vec<u8> {
    let (mut out, mut held, mut bits) = (Vec::with_capacity(text.len() / 4 * 3), 0u32, 0);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        held = held << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    out
}
pub fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len() / 3 * 4 + 4);
    for three in bytes.chunks(3) {
        let all = u32::from(three[0]) << 16 | u32::from(*three.get(1).unwrap_or(&0)) << 8 | u32::from(*three.get(2).unwrap_or(&0));
        for n in 0..4 {
            out.push(if n <= three.len() { SIGNS[(all >> (18 - 6 * n) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_goes_there_and_back() {
        for n in 0..9 {
            let bytes: Vec<u8> = (0..n).map(|v: u8| v.wrapping_mul(37).wrapping_add(200)).collect();
            assert_eq!(super::unbase64(&super::base64(&bytes)), bytes);
        }
        assert_eq!(super::base64(b"ab"), "YWI=");
    }
}
