//! Connections: HTTP/1.1, HTTP/2, and HTTP/3, each with TLS where the address says so. A request goes over one that is
//! there already, where it can.
//!
//! No server holds anybody here. A connection is made by a thread of its own, and whoever asked for it looks every few
//! hundredths of a second whether somebody still wants the answer. A header has to be there as a whole after a while, and a
//! body has to go on. Each tab has its own connections, so what one tab waits for holds back no other.

use crate::ask::{Feed, Post};
use crate::known::Known;
use crate::{lock, may, Broken, Space, Who};
use breener_url::Url;
use bu_http::h2::{self, Got};
use bu_http::{Request, Response};
use bu_inet::{race, Family, HEAD_START};
use bu_tls::{Client, Fault, Reason, Settings};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long servers have.
#[derive(Clone, Copy)]
pub struct Limits {
    /// For a connection, with TLS.
    pub connect: Duration,
    /// For the whole header of an answer, from the question on.
    pub head: Duration,
    /// For each part of `STEP` bytes of a body, not counting the time in which nobody here wants more.
    pub step: Duration,
}
impl Default for Limits {
    fn default() -> Self {
        Self { connect: Duration::from_secs(20), head: Duration::from_secs(45), step: Duration::from_secs(30) }
    }
}
const STEP: usize = 1024;
/// How long any wait goes on before somebody looks whether it still has a purpose.
pub const LOOK: Duration = Duration::from_millis(50);
/// How long a connection stays when nobody uses it.
const IDLE: Duration = Duration::from_secs(50);
/// How long one that carries many answers waits for the next bytes before it looks for new questions.
const TICK: Duration = Duration::from_millis(3);
/// HTTP/3 has to be there soon, as there is another way.
const THIRD: Duration = Duration::from_millis(1500);
/// RFC 9112 leaves the number to the client, and this is what servers are used to.
const AT_ONCE: usize = 6;
/// How many connections of a tab stay without a use, and how many of those that carry many answers it has.
const SPARE: usize = 48;
const HUBS: usize = 48;
/// Those over QUIC keep up to 20 MB of their own for what nobody took yet.
const THIRDS: usize = 8;
/// How many connections may be in the making for one tab. A server that says nothing keeps each of them for a while.
const MAKING: usize = 64;
/// How much of one answer waits for its reader, and of all answers together. What is more stays with the server.
const WAITING: usize = 256 << 10;
const LOOSE: usize = 128 << 20;

/// Whether anybody still waits for an answer.
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);
impl Stop {
    pub fn set(&self) {
        self.0.store(true, Relaxed);
    }
    pub fn is_set(&self) -> bool {
        self.0.load(Relaxed)
    }
    pub fn check(&self) -> io::Result<()> {
        if self.is_set() { Err(io::Error::other("nobody waits for this any more")) } else { Ok(()) }
    }
}

