//! Connections: HTTP/1.1, HTTP/2, and HTTP/3, each with TLS where the address says so. A request goes over one that is
//! there already, where it can.

use crate::known::Known;
use crate::{lock, Broken};
use breener_url::Url;
use bu_http::h2::{self, Got};
use bu_http::{Request, Response};
use bu_inet::{race, Family, HEAD_START};
use bu_tls::{Client, Fault, Reason, Settings};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, UdpSocket};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long a server has for its first word, and for each one after that.
const PATIENCE: Duration = Duration::from_secs(45);
const CONNECT: Duration = Duration::from_secs(20);
/// How long a connection stays when nobody uses it.
const IDLE: Duration = Duration::from_secs(50);
/// How long one that carries many answers waits for the next bytes before it looks for new questions.
const TICK: Duration = Duration::from_millis(3);
/// HTTP/3 has to be there soon, as there is another way.
const THIRD: Duration = Duration::from_millis(1500);
/// RFC 9112 leaves the number to the client, and this is what servers are used to.
const AT_ONCE: usize = 6;

trait Both: Read + Write + Send {}
impl<T: Read + Write + Send> Both for T {}
type One = BufReader<Box<dyn Both>>;

/// What a request says in every case. The name says no more than what nearly every other one does.
const AGENT: &[u8] = b"Mozilla/5.0";
const ACCEPT: &[u8] = b"text/html,application/xhtml+xml,application/xml;q=0.9,image/webp,image/png,image/svg+xml,*/*;q=0.8";

/// A question for a connection that carries many, and where the answer goes: as it comes, and an empty part at its end.
struct Question {
    head: Vec<u8>,
    answer: Sender<io::Result<Vec<u8>>>,
}
#[derive(Clone)]
struct Hub {
    ask: Sender<Question>,
    alive: Arc<AtomicBool>,
    third: bool,
}
enum Way {
    /// Someone connects, and all others wait for that.
    Connecting,
    Many(Hub),
    Single { idle: Vec<(One, Instant)>, count: usize },
    Failed(String, Instant),
}
type Key = (bool, String, u16);
pub struct Pool {
    ways: Mutex<HashMap<Key, Way>>,
    change: Condvar,
    pub known: Arc<Known>,
}

enum Carrier {
    One(One, Key),
    Many(Hub),
}
/// The header of an answer, and the rest of it on its way.
pub struct Answer<'a> {
    pub status: u16,
    /// With names in small letters.
    pub headers: Vec<(String, String)>,
    response: Response,
    body: Body<'a>,
}
enum Body<'a> {
    One(One, Key, &'a Pool),
    Many(Parts),
}
impl Answer<'_> {
    /// The body without its codings.
    pub fn copy(self, out: &mut impl Write) -> io::Result<()> {
        match self.body {
            Body::One(mut one, key, pool) => {
                let lasts = self.response.lasts();
                let done = self.response.copy_decoded(&mut one, out, true, true);
                // After a part of a body, the rest of it would be the start of the next answer.
                pool.back(key, (lasts && done.is_ok()).then_some(one));
                done.map(drop)
            }
            Body::Many(mut parts) => self.response.copy_decoded(&mut parts, out, true, false).map(drop),
        }
    }
    pub fn finish(self) {
        let _ = self.copy(&mut io::sink());
    }
}

/// What comes of one answer among many.
struct Parts {
    from: Receiver<io::Result<Vec<u8>>>,
    part: Vec<u8>,
    at: usize,
    ended: bool,
}
impl Read for Parts {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let own = self.fill_buf()?;
        let n = own.len().min(out.len());
        out[..n].copy_from_slice(&own[..n]);
        self.consume(n);
        Ok(n)
    }
}
impl BufRead for Parts {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.at == self.part.len() && !self.ended {
            self.at = 0;
            self.part = self.from.recv().unwrap_or_else(|_| Err(ErrorKind::ConnectionReset.into()))?;
            self.ended = self.part.is_empty();
        }
        Ok(&self.part[self.at..])
    }
    fn consume(&mut self, n: usize) {
        self.at += n;
    }
}

impl Pool {
    pub fn new(dir: Option<&Path>) -> Self {
        Self { ways: Mutex::default(), change: Condvar::new(), known: Arc::new(Known::new(dir)) }
    }

    pub fn ask(&self, url: &Url, method: &str, extra: &[(&str, String)], body: Option<&[u8]>, stop: &AtomicBool) -> Result<Answer<'_>, Broken> {
        let bad = |_| Broken::new("This address makes no sense", "It has signs in it that no server could read.");
        let mut r = Request::new(method.as_bytes(), url.authority().as_bytes(), url.target().as_bytes()).map_err(bad)?;
        let usual: [(&[u8], &[u8]); 3] = [(b"User-Agent", AGENT), (b"Accept", ACCEPT), (b"Accept-Encoding", b"gzip, deflate, br, zstd")];
        for (name, value) in usual {
            r.set(name, value).map_err(bad)?;
        }
        for (name, value) in extra {
            r.set(name.as_bytes(), value.as_bytes()).map_err(bad)?;
        }
        let mut head = Vec::new();
        r.send(&mut head, body).map_err(bad)?;
        let bare = method == "HEAD";
        if body.is_some() {
            // What a server takes in is sent once, and over a connection of its own.
            let broke = |e: io::Error| Broken::new("The server did not answer", &format!("{} took the question, and then: {e}.", url.shown_host()));
            return match self.connect(url, true)? {
                Made::One(one) => self.try_once(Carrier::One(one, (false, String::new(), 0)), &head, bare).map_err(broke),
                Made::Many(hub) => self.try_once(Carrier::Many(hub), &head, bare).map_err(broke),
            };
        }
        let mut last = io::Error::from(ErrorKind::ConnectionReset);
        // A connection can end just as a question goes out. To ask for a file twice does no harm.
        for _ in 0..4 {
            if stop.load(Relaxed) {
                return Err(Broken(String::new()));
            }
            match self.try_once(self.way(url)?, &head, bare) {
                Ok(a) => return Ok(a),
                Err(e) => last = e,
            }
            if !matches!(last.kind(), ErrorKind::ConnectionReset | ErrorKind::UnexpectedEof | ErrorKind::BrokenPipe | ErrorKind::ConnectionAborted) {
                break;
            }
        }
        Err(Broken::new("The server did not answer", &format!("{} took the question, and then: {last}.", url.shown_host())))
    }
    fn try_once(&self, way: Carrier, head: &[u8], bare: bool) -> io::Result<Answer<'_>> {
        let mut raw = Vec::new();
        let (response, body) = match way {
            Carrier::One(mut one, key) => {
                let read = one.get_mut().write_all(head).and_then(|()| one.get_mut().flush()).and_then(|()| Response::read_raw(&mut one, bare, &mut raw));
                match read {
                    Ok(r) => (r, Body::One(one, key, self)),
                    Err(e) => {
                        self.back(key, None);
                        return Err(e);
                    }
                }
            }
            Carrier::Many(hub) => {
                let (answer, from) = channel();
                let gone = || io::Error::from(ErrorKind::ConnectionReset);
                hub.ask.send(Question { head: head.to_vec(), answer }).map_err(|_| gone())?;
                let mut parts = Parts { from, part: Vec::new(), at: 0, ended: false };
                let read = if hub.third { Response::read_three } else { Response::read_two };
                (read(&mut parts, bare, &mut raw)?, Body::Many(parts))
            }
        };
        let mut headers = Vec::new();
        for row in raw.split(|b| *b == b'\n').skip(1) {
            let row = String::from_utf8_lossy(row);
            if let Some((name, value)) = row.trim_end().split_once(':') {
                headers.push((name.to_ascii_lowercase(), value.trim().to_owned()));
            }
        }
        Ok(Answer { status: response.status, headers, response, body })
    }

    /// A way to the server of an address, which is a new one only if there is none.
    fn way(&self, url: &Url) -> Result<Carrier, Broken> {
        let key = (url.scheme == "https", url.host.clone(), url.port());
        let mut ways = lock(&self.ways);
        let waited = Instant::now();
        loop {
            match ways.get_mut(&key) {
                Some(Way::Many(hub)) if hub.alive.load(Relaxed) => return Ok(Carrier::Many(hub.clone())),
                Some(Way::Single { idle, count }) => {
                    while let Some((one, since)) = idle.pop() {
                        if since.elapsed() < IDLE {
                            return Ok(Carrier::One(one, key));
                        }
                        *count -= 1;
                    }
                    if *count < AT_ONCE {
                        *count += 1;
                        drop(ways);
                        return match self.connect(url, false) {
                            Ok(Made::One(one)) => Ok(Carrier::One(one, key)),
                            // It speaks of something newer than it did before.
                            Ok(Made::Many(hub)) => Ok(Carrier::Many(hub)),
                            Err(e) => {
                                self.back(key, None);
                                Err(e)
                            }
                        };
                    }
                }
                Some(Way::Connecting) => {}
                // Whoever waited for that connection has the same answer.
                Some(Way::Failed(why, at)) if *at > waited => return Err(Broken(why.clone())),
                _ => {
                    ways.insert(key.clone(), Way::Connecting);
                    drop(ways);
                    let made = self.connect(url, false);
                    let mut ways = lock(&self.ways);
                    let (way, out) = match made {
                        Ok(Made::Many(hub)) => (Way::Many(hub.clone()), Ok(Carrier::Many(hub))),
                        Ok(Made::One(one)) => (Way::Single { idle: Vec::new(), count: 1 }, Ok(Carrier::One(one, key.clone()))),
                        Err(e) => (Way::Failed(e.0.clone(), Instant::now()), Err(e)),
                    };
                    ways.insert(key, way);
                    self.change.notify_all();
                    return out;
                }
            }
            ways = self.change.wait(ways).unwrap_or_else(PoisonError::into_inner);
        }
    }
    /// Give a connection back, or say that it is no more.
    fn back(&self, key: Key, one: Option<One>) {
        if let Some(Way::Single { idle, count }) = lock(&self.ways).get_mut(&key) {
            match one {
                Some(one) => idle.push((one, Instant::now())),
                None => *count = count.saturating_sub(1),
            }
        }
        self.change.notify_all();
    }

    /// Connect. SINGLE asks for the oldest way, which carries one question at a time.
    fn connect(&self, url: &Url, single: bool) -> Result<Made, Broken> {
        let host = url.host.trim_matches(['[', ']']);
        let shown = url.shown_host();
        let addresses = bu_inet::endpoints(host.as_bytes(), url.port()).map_err(|e| match bu_inet::lookup_reason(&e) {
            bu_inet::NO_ANSWER => Broken::new("The network does not answer", &format!("No server for names could be asked where {shown} is. Is this computer connected?")),
            _ => Broken::new("There is no such place", &format!("Nobody knows the name {shown}. Is it written correctly?")),
        })?;
        let addresses = Family::Any.order(&addresses);
        if url.scheme == "https" && !single {
            if let Some(port) = self.known.third(url) {
                match third(&addresses, port, host) {
                    Ok(hub) => return Ok(Made::Many(hub)),
                    Err(e) if matches!(Fault::of(&e), Some(Fault::Untrusted(_))) => return Err(untrusted(&shown, &e)),
                    Err(_) => self.known.forget_third(url),
                }
            }
        }
        let tcp = race(&addresses, HEAD_START, Some(CONNECT)).map_err(|e| match e.kind() {
            ErrorKind::TimedOut | ErrorKind::WouldBlock => Broken::new("The server does not answer", &format!("{shown} said nothing for {} seconds.", CONNECT.as_secs())),
            ErrorKind::ConnectionRefused => Broken::new("Nobody is there", &format!("{shown} is a computer that serves no pages at this address.")),
            _ => Broken::new("The server cannot be reached", &format!("The way to {shown} is not open: {e}.")),
        })?;
        let broke = |e: io::Error| Broken::new("The server cannot be reached", &format!("The connection to {shown} broke: {e}."));
        tcp.set_read_timeout(Some(PATIENCE)).and_then(|()| tcp.set_write_timeout(Some(PATIENCE))).map_err(broke)?;
        if url.scheme != "https" {
            return Ok(Made::One(BufReader::new(Box::new(tcp))));
        }
        let protocols: &[&[u8]] = if single { &[b"http/1.1"] } else { &[b"h2", b"http/1.1"] };
        let settings = Settings { protocols, ..Settings::default() };
        let tls = Client::connect(tcp, host.as_bytes(), &settings).map_err(|e| untrusted(&shown, &e))?;
        if tls.protocol() == Some(b"h2") {
            tls.get_ref().set_read_timeout(Some(TICK)).map_err(broke)?;
            return Ok(Made::Many(hub(h2::Mux::new(tls), false)));
        }
        Ok(Made::One(BufReader::new(Box::new(tls))))
    }
}
enum Made {
    One(One),
    Many(Hub),
}