/// What a server still has to do, and by when.
struct Clock {
    stop: Stop,
    /// By when all has to be there, for a connection or a header.
    until: Option<Instant>,
    step: Duration,
    /// For how long a body was waited for since its last `STEP` bytes, and how many bytes came since then.
    waited: Duration,
    came: usize,
}
impl Clock {
    fn new(stop: Stop, limit: Duration, step: Duration) -> Self {
        Self { stop, until: Some(Instant::now() + limit), step, waited: Duration::ZERO, came: 0 }
    }
    /// The header is there.
    fn body(&mut self) {
        (self.until, self.waited, self.came) = (None, Duration::ZERO, 0);
    }
    /// Something more of the question went out, so the answer has all of its time again.
    fn sent(&mut self, limit: Duration) {
        if self.until.is_some() {
            self.until = Some(Instant::now() + limit);
        }
    }
    fn came(&mut self, bytes: usize) {
        self.came += bytes;
        if self.came >= STEP {
            (self.waited, self.came) = (Duration::ZERO, 0);
        }
    }
    fn waited(&mut self, time: Duration) -> io::Result<()> {
        self.stop.check()?;
        self.waited += time;
        let late = match self.until {
            Some(t) => Instant::now() >= t,
            None => self.waited >= self.step,
        };
        if late { Err(ErrorKind::TimedOut.into()) } else { Ok(()) }
    }
}
/// The connection below TLS. Its clock belongs to whoever uses it at the moment, and without one it waits for nobody.
struct Line {
    tcp: TcpStream,
    clock: Arc<Mutex<Option<Clock>>>,
}
fn pause(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted)
}
impl Line {
    fn patiently(&mut self, mut go: impl FnMut(&mut TcpStream) -> io::Result<usize>, reads: bool) -> io::Result<usize> {
        loop {
            let start = Instant::now();
            let result = go(&mut self.tcp);
            let mut clock = lock(&self.clock);
            let Some(clock) = clock.as_mut() else { return result };
            match result {
                Err(e) if pause(&e) => clock.waited(start.elapsed())?,
                Ok(n) => {
                    if reads {
                        clock.waited(start.elapsed())?;
                        clock.came(n);
                    }
                    return Ok(n);
                }
                e => return e,
            }
        }
    }
}
impl Read for Line {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.patiently(|tcp| tcp.read(out), true)
    }
}
impl Write for Line {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.patiently(|tcp| tcp.write(data), false)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

trait Both: Read + Write + Send {}
impl<T: Read + Write + Send> Both for T {}
/// A connection that carries one answer at a time.
struct One {
    line: BufReader<Box<dyn Both>>,
    clock: Arc<Mutex<Option<Clock>>>,
    space: Space,
    _seat: Seat,
}
/// One of the few connections to a server. It is free again when this goes away, whatever the reason.
struct Seat(Arc<AtomicUsize>);
impl Seat {
    fn take(count: &Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Relaxed);
        Self(count.clone())
    }
}
impl Drop for Seat {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

/// What a request says in every case. The name says no more than what nearly every other one does.
const AGENT: &[u8] = b"Mozilla/5.0";
const ACCEPT: &[u8] = b"text/html,application/xhtml+xml,application/xml;q=0.9,image/webp,image/png,image/svg+xml,*/*;q=0.8";

/// A question for a connection that carries many, and where the answer goes: as it comes, and an empty part at its end.
struct Question {
    head: Vec<u8>,
    body: Option<Feed>,
    answer: To,
}
/// The side of an answer that the connection has.
struct To {
    parts: Sender<io::Result<Vec<u8>>>,
    flow: Arc<Flow>,
}
#[derive(Default)]
struct Flow {
    /// How many bytes wait for the reader.
    waiting: AtomicUsize,
    gone: AtomicBool,
    /// How many parts of the question went out.
    sent: AtomicUsize,
}
#[derive(Clone)]
struct Hub {
    ask: Sender<Question>,
    alive: Arc<AtomicBool>,
    third: bool,
    space: Space,
}
enum Way {
    /// Someone connects, and all others wait for that.
    Connecting,
    Many(Hub),
    Single { idle: Vec<(One, Instant)>, count: Arc<AtomicUsize> },
    /// Why there is no way for somebody at this distance.
    Failed(String, Instant, u8),
}
/// TLS, the host, the port, and the tab.
type Key = (bool, String, u16, u32);
pub struct Pool {
    ways: Mutex<HashMap<Key, (Way, Instant)>>,
    /// How many connections are in the making, for each tab.
    making: Mutex<HashMap<u32, Arc<AtomicUsize>>>,
    change: Condvar,
    limits: Limits,
    /// What all connections that carry many answers hold for their readers.
    loose: Arc<AtomicUsize>,
    pub known: Arc<Known>,
}

enum Carrier {
    One(One, Key),
    Many(Hub),
}
/// The header of an answer, and the rest of it on its way.
pub struct Answer {
    pub status: u16,
    /// With names in small letters.
    pub headers: Vec<(String, String)>,
    pub space: Space,
    pub response: Response,
    body: Body,
}
enum Body {
    One(One, Key, Arc<Pool>),
    Many(Parts),
}
impl Answer {
    /// The lines of a field that can be repeated, as they came.
    pub fn lines(&self, name: &'static [u8]) -> Vec<Vec<u8>> {
        self.response.headers(name).map(<[u8]>::to_vec).collect()
    }
    /// What `Content-Disposition` calls it.
    pub fn name(&self) -> Option<Vec<u8>> {
        self.response.disposition()
    }
    /// The body without its codings.
    pub fn copy(self, out: &mut impl Write) -> io::Result<()> {
        // Every coding has a memory of its own, and no honest server uses more than one.
        let codings = self.headers.iter().filter(|h| h.0 == "content-encoding" || h.0 == "transfer-encoding").flat_map(|h| h.1.split(','));
        if codings.filter(|c| !matches!(&*c.trim().to_ascii_lowercase(), "" | "identity" | "chunked")).count() > 1 {
            return Err(io::Error::other("it is packed more than once"));
        }
        match self.body {
            Body::One(mut one, key, pool) => {
                let lasts = self.response.lasts();
                let done = self.response.copy_decoded(&mut one.line, out, true, true);
                // After a part of a body, the rest of it would be the start of the next answer.
                pool.back(key, (lasts && done.is_ok()).then_some(one));
                done.map(drop)
            }
            Body::Many(mut parts) => self.response.copy_decoded(&mut parts, out, true, false).map(drop),
        }
    }
    /// Read the rest, which nobody wants, only to use the connection again.
    pub fn finish(mut self) {
        let soon = Some(Instant::now() + Duration::from_millis(300));
        match &mut self.body {
            Body::One(one, ..) => {
                if let Some(c) = lock(&one.clock).as_mut() {
                    c.until = soon;
                }
            }
            Body::Many(parts) => parts.clock.until = soon,
        }
        let _ = self.copy(&mut Few(64 << 10));
    }
}
/// Takes so many bytes, and then no more.
struct Few(usize);
impl Write for Few {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0 = self.0.checked_sub(data.len()).ok_or(ErrorKind::WriteZero)?;
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// What comes of one answer among many.
struct Parts {
    from: Receiver<io::Result<Vec<u8>>>,
    flow: Arc<Flow>,
    clock: Clock,
    part: Vec<u8>,
    at: usize,
    ended: bool,
    /// How many parts of the question had gone out when somebody looked, and how long an answer may take after them.
    sent: (usize, Duration),
}
impl Parts {
    fn next(&mut self) -> io::Result<Vec<u8>> {
        loop {
            let start = Instant::now();
            let came = self.from.recv_timeout(LOOK);
            let sent = self.flow.sent.load(Relaxed);
            if sent != self.sent.0 {
                self.sent.0 = sent;
                self.clock.sent(self.sent.1);
            }
            self.clock.waited(start.elapsed())?;
            match came {
                Ok(part) => {
                    let part = part?;
                    self.flow.waiting.fetch_sub(part.len(), Relaxed);
                    self.clock.came(part.len());
                    return Ok(part);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(ErrorKind::ConnectionReset.into()),
            }
        }
    }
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
            self.part = Vec::new();
            self.part = self.next()?;
            self.ended = self.part.is_empty();
        }
        Ok(&self.part[self.at..])
    }
    fn consume(&mut self, n: usize) {
        self.at += n;
    }
}
impl Drop for Parts {
    fn drop(&mut self) {
        self.flow.gone.store(true, Relaxed);
    }
}

/// The number of a tab, and that of the jar with what it knows.
pub type Seen = (u32, u32);
impl Pool {
    /// What servers said about themselves lies in DIR, which this program only reads if it is not OURS.
    pub fn new(dir: Option<&Path>, ours: bool, limits: Limits) -> Self {
        Self { ways: Mutex::default(), making: Mutex::default(), change: Condvar::new(), limits, loose: Arc::default(), known: Arc::new(Known::new(dir, ours)) }
    }