/// What is wrong with a server that did not prove who it is. There is no way around this page.
fn untrusted(host: &str, e: &io::Error) -> Broken {
    let (title, text) = match Fault::of(e) {
        Some(Fault::Untrusted(reason)) => {
            let why = match reason {
                Reason::Name => format!("The certificate that it showed is for another name than {host}."),
                Reason::Form => "The certificate that it showed is of a kind that nobody should trust.".to_owned(),
                Reason::Path(10) => "The certificate that it showed has run out.".to_owned(),
                Reason::Path(9) => "The certificate that it showed does not count yet. Is the clock of this computer right?".to_owned(),
                Reason::Path(18 | 19) => "It showed a certificate that it made for itself, and nobody this computer trusts stands behind it.".to_owned(),
                other => format!("Nobody this computer trusts stands behind the certificate that it showed: {}.", other.text()),
            };
            return Broken::new(&format!("This is perhaps not {host}"), &format!("{why}\nSomebody could be between this computer and the server, so nothing was sent and nothing is shown."));
        }
        Some(Fault::Version) | Some(Fault::Alert(70)) => ("This server speaks only an old language", format!("{host} has no version of TLS that is still safe.")),
        Some(Fault::Foreign) => ("There is no safe way to this server", format!("{host} does not speak TLS at this address.")),
        _ => ("There is no safe way to this server", format!("{host} and this computer did not agree on how to keep things secret: {e}.")),
    };
    Broken::new(title, &text)
}

/// A connection that carries many questions at a time.
trait Mux: Send {
    fn ask(&mut self, head: &[u8]) -> io::Result<u64>;
    /// Send and take what there is, and wait a moment for it.
    fn turn(&mut self) -> io::Result<()>;
    fn read(&mut self, id: u64, out: &mut Vec<u8>) -> io::Result<Got>;
    fn leave(&mut self, id: u64);
    fn open(&self) -> bool;
    fn lasts(&self) -> bool;
}
impl<S: Read + Write + Send> Mux for h2::Mux<S> {
    fn ask(&mut self, head: &[u8]) -> io::Result<u64> {
        Self::ask(self, head, true, false, |_| ()).map(u64::from)
    }
    fn turn(&mut self) -> io::Result<()> {
        Self::turn(self).map(drop)
    }
    fn read(&mut self, id: u64, out: &mut Vec<u8>) -> io::Result<Got> {
        Self::read(self, id as u32, out)
    }
    fn leave(&mut self, id: u64) {
        Self::leave(self, id as u32);
    }
    fn open(&self) -> bool {
        Self::open(self)
    }
    fn lasts(&self) -> bool {
        Self::lasts(self)
    }
}
impl Mux for bu_http3::Mux<Datagrams> {
    fn ask(&mut self, head: &[u8]) -> io::Result<u64> {
        Self::ask(self, head, false, |_| ())
    }
    fn turn(&mut self) -> io::Result<()> {
        Self::turn(self, TICK).map(drop)
    }
    fn read(&mut self, id: u64, out: &mut Vec<u8>) -> io::Result<Got> {
        Self::read(self, id, out)
    }
    fn leave(&mut self, id: u64) {
        Self::leave(self, id);
    }
    fn open(&self) -> bool {
        Self::open(self)
    }
    fn lasts(&self) -> bool {
        Self::lasts(self) && self.fresh()
    }
}