    /// Ask for an address, or send something there, for a TAB and what it knows, and as WHO, until STOP.
    pub fn ask(self: &Arc<Self>, url: &Url, extra: &[(&str, Vec<u8>)], post: Option<&Post>, tab: Seen, who: &Who, stop: &Stop) -> Result<Answer, Broken> {
        let bad = |_| Broken::new("This address makes no sense", "It has signs in it that no server could read.");
        let mut r = Request::new(if post.is_some() { b"POST" } else { b"GET" }, url.authority().as_bytes(), url.target().as_bytes()).map_err(bad)?;
        let usual: [(&[u8], &[u8]); 3] = [(b"User-Agent", AGENT), (b"Accept", ACCEPT), (b"Accept-Encoding", b"gzip, deflate, br, zstd")];
        for (name, value) in usual {
            r.set(name, value).map_err(bad)?;
        }
        for (name, value) in extra {
            r.set(name.as_bytes(), value).map_err(bad)?;
        }
        if let Some(post) = post {
            r.set(b"Content-Type", post.kind.as_bytes()).map_err(bad)?;
            r.set(b"Content-Length", post.size().to_string().as_bytes()).map_err(bad)?;
        }
        let mut head = Vec::new();
        r.send(&mut head, None).map_err(bad)?;
        let mut last = io::Error::from(ErrorKind::ConnectionReset);
        // A connection can end just as a question goes out. To ask for a file twice does no harm.
        for turn in 0..4 {
            // What is sent goes over a connection that nobody left waiting, as one that just ended would leave it open whether
            // the server has it.
            let way = self.way(url, tab, who, stop, turn > 0 || post.is_some())?;
            let space = match &way {
                Carrier::One(one, _) => &one.space,
                Carrier::Many(hub) => &hub.space,
            };
            may(who, &url.scheme, Some(space)).map_err(|why| Broken(why.into()))?;
            match self.try_once(way, &head, post.map(Post::feed), stop) {
                Ok(a) => return Ok(a),
                Err(e) => last = e,
            }
            if stop.is_set() {
                return Err(Broken(String::new()));
            }
            // Nobody heard the question.
            if last.kind() == ErrorKind::NotConnected {
                continue;
            }
            if post.is_some() || !matches!(last.kind(), ErrorKind::ConnectionReset | ErrorKind::UnexpectedEof | ErrorKind::BrokenPipe | ErrorKind::ConnectionAborted) {
                break;
            }
        }
        if pause(&last) {
            return Err(Broken::new("The server does not answer", &format!("{} took the question, and did not say all that an answer begins with in {} seconds.", url.shown_host(), self.limits.head.as_secs())));
        }
        if post.is_some() {
            return Err(Broken::new("The server did not answer", &format!("It may be that {} has what was sent, and it may be that it has not: {last}.", url.shown_host())));
        }
        Err(Broken::new("The server did not answer", &format!("{} took the question, and then: {last}.", url.shown_host())))
    }
    fn try_once(self: &Arc<Self>, way: Carrier, head: &[u8], body: Option<Feed>, stop: &Stop) -> io::Result<Answer> {
        let mut raw = Vec::new();
        let clock = Clock::new(stop.clone(), self.limits.head, self.limits.step);
        let (response, body, space) = match way {
            Carrier::One(mut one, key) => {
                *lock(&one.clock) = Some(clock);
                let to = one.line.get_mut();
                let sent = to.write_all(head).and_then(|()| match body {
                    Some(mut feed) => {
                        let mut part = vec![0; 1 << 16];
                        loop {
                            let n = feed.read(&mut part).map_err(|e| io::Error::other(format!("a file could not be read, {e}")))?;
                            if n == 0 {
                                return Ok(());
                            }
                            // A server that does not want the rest says so, and does not read it.
                            if let Err(e) = to.write_all(&part[..n]) {
                                return if stop.is_set() || pause(&e) { Err(e) } else { Ok(()) };
                            }
                            if let Some(c) = lock(&one.clock).as_mut() {
                                c.sent(self.limits.head);
                            }
                        }
                    }
                    None => Ok(()),
                }).and_then(|()| to.flush().or(Ok(())));
                // A server that closed the connection meanwhile says nothing at all, and is asked again.
                let begun = sent.and_then(|()| if one.line.fill_buf()?.is_empty() { Err(ErrorKind::ConnectionReset.into()) } else { Ok(()) });
                let read = begun.and_then(|()| Response::read_raw(&mut one.line, false, &mut raw));
                let response = match read {
                    Ok(r) => r,
                    Err(e) => {
                        drop(one);
                        self.change.notify_all();
                        return Err(e);
                    }
                };
                if let Some(c) = lock(&one.clock).as_mut() {
                    c.body();
                }
                let space = one.space.clone();
                (response, Body::One(one, key, self.clone()), space)
            }
            Carrier::Many(hub) => {
                let (to, from) = channel();
                let flow = Arc::new(Flow::default());
                let gone = || io::Error::from(ErrorKind::NotConnected);
                hub.ask.send(Question { head: head.to_vec(), body, answer: To { parts: to, flow: flow.clone() } }).map_err(|_| gone())?;
                let mut parts = Parts { from, flow, clock, part: Vec::new(), at: 0, ended: false, sent: (0, self.limits.head) };
                let read = if hub.third { Response::read_three } else { Response::read_two };
                let response = read(&mut parts, false, &mut raw)?;
                parts.clock.body();
                (response, Body::Many(parts), hub.space)
            }
        };
        let mut headers = Vec::new();
        for row in raw.split(|b| *b == b'\n').skip(1) {
            let row = String::from_utf8_lossy(row);
            if let Some((name, value)) = row.trim_end().split_once(':') {
                headers.push((name.to_ascii_lowercase(), value.trim().to_owned()));
            }
        }
        Ok(Answer { status: response.status, headers, space, response, body })
    }