/// Start the thread that owns a connection of this kind.
fn hub(mut mux: impl Mux + 'static, third: bool) -> Hub {
    let (ask, asked) = channel::<Question>();
    let alive = Arc::new(AtomicBool::new(true));
    let own = alive.clone();
    std::thread::spawn(move || {
        let error = carry(&mut mux, &asked, &own).err().map_or(ErrorKind::ConnectionReset, |e| e.kind());
        own.store(false, Relaxed);
        // Whoever asked meanwhile asks again on another connection.
        while let Ok(q) = asked.recv_timeout(Duration::from_millis(50)) {
            let _ = q.answer.send(Err(error.into()));
        }
    });
    Hub { ask, alive, third }
}
fn carry(mux: &mut impl Mux, asked: &Receiver<Question>, alive: &AtomicBool) -> io::Result<()> {
    let mut open: HashMap<u64, Sender<io::Result<Vec<u8>>>> = HashMap::new();
    let mut heard = Instant::now();
    let mut held: Option<Question> = None;
    loop {
        if !mux.lasts() {
            alive.store(false, Relaxed);
            if open.is_empty() {
                return Ok(());
            }
        }
        while mux.open() {
            let next = match held.take() {
                Some(q) => q,
                None if open.is_empty() => match asked.recv_timeout(IDLE) {
                    Ok(q) => q,
                    Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return Ok(()),
                },
                None => match asked.try_recv() {
                    Ok(q) => q,
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                },
            };
            if open.is_empty() {
                heard = Instant::now();
            }
            match mux.ask(&next.head) {
                Ok(id) => drop(open.insert(id, next.answer)),
                Err(e) => drop(next.answer.send(Err(e))),
            }
        }
        let turned = mux.turn();
        let ids: Vec<u64> = open.keys().copied().collect();
        for id in ids {
            loop {
                let mut part = Vec::new();
                let (out, ended) = match mux.read(id, &mut part) {
                    Ok(Got::Nothing) => break,
                    Ok(Got::Bytes) => (Ok(part), false),
                    Ok(Got::End) => (Ok(Vec::new()), true),
                    Err(e) => (Err(e), true),
                };
                heard = Instant::now();
                let gone = open.get(&id).is_none_or(|to| to.send(out).is_err());
                if ended || gone {
                    mux.leave(id);
                    open.remove(&id);
                    break;
                }
            }
        }
        if let Err(e) = turned {
            alive.store(false, Relaxed);
            let kind = e.kind();
            open.drain().for_each(|(_, to)| drop(to.send(Err(kind.into()))));
            return Err(e);
        }
        if !open.is_empty() && heard.elapsed() > PATIENCE {
            alive.store(false, Relaxed);
            open.drain().for_each(|(_, to)| drop(to.send(Err(ErrorKind::TimedOut.into()))));
            return Err(ErrorKind::TimedOut.into());
        }
    }
}

/// The socket of a connection over QUIC.
struct Datagrams(UdpSocket);
impl bu_quic::Wire for Datagrams {
    fn send(&mut self, datagram: &[u8]) -> io::Result<()> {
        match self.0.send(datagram) {
            Err(e) if e.kind() == ErrorKind::ConnectionRefused => Err(e),
            // One that finds no room is lost like any other.
            _ => Ok(()),
        }
    }
    fn receive(&mut self, buffer: &mut [u8], wait: Duration) -> io::Result<Option<usize>> {
        let quiet = |e: &io::Error| matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted);
        match self.0.recv(buffer) {
            Err(e) if quiet(&e) => {}
            other => return other.map(Some),
        }
        if wait.is_zero() {
            return Ok(None);
        }
        self.0.set_nonblocking(false)?;
        self.0.set_read_timeout(Some(wait.max(Duration::from_millis(1))))?;
        let read = self.0.recv(buffer);
        self.0.set_nonblocking(true)?;
        match read {
            Err(e) if quiet(&e) => Ok(None),
            other => other.map(Some),
        }
    }
}

/// Connect over QUIC to the first address of each kind, one after the other.
fn third(addresses: &[SocketAddr], port: u16, host: &str) -> io::Result<Hub> {
    let mut last = io::Error::from(ErrorKind::TimedOut);
    for address in addresses.iter().take(2) {
        let mut address = *address;
        address.set_port(port);
        match meet(address, host) {
            Ok(hub) => return Ok(hub),
            Err(e) => last = e,
        }
    }
    Err(last)
}
fn meet(address: SocketAddr, host: &str) -> io::Result<Hub> {
    let from = if address.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let socket = UdpSocket::bind(from)?;
    socket.connect(address)?;
    socket.set_nonblocking(true)?;
    // Only speedups, so a system without them is no reason to stop.
    let _ = bu_sys::udp::room(&socket, 4 << 20);
    let _ = bu_sys::udp::whole(&socket, address.is_ipv6());
    let connection = bu_quic::Connection::start(Instant::now())?;
    let settings = Settings { protocols: &[bu_http3::NAME], ..Settings::default() };
    let (tls, events) = bu_tls::quic::Client::start(host.as_bytes(), settings, &connection.parameters())?;
    let mut end = bu_quic::Endpoint::new(Datagrams(socket), tls, connection, events);
    let start = Instant::now();
    while !end.connection.complete() {
        if start.elapsed() > THIRD {
            return Err(ErrorKind::TimedOut.into());
        }
        end.pump(Duration::from_millis(20))?;
    }
    let end = end.with(|wire| wire, bu_tls::quic::Client::settled);
    Ok(hub(bu_http3::Mux::new(end)?, true))
}