    /// A way to the server of an address, which is a new one only if there is none. After one that turned out to be dead,
    /// none that waited is used: AFRESH.
    fn way(self: &Arc<Self>, url: &Url, (tab, jar): Seen, who: &Who, stop: &Stop, afresh: bool) -> Result<Carrier, Broken> {
        let key: Key = (url.scheme == "https", url.host.clone(), url.port(), tab);
        let waited = Instant::now();
        let mut old = Vec::new();
        let mut ways = lock(&self.ways);
        sweep(&mut ways, tab, &mut old);
        let mut made: Option<Receiver<Result<Carrier, Broken>>> = None;
        loop {
            if stop.is_set() {
                return Err(Broken(String::new()));
            }
            if let Some(done) = &made {
                match done.try_recv() {
                    Ok(result) => return result,
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => return Err(Broken::new("There is no way to this server", "This computer has no room for one more connection.")),
                }
            } else {
                let now = Instant::now();
                let own = ways.get_mut(&key);
                let first = match own {
                    Some((Way::Many(hub), used)) if hub.alive.load(Relaxed) => {
                        *used = now;
                        return Ok(Carrier::Many(hub.clone()));
                    }
                    Some((Way::Single { idle, count }, used)) => {
                        *used = now;
                        let before = idle.len();
                        if afresh {
                            old.append(idle);
                        }
                        while let Some((one, since)) = idle.pop() {
                            if since.elapsed() < IDLE {
                                return Ok(Carrier::One(one, key));
                            }
                            old.push((one, since));
                        }
                        (count.load(Relaxed) < AT_ONCE + before).then(|| Some(Seat::take(count)))
                    }
                    Some((Way::Connecting, _)) => None,
                    // Whoever waited for that connection has the same answer.
                    Some((Way::Failed(why, at, depth), _)) if *at > waited && *depth == who.depth() => return Err(Broken(why.clone())),
                    _ => Some(None),
                };
                let making = {
                    let mut all = lock(&self.making);
                    all.retain(|t, n| *t == tab || n.load(Relaxed) > 0);
                    all.entry(tab).or_default().clone()
                };
                if let Some(seat) = first.filter(|_| making.load(Relaxed) < MAKING) {
                    if seat.is_none() {
                        ways.insert(key.clone(), (Way::Connecting, now));
                    }
                    let thirds = ways.iter().filter(|(k, w)| k.3 == tab && matches!(&w.0, Way::Many(h) if h.third)).count();
                    let (tell, told) = channel();
                    let own_key = key.clone();
                    let (pool, key, url, who) = (self.clone(), key.clone(), url.clone(), who.clone());
                    let making = Seat::take(&making);
                    let work = move || {
                        let _making = making;
                        pool.make(key, jar, &url, &who, seat, thirds < THIRDS, &tell);
                    };
                    if std::thread::Builder::new().stack_size(1 << 20).spawn(work).is_err() {
                        // No thread is left. What the closure had, such as the seat, is gone with it.
                        if matches!(ways.get(&own_key), Some((Way::Connecting, _))) {
                            ways.remove(&own_key);
                        }
                    }
                    made = Some(told);
                }
            }
            ways = self.change.wait_timeout(ways, LOOK).unwrap_or_else(PoisonError::into_inner).0;
        }
    }
    /// Connect, and tell whoever waits. SEAT is the place of one more connection to a server that has some already.
    fn make(self: &Arc<Self>, key: Key, jar: u32, url: &Url, who: &Who, seat: Option<Seat>, third: bool, tell: &Sender<Result<Carrier, Broken>>) {
        let first = seat.is_none();
        let made = self.connect(url, jar, who, third);
        let now = Instant::now();
        let mut ways = lock(&self.ways);
        let out = match made {
            Ok(Made::Many(hub)) => {
                // It may speak of something newer than it did before.
                ways.insert(key, (Way::Many(hub.clone()), now));
                Ok(Carrier::Many(hub))
            }
            Ok(Made::One(line, clock, space)) => {
                let seat = seat.unwrap_or_else(|| {
                    let count = Arc::default();
                    let seat = Seat::take(&count);
                    ways.insert(key.clone(), (Way::Single { idle: Vec::new(), count }, now));
                    seat
                });
                Ok(Carrier::One(One { line, clock, space, _seat: seat }, key))
            }
            Err(e) => {
                if first {
                    ways.insert(key, (Way::Failed(e.0.clone(), now, who.depth()), now));
                }
                Err(e)
            }
        };
        drop(ways);
        // One that came too late for whoever wanted it is good for the next.
        if let Err(std::sync::mpsc::SendError(Ok(Carrier::One(one, key)))) = tell.send(out) {
            return self.back(key, Some(one));
        }
        self.change.notify_all();
    }
    /// Have a connection of HTTP/2 without TLS to a server of a test, or one that says that it is HTTP/3.
    #[cfg(test)]
    pub fn try_second(&self, url: &Url, tab: u32, third: bool) {
        let loose = self.loose.clone();
        let hub = if third {
            hub(Third::default(), true, Space::Own, loose)
        } else {
            let tcp = TcpStream::connect((&*url.host, url.port())).unwrap();
            tcp.set_read_timeout(Some(TICK)).unwrap();
            hub(h2::Mux::new(Line { tcp, clock: Arc::default() }), false, Space::Own, loose)
        };
        lock(&self.ways).insert((false, url.host.clone(), url.port(), tab), (Way::Many(hub), Instant::now()));
    }
    /// Give a connection back, or say that it is no more.
    fn back(&self, key: Key, one: Option<One>) {
        let mut ways = lock(&self.ways);
        let mut left = one.map(|o| (o, Instant::now()));
        if let Some((Way::Single { idle, .. }, _)) = ways.get_mut(&key) {
            if let Some((one, _)) = &mut left {
                *lock(&one.clock) = None;
            }
            idle.extend(left.take());
        }
        drop(ways);
        drop(left);
        self.change.notify_all();
    }

    fn connect(&self, url: &Url, jar: u32, who: &Who, over_udp: bool) -> Result<Made, Broken> {
        let host = url.host.trim_matches(['[', ']']);
        let shown = url.shown_host();
        let start = Instant::now();
        let addresses = bu_inet::endpoints(host.as_bytes(), url.port()).map_err(|e| match bu_inet::lookup_reason(&e) {
            bu_inet::NO_ANSWER => Broken::new("The network does not answer", &format!("No server for names could be asked where {shown} is. Is this computer connected?")),
            _ => Broken::new("There is no such place", &format!("Nobody knows the name {shown}. Is it written correctly?")),
        })?;
        // The name can lead elsewhere each time, so this is looked at for each connection.
        let mut refused = None;
        let addresses: Vec<SocketAddr> = addresses.into_iter().filter(|a| may(who, &url.scheme, Some(&Space::of(a.ip()))).map_err(|why| refused = Some(why)).is_ok()).collect();
        if let (true, Some(why)) = (addresses.is_empty(), refused) {
            return Err(Broken(why.into()));
        }
        let addresses = Family::Any.order(&addresses);
        if url.scheme == "https" && over_udp {
            if let Some(port) = self.known.third(url, jar) {
                match third(&addresses, port, host, &self.loose) {
                    Ok(hub) => return Ok(Made::Many(hub)),
                    Err(e) if matches!(Fault::of(&e), Some(Fault::Untrusted(_))) => return Err(untrusted(&shown, &e)),
                    Err(_) => self.known.forget_third(url, jar),
                }
            }
        }
        let limit = self.limits.connect;
        let silent = || Broken::new("The server does not answer", &format!("{shown} said nothing for {} seconds.", limit.as_secs()));
        let tcp = race(&addresses, HEAD_START, Some(limit)).map_err(|e| match e.kind() {
            ErrorKind::TimedOut | ErrorKind::WouldBlock => silent(),
            ErrorKind::ConnectionRefused => Broken::new("Nobody is there", &format!("{shown} is a computer that serves no pages at this address.")),
            _ => Broken::new("The server cannot be reached", &format!("The way to {shown} is not open: {e}.")),
        })?;
        let broke = |e: io::Error| Broken::new("The server cannot be reached", &format!("The connection to {shown} broke: {e}."));
        tcp.set_read_timeout(Some(LOOK)).and_then(|()| tcp.set_write_timeout(Some(LOOK))).map_err(broke)?;
        let space = Space::of(tcp.peer_addr().map_err(broke)?.ip());
        let clock = Arc::new(Mutex::new(None));
        let line = Line { tcp, clock: clock.clone() };
        if url.scheme != "https" {
            return Ok(Made::One(BufReader::new(Box::new(line)), clock, space));
        }
        *lock(&clock) = Some(Clock::new(Stop::default(), limit.saturating_sub(start.elapsed()).max(limit / 4), self.limits.step));
        let settings = Settings { protocols: &[b"h2", b"http/1.1"], ..Settings::default() };
        let tls = Client::connect(line, host.as_bytes(), &settings).map_err(|e| if pause(&e) { silent() } else { untrusted(&shown, &e) })?;
        *lock(&clock) = None;
        if tls.protocol() == Some(b"h2") {
            // Writes are few and small here, and what a server does not take for so long is lost.
            let tcp = &tls.get_ref().tcp;
            tcp.set_read_timeout(Some(TICK)).and_then(|()| tcp.set_write_timeout(Some(limit))).map_err(broke)?;
            return Ok(Made::Many(hub(h2::Mux::new(tls), false, space, self.loose.clone())));
        }
        Ok(Made::One(BufReader::new(Box::new(tls)), clock, space))
    }
}
enum Made {
    One(BufReader<Box<dyn Both>>, Arc<Mutex<Option<Clock>>>, Space),
    Many(Hub),
}
/// Forget what is no way any more, and the oldest ones where a tab has too many that do nothing. OLD takes what has to
/// go away, as that can take a moment.
fn sweep(ways: &mut HashMap<Key, (Way, Instant)>, tab: u32, old: &mut Vec<(One, Instant)>) {
    let (mut spare, mut hubs) = (Vec::new(), Vec::new());
    for (key, (way, used)) in ways.iter_mut() {
        match way {
            Way::Single { idle, .. } => {
                old.extend(idle.extract_if(.., |i| i.1.elapsed() >= IDLE));
                spare.extend(idle.iter().filter(|_| key.3 == tab).map(|i| i.1));
            }
            Way::Many(_) if key.3 == tab => hubs.push(*used),
            _ => {}
        }
    }
    // The time after which each of them may stay.
    let border = |mut all: Vec<Instant>, most: usize| {
        all.sort_unstable();
        all.len().checked_sub(most).filter(|n| *n > 0).map(|n| all[n - 1])
    };
    let (spare, hubs) = (border(spare, SPARE), border(hubs, HUBS));
    ways.retain(|key, (way, used)| match way {
        Way::Connecting => true,
        Way::Failed(..) => used.elapsed() < Duration::from_secs(1),
        Way::Many(hub) => {
            if key.3 == tab && hubs.is_some_and(|b| *used <= b) {
                // It ends when its last answer did.
                hub.alive.store(false, Relaxed);
            }
            hub.alive.load(Relaxed)
        }
        Way::Single { idle, count } => {
            if key.3 == tab {
                old.extend(idle.extract_if(.., |i| spare.is_some_and(|b| i.1 <= b)));
            }
            !idle.is_empty() || count.load(Relaxed) > 0
        }
    });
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
    /// BODY says whether more of the question follows.
    fn ask(&mut self, head: &[u8], body: bool) -> io::Result<u64>;
    /// How much more of a question the server takes now, and None if it wants no more.
    fn room(&self, id: u64) -> Option<usize>;
    fn part(&mut self, id: u64, data: &[u8]);
    fn finish(&mut self, id: u64);
    /// Send and take what there is, and wait a moment for it.
    fn turn(&mut self) -> io::Result<()>;
    fn read(&mut self, id: u64, out: &mut Vec<u8>) -> io::Result<Got>;
    fn leave(&mut self, id: u64);
    fn open(&self) -> bool;
    fn lasts(&self) -> bool;
    /// How many bytes it holds that nobody read yet, beyond what its own limits are good for.
    fn unread(&self) -> usize;
}
impl<S: Read + Write + Send> Mux for h2::Mux<S> {
    fn ask(&mut self, head: &[u8], body: bool) -> io::Result<u64> {
        Self::ask(self, head, true, body, |_| ()).map(u64::from)
    }
    fn room(&self, id: u64) -> Option<usize> {
        Self::room(self, id as u32)
    }
    fn part(&mut self, id: u64, data: &[u8]) {
        Self::part(self, id as u32, data);
    }
    fn finish(&mut self, id: u64) {
        Self::finish(self, id as u32);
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
    fn unread(&self) -> usize {
        Self::unread(self)
    }
}
impl Mux for bu_http3::Mux<Datagrams> {
    fn ask(&mut self, head: &[u8], body: bool) -> io::Result<u64> {
        Self::ask(self, head, body, |_| ())
    }
    fn room(&self, id: u64) -> Option<usize> {
        Self::room(self, id)
    }
    fn part(&mut self, id: u64, data: &[u8]) {
        Self::part(self, id, data);
    }
    fn finish(&mut self, id: u64) {
        Self::finish(self, id);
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
    fn unread(&self) -> usize {
        0
    }
}

/// What a connection of HTTP/3 looks like from here whose first answer drips, and whose third one never comes.
#[cfg(test)]
#[derive(Default)]
struct Third(u64, HashMap<u64, usize>);
#[cfg(test)]
impl Mux for Third {
    fn ask(&mut self, _: &[u8], _: bool) -> io::Result<u64> {
        self.0 += 1;
        Ok(self.0)
    }
    fn room(&self, _: u64) -> Option<usize> {
        None
    }
    fn part(&mut self, _: u64, _: &[u8]) {}
    fn finish(&mut self, _: u64) {}
    fn turn(&mut self) -> io::Result<()> {
        std::thread::sleep(TICK);
        Ok(())
    }
    fn read(&mut self, id: u64, out: &mut Vec<u8>) -> io::Result<Got> {
        let n = self.1.entry(id).or_default();
        *n += 1;
        match (id, *n) {
            (3, _) => return Ok(Got::Nothing),
            (_, 1) => out.extend(b"HTTP/3 200\r\n\r\n"),
            (1, n) if n % 30 == 0 => out.push(b'x'),
            (1, _) => return Ok(Got::Nothing),
            (_, 2) => out.extend(b"well"),
            _ => return Ok(Got::End),
        }
        Ok(Got::Bytes)
    }
    fn leave(&mut self, _: u64) {}
    fn open(&self) -> bool {
        true
    }
    fn lasts(&self) -> bool {
        true
    }
    fn unread(&self) -> usize {
        0
    }
}

/// Start the thread that owns a connection of this kind.
fn hub(mut mux: impl Mux + 'static, third: bool, space: Space, loose: Arc<AtomicUsize>) -> Hub {
    let (ask, asked) = channel::<Question>();
    let alive = Arc::new(AtomicBool::new(true));
    let own = alive.clone();
    std::thread::spawn(move || {
        let mut held = Held(loose, 0);
        let _ = carry(&mut mux, &asked, &own, &mut held);
        own.store(false, Relaxed);
        drop((mux, held));
        // Whoever asked meanwhile asks again on another connection.
        while let Ok(q) = asked.recv_timeout(Duration::from_millis(50)) {
            let _ = q.answer.parts.send(Err(ErrorKind::NotConnected.into()));
        }
    });
    Hub { ask, alive, third, space }
}
/// What a connection holds for its readers, as a part of what all of them do.
struct Held(Arc<AtomicUsize>, usize);
impl Held {
    fn set(&mut self, now: usize) {
        self.0.fetch_add(now, Relaxed);
        self.0.fetch_sub(std::mem::replace(&mut self.1, now), Relaxed);
    }
    /// Whether all of them together hold too much, and this one is a reason for it.
    fn full(&self) -> bool {
        self.1 > 1 << 20 && self.0.load(Relaxed) > LOOSE
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        self.set(0);
    }
}
fn carry(mux: &mut impl Mux, asked: &Receiver<Question>, alive: &AtomicBool, held: &mut Held) -> io::Result<()> {
    let mut open: HashMap<u64, To> = HashMap::new();
    // The questions of which something has still to go out.
    let mut feeds: HashMap<u64, Feed> = HashMap::new();
    let mut heard = Instant::now();
    loop {
        if !mux.lasts() {
            alive.store(false, Relaxed);
        }
        if open.is_empty() && !alive.load(Relaxed) {
            return Ok(());
        }
        while mux.open() {
            let next = match asked.try_recv() {
                Ok(q) => q,
                Err(_) if open.is_empty() => match asked.recv_timeout(Duration::from_secs(1)) {
                    Ok(q) => q,
                    Err(RecvTimeoutError::Timeout) if heard.elapsed() < IDLE => break,
                    Err(_) => return Ok(()),
                },
                Err(_) => break,
            };
            if open.is_empty() {
                heard = Instant::now();
            }
            match mux.ask(&next.head, next.body.is_some()) {
                Ok(id) => {
                    open.insert(id, next.answer);
                    feeds.extend(next.body.map(|b| (id, b)));
                }
                Err(e) => drop(next.answer.parts.send(Err(e))),
            }
        }
        feeds.retain(|&id, feed| {
            let Some(to) = open.get(&id) else { return false };
            let mut part = [0; 16384];
            // Not all at once, so that the other answers go on.
            for _ in 0..16 {
                let Some(room) = mux.room(id) else { return false };
                if room == 0 {
                    return true;
                }
                match feed.read(&mut part[..room.min(16384)]) {
                    Ok(0) => {
                        mux.finish(id);
                        return false;
                    }
                    Ok(n) => mux.part(id, &part[..n]),
                    Err(e) => {
                        let _ = to.parts.send(Err(io::Error::other(format!("a file could not be read, {e}"))));
                        to.flow.gone.store(true, Relaxed);
                        return false;
                    }
                }
                to.flow.sent.fetch_add(1, Relaxed);
                heard = Instant::now();
            }
            true
        });
        let turned = if held.full() {
            std::thread::sleep(TICK);
            heard = Instant::now();
            Ok(())
        } else {
            mux.turn()
        };
        let mut waiting = 0;
        open.retain(|&id, to| {
            loop {
                // A reader that left needs no more, and one that is slow keeps the server waiting.
                if to.flow.gone.load(Relaxed) {
                    mux.leave(id);
                    return false;
                }
                let own = to.flow.waiting.load(Relaxed);
                if own > WAITING {
                    heard = Instant::now();
                    waiting += own;
                    return true;
                }
                let mut part = Vec::new();
                let (out, ended) = match mux.read(id, &mut part) {
                    Ok(Got::Nothing) => {
                        waiting += own;
                        return true;
                    }
                    Ok(Got::Bytes) => (Ok(part), false),
                    Ok(Got::End) => (Ok(Vec::new()), true),
                    Err(e) => (Err(e), true),
                };
                heard = Instant::now();
                to.flow.waiting.fetch_add(out.as_ref().map_or(0, Vec::len), Relaxed);
                let gone = to.parts.send(out).is_err();
                if ended || gone {
                    mux.leave(id);
                    return false;
                }
            }
        });
        held.set(waiting + mux.unread());
        let end = match turned {
            Err(e) => e,
            Ok(()) if !open.is_empty() && heard.elapsed() > IDLE => ErrorKind::TimedOut.into(),
            Ok(()) => continue,
        };
        alive.store(false, Relaxed);
        open.drain().for_each(|(_, to)| drop(to.parts.send(Err(end.kind().into()))));
        return Err(end);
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
fn third(addresses: &[SocketAddr], port: u16, host: &str, loose: &Arc<AtomicUsize>) -> io::Result<Hub> {
    let mut last = io::Error::from(ErrorKind::TimedOut);
    for address in addresses.iter().take(2) {
        let mut address = *address;
        address.set_port(port);
        match meet(address, host, loose) {
            Ok(hub) => return Ok(hub),
            Err(e) => last = e,
        }
    }
    Err(last)
}
fn meet(address: SocketAddr, host: &str, loose: &Arc<AtomicUsize>) -> io::Result<Hub> {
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
    Ok(hub(bu_http3::Mux::new(end)?, true, Space::of(address.ip()), loose.clone()))
}
