//! Servers that want to hold the network, and what a page beside them still gets.

use crate::connect::{Limits, Pool, Stop};
use crate::{serve_with, FromNet, Mode, Need, Part, Places, Post, Question, Reserve, Resume, Space, ToNet, Way, Who, COOKIES, FILES, LONGEST, SERVERS};
use breener_wire::Bytes;
use breener_wire::{receive, send};
use std::io::{PipeWriter, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SHORT: Limits = Limits { connect: Duration::from_millis(800), head: Duration::from_millis(800), step: Duration::from_millis(800) };

/// A server that does this with each connection. What comes back is its port, and how many came.
fn server(go: impl Fn(TcpStream, usize) + Send + Sync + 'static) -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (count, go) = (Arc::new(AtomicUsize::new(0)), Arc::new(go));
    let own = count.clone();
    std::thread::spawn(move || {
        for tcp in listener.incoming().flatten() {
            let (n, go) = (own.fetch_add(1, Relaxed), go.clone());
            std::thread::spawn(move || go(tcp, n));
        }
    });
    (port, count)
}
/// Read one question of HTTP/1.1.
fn question(tcp: &mut TcpStream) -> Option<String> {
    let mut all = Vec::new();
    let mut one = [0];
    while !all.ends_with(b"\r\n\r\n") {
        tcp.read_exact(&mut one).ok()?;
        all.push(one[0]);
    }
    String::from_utf8(all).ok()
}
fn good(mut tcp: TcpStream) {
    while let Some(q) = question(&mut tcp) {
        let body = format!("this is {}", q.split(' ').nth(1).unwrap());
        let _ = tcp.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\r\n{body}", body.len()).as_bytes());
    }
}

/// The network, and what it says.
struct Net {
    to: PipeWriter,
    from: Receiver<FromNet>,
}
#[derive(Debug, Default)]
struct Came {
    bytes: usize,
    text: Vec<u8>,
    error: Option<String>,
    head: bool,
}
impl Net {
    fn new() -> Self {
        Self::at(Places::default())
    }
    fn at(places: Places) -> Self {
        Self::with(places, Reserve::default())
    }
    fn with(places: Places, reserve: Reserve) -> Self {
        let (input, to) = std::io::pipe().unwrap();
        let (mut hear, output) = std::io::pipe().unwrap();
        std::thread::spawn(move || serve_with(input, output, places, SHORT, reserve));
        let (tell, from) = channel();
        std::thread::spawn(move || {
            while let Ok(Some(m)) = receive::<FromNet>(&mut hear) {
                if tell.send(m).is_err() {
                    return;
                }
            }
        });
        Self { to, from }
    }
    fn get_as(&mut self, id: u32, url: String, tab: u32, who: Who) {
        // A part of a page that is there too.
        let way = Way { need: Need::Picture, from: Some(url.clone()), ..Way::person() };
        send(&mut self.to, &ToNet::Get { id, url, site: format!("http://{tab}"), rank: 3, mode: Mode::Usual, tab, who, way }).unwrap();
    }
    fn get(&mut self, id: u32, port: u16, path: &str, tab: u32) {
        self.get_as(id, format!("http://127.0.0.1:{port}/{path}"), tab, Who::Person);
    }
    /// What comes for this one until its end. READS says whether the page takes it.
    fn wait(&mut self, id: u32, within: Duration, reads: bool) -> Option<Came> {
        let (mut all, end) = (Came::default(), Instant::now() + within);
        loop {
            match self.from.recv_timeout(end.saturating_duration_since(Instant::now())).ok()? {
                FromNet::Head { id: i, .. } if i == id => all.head = true,
                FromNet::Body { id: i, part } => {
                    if i == id {
                        all.bytes += part.0.len();
                        all.text.extend(part.0.iter().take(64));
                    }
                    if reads {
                        send(&mut self.to, &ToNet::More { id: i, bytes: part.0.len() as u32 }).unwrap();
                    }
                }
                FromNet::End { id: i, error } if i == id => {
                    all.error = error;
                    return Some(all);
                }
                _ => {}
            }
        }
    }
    /// A good page comes soon.
    fn lives(&mut self, id: u32, port: u16, tab: u32) {
        let start = Instant::now();
        self.get(id, port, "good", tab);
        let came = self.wait(id, Duration::from_secs(2), true).expect("the other tab waits too");
        assert_eq!((came.text.as_slice(), &came.error), (&b"this is /good"[..], &None));
        assert!(start.elapsed() < Duration::from_secs(1));
    }
}
const SOON: Duration = Duration::from_secs(3);

#[test]
fn a_header_that_drips_ends() {
    let (port, _) = server(|mut tcp, _| {
        question(&mut tcp);
        let _ = tcp.write_all(b"HTTP/1.1 200 OK\r\n");
        while tcp.write_all(b"X: y\r\n").is_ok() {
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    let mut net = Net::new();
    net.get(1, port, "", 1);
    let came = net.wait(1, SOON, true).expect("it goes on for ever");
    assert!(came.error.unwrap().starts_with("The server does not answer\n"));
}

#[test]
fn a_body_that_drips_ends_and_a_slow_one_does_not() {
    let (port, _) = server(|mut tcp, _| {
        let fast = question(&mut tcp).unwrap().starts_with("GET /fast");
        let part = vec![b'x'; if fast { 1100 } else { 1 }];
        let _ = tcp.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", 20 * part.len()).as_bytes());
        for _ in 0..20 {
            if tcp.write_all(&part).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    });
    let mut net = Net::new();
    net.get(1, port, "fast", 1);
    net.get(2, port, "slow", 2);
    let slow = net.wait(2, Duration::from_secs(2), true).expect("it goes on");
    assert!(slow.error.unwrap().ends_with("stopped in the middle of it."));
    let fast = net.wait(1, Duration::from_secs(5), true).unwrap();
    assert_eq!(fast.error, None);
}

/// Every worker of one tab waits for a server that says nothing, and another tab loads all the same.
#[test]
fn a_tab_holds_only_its_own_workers() {
    let hang = || server(|mut tcp, _| {
        question(&mut tcp);
        std::thread::sleep(Duration::from_secs(60));
    });
    let (well, _) = server(|tcp, _| good(tcp));
    let bad: Vec<u16> = (0..12).map(|_| hang().0).collect();
    let mut net = Net::new();
    for id in 0..400 {
        net.get(1000 + id, bad[id as usize % bad.len()], "", 1);
    }
    for id in 0..12 {
        net.lives(1 + id, well, 2 + id % 3);
    }
}

#[test]
fn stop_ends_each_wait() {
    // At the header, in a body, and for a connection: the first address is for documentation, and nobody is there.
    let (port, _) = server(|mut tcp, _| {
        if question(&mut tcp).unwrap().starts_with("GET /body") {
            let _ = tcp.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n");
        }
        std::thread::sleep(Duration::from_secs(60));
    });
    let mut net = Net::new();
    net.get(1, port, "head", 1);
    net.get(2, port, "body", 1);
    net.get_as(3, "http://192.0.2.1/".into(), 1, Who::Person);
    std::thread::sleep(Duration::from_millis(200));
    for id in 1..4 {
        let start = Instant::now();
        send(&mut net.to, &ToNet::Stop { id }).unwrap();
        let came = net.wait(id, SOON, true).expect("nobody hears it");
        assert_eq!(came.error, None);
        assert!(start.elapsed() < Duration::from_millis(200), "{id}: {:?}", start.elapsed());
    }
}

/// gzip of very many zeros: each 13 bits make 258 of them.
fn bomb(size: usize) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    let (mut bits, mut have) = (0u64, 0);
    let mut put = |value: u64, n: u32, out: &mut Vec<u8>| {
        bits |= value << have;
        have += n;
        while have >= 8 {
            out.push(bits as u8);
            bits >>= 8;
            have -= 8;
        }
    };
    put(0b011, 3, &mut out);
    put(0b0000_1100, 8, &mut out);
    for _ in 0..size / 258 {
        put(0b1010_0011, 8, &mut out);
        put(0, 5, &mut out);
    }
    put(0, 7 + 8, &mut out);
    out
}
#[test]
fn a_bomb_is_too_large() {
    let packed = bomb(3 * LONGEST);
    let (port, _) = server(move |mut tcp, _| {
        question(&mut tcp);
        let _ = tcp.write_all(format!("HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n", packed.len()).as_bytes());
        let _ = tcp.write_all(&packed);
    });
    let mut net = Net::new();
    net.get(1, port, "", 1);
    let came = net.wait(1, Duration::from_secs(30), true).unwrap();
    assert!(came.error.expect("all of it came").starts_with("This is too large\n"));
    assert!(came.bytes <= LONGEST && came.bytes > LONGEST / 2, "{}", came.bytes);
}

#[test]
fn a_page_that_does_not_read_holds_its_server() {
    let sent = Arc::new(AtomicUsize::new(0));
    let own = sent.clone();
    let (port, _) = server(move |mut tcp, _| {
        question(&mut tcp);
        let _ = tcp.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100000000\r\n\r\n");
        let part = vec![b'x'; 100_000];
        for _ in 0..1000 {
            if tcp.write_all(&part).is_err() {
                return;
            }
            own.fetch_add(part.len(), Relaxed);
        }
    });
    let mut net = Net::new();
    net.get(1, port, "", 1);
    // Longer than the limit for a server, which is not at fault here.
    assert!(net.wait(1, Duration::from_millis(1500), false).is_none());
    let held = sent.load(Relaxed);
    assert!(held < 12_000_000, "{held} bytes came though nobody read them");
    send(&mut net.to, &ToNet::More { id: 1, bytes: 4 << 20 }).unwrap();
    let came = net.wait(1, Duration::from_secs(20), true).unwrap();
    assert_eq!(came.error, None);
}

#[test]
fn a_length_that_lies_is_no_harm() {
    let (port, _) = server(|mut tcp, n| {
        let path = question(&mut tcp).unwrap();
        let length = if path.starts_with("GET /less") { "3".to_owned() } else { u64::MAX.to_string() };
        let _ = tcp.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\nabcdef{n}").as_bytes());
    });
    let mut net = Net::new();
    net.get(1, port, "less", 1);
    let came = net.wait(1, SOON, true).unwrap();
    assert_eq!((&came.text[..], came.error), (&b"abc"[..], None));
    net.get(2, port, "more", 1);
    assert!(net.wait(2, SOON, true).unwrap().error.is_some());
}

/// Connections that break off in every way give their place back, so the seventh goes as the first.
#[test]
fn the_count_of_connections_is_right() {
    let (port, _) = server(|mut tcp, _| {
        // The good way reads its question itself.
        let mut first = [0; 6];
        if !matches!(tcp.peek(&mut first), Ok(6)) || first[5] == b'g' {
            return good(tcp);
        }
        let Some(q) = question(&mut tcp) else { return };
        let path = q.split(' ').nth(1).unwrap().to_owned();
        let _ = match &path[1..2] {
            "a" => tcp.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\nhalf"),
            "b" => tcp.write_all(b"nonsense\r\n\r\n"),
            "c" => tcp.write_all(b"HTTP/1.1 302 Found\r\nLocation: file:///etc/hosts\r\nContent-Length: 90000\r\n\r\nx"),
            "d" => tcp.write_all(b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 4\r\n\r\nxxxx"),
            _ => Ok(std::thread::sleep(Duration::from_secs(9))),
        };
    });
    let mut net = Net::new();
    for id in 0..60 {
        net.get(100 + id, port, ["a", "b", "c", "d", "e"][id as usize % 5], 1);
    }
    for id in 0..60 {
        if id % 5 == 4 {
            send(&mut net.to, &ToNet::Stop { id: 100 + id }).unwrap();
        }
    }
    std::thread::sleep(Duration::from_millis(600));
    for id in 1..20 {
        net.lives(id, port, 1);
    }
}

#[test]
fn nobody_is_led_to_this_computer() {
    let (port, count) = server(|mut tcp, _| {
        let q = question(&mut tcp).unwrap();
        let to = if q.starts_with("GET /file") { "file:///etc/hosts" } else { "/good" };
        if q.starts_with("GET /good") {
            let _ = tcp.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
        } else {
            let _ = tcp.write_all(format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
        }
    });
    let mut net = Net::new();
    // By its number, by other forms of it, and by a name that is looked up first.
    for (id, host) in ["127.0.0.1", "localhost", "2130706433", "0x7f.1", "[::ffff:127.0.0.1]", "0.0.0.0", "[::1]"].into_iter().enumerate() {
        for space in [Space::Public, Space::Private] {
            net.get_as(id as u32, format!("http://{host}:{port}/good"), 1, Who::Page { space });
            let error = net.wait(id as u32, SOON, true).unwrap().error;
            assert!(error.as_ref().is_some_and(|e| e.starts_with("This leads to this computer itself\n")), "{host}: {error:?}");
        }
    }
    assert_eq!(count.load(Relaxed), 0, "somebody came");
    net.get_as(20, format!("http://192.168.1.1:{port}/"), 1, Who::Page { space: Space::Public });
    assert!(net.wait(20, SOON, true).unwrap().error.unwrap().starts_with("This leads into your own network\n"));
    // A page that is there goes on there, and nobody goes from there to a file.
    net.get_as(21, format!("http://127.0.0.1:{port}/on"), 1, Who::Page { space: Space::Own });
    assert_eq!(net.wait(21, SOON, true).unwrap().error, None);
    net.get(22, port, "file", 1);
    let error = net.wait(22, SOON, true).unwrap().error.unwrap();
    assert!(error.starts_with("This leads to a file of this computer\n"), "{error}");
}

/// A server of HTTP/2 without TLS, which answers the first question with a header and then drips, and all others.
fn second(mut tcp: TcpStream) {
    let frame = |kind: u8, flags: u8, id: u32, body: &[u8]| {
        let mut out = (body.len() as u32).to_be_bytes()[1..].to_vec();
        out.extend([kind, flags]);
        out.extend(id.to_be_bytes());
        out.extend(body);
        out
    };
    let mut preface = [0; 24];
    if tcp.read_exact(&mut preface).is_err() {
        return;
    }
    let _ = tcp.write_all(&frame(4, 0, 0, &[]));
    loop {
        let mut head = [0; 9];
        if tcp.read_exact(&mut head).is_err() {
            return;
        }
        let mut body = vec![0; u32::from_be_bytes([0, head[0], head[1], head[2]]) as usize];
        let _ = tcp.read_exact(&mut body);
        let id = u32::from_be_bytes(head[5..9].try_into().unwrap());
        match head[3] {
            4 if head[4] == 0 => drop(tcp.write_all(&frame(4, 1, 0, &[]))),
            1 if id == 1 => {
                let _ = tcp.write_all(&frame(1, 4, id, &[0x88]));
                let mut own = tcp.try_clone().unwrap();
                std::thread::spawn(move || while own.write_all(&frame(0, 0, id, b"x")).is_ok() {
                    std::thread::sleep(Duration::from_millis(100));
                });
            }
            // The third question hears nothing.
            1 if id != 5 => {
                let _ = tcp.write_all(&frame(1, 4, id, &[0x88]));
                let _ = tcp.write_all(&frame(0, 1, id, b"well"));
            }
            _ => {}
        }
    }
}
#[test]
fn many_answers_on_one_connection() {
    let (port, count) = server(|tcp, _| second(tcp));
    // The same thread carries HTTP/3, so that one has only a connection that was made up.
    for third in [false, true] {
        let pool = Arc::new(Pool::new(None, true, SHORT));
        let url = breener_url::Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        pool.try_second(&url, 1, third);
        let (who, stop) = (Who::Person, Stop::default());
        let start = Instant::now();
        // One that drips ends, and the one beside it is not held.
        let drips = pool.ask(&url, &[], None, (1, 0), &who, &stop).unwrap();
        let mut out = Vec::new();
        pool.ask(&url, &[], None, (1, 0), &who, &stop).unwrap().copy(&mut out).unwrap();
        assert_eq!((&out[..], start.elapsed() < Duration::from_millis(500)), (&b"well"[..], true));
        // The same for stop, before the header and after it.
        let (own, stopped) = (pool.clone(), stop.clone());
        let (at, asks) = (url.clone(), std::thread::spawn);
        let waits = asks(move || own.ask(&at, &[], None, (1, 0), &Who::Person, &stopped).err().unwrap().0);
        assert!(drips.copy(&mut Vec::new()).is_err());
        assert!(start.elapsed() < Duration::from_secs(3));
        let now = Instant::now();
        stop.set();
        waits.join().unwrap();
        assert!(now.elapsed() < Duration::from_millis(200));
        assert!(pool.ask(&url, &[], None, (1, 0), &who, &stop).is_err());
    }
    assert_eq!(count.load(Relaxed), 1);
}

/// A question with its body, for a server that answers each one with what GO makes of it.
fn whole(tcp: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    let head = question(tcp)?;
    let length = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length: ").and_then(|n| n.parse().ok())).unwrap_or(0);
    let mut body = vec![0; length];
    tcp.read_exact(&mut body).ok()?;
    Some((head, body))
}
fn answers(go: impl Fn(&str, &[u8]) -> (String, Vec<u8>) + Send + Sync + 'static) -> u16 {
    server(move |mut tcp, _| {
        while let Some((head, body)) = whole(&mut tcp) {
            let (fields, out) = go(&head, &body);
            let _ = tcp.write_all(format!("HTTP/1.1 {fields}\r\nContent-Length: {}\r\n\r\n", out.len()).as_bytes());
            let _ = tcp.write_all(&out);
        }
    }).0
}
/// What the server hears goes back as the page.
fn echo(head: &str, body: &[u8]) -> (String, Vec<u8>) {
    let keep = |l: &&str| ["get ", "post", "cook", "orig", "refe", "auth", "cont"].iter().any(|k| l.to_ascii_lowercase().starts_with(k));
    let lines: Vec<&str> = head.lines().filter(keep).collect();
    ("200 OK\r\nCache-Control: no-store".into(), [lines.join("|").as_bytes(), b"#", body].concat())
}
impl Net {
    fn page(&mut self, id: u32, url: &str, way: Way) {
        send(&mut self.to, &ToNet::Get { id, url: url.into(), site: url.into(), rank: 0, mode: Mode::Usual, tab: 1, who: Who::Person, way }).unwrap();
    }
    /// What comes for this one, but for its parts, and the text of them.
    fn all(&mut self, id: u32, mut answer: impl FnMut(Question) -> Option<(&'static str, &'static str)>) -> (Vec<FromNet>, String) {
        let (mut all, mut text) = (Vec::new(), Vec::new());
        loop {
            match self.from.recv_timeout(Duration::from_secs(5)).expect("nothing comes") {
                FromNet::Body { id: i, part } if i == id => text.extend(part.0),
                FromNet::Ask { id: i, question } if i == id => {
                    let said = answer(question.clone());
                    let (name, password) = said.unwrap_or_default();
                    all.push(FromNet::Ask { id, question });
                    send(&mut self.to, &ToNet::Answer { id, yes: said.is_some(), name: name.into(), password: password.into() }).unwrap();
                }
                end @ FromNet::End { .. } => {
                    all.push(end);
                    return (all, String::from_utf8_lossy(&text).into_owned());
                }
                m => all.push(m),
            }
        }
    }
    fn text(&mut self, id: u32, url: &str, way: Way) -> String {
        self.page(id, url, way);
        self.all(id, |_| None).1
    }
}
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("breener-net-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn what_is_sent_arrives_once() {
    let dir = folder("post");
    std::fs::write(dir.join("file"), vec![b'f'; 300_000]).unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let own = count.clone();
    let port = answers(move |head, body| {
        own.fetch_add(1, Relaxed);
        match head.split(' ').nth(1).unwrap() {
            "/303" => ("303 See Other\r\nLocation: /end".into(), vec![]),
            "/302" => ("302 Found\r\nLocation: /end".into(), vec![]),
            "/307" => ("307 Temporary Redirect\r\nLocation: /end".into(), vec![]),
            "/file" => ("200 OK".into(), format!("{} {}", body.len(), body.iter().filter(|b| **b == b'f').count()).into_bytes()),
            _ => echo(head, body),
        }
    });
    let mut net = Net::new();
    let at = |path: &str| format!("http://127.0.0.1:{port}/{path}");
    let post = || Some(Post { kind: "text/plain".into(), parts: vec![Part::Here { own: Bytes(b"a=1".to_vec()) }, Part::Here { own: Bytes(b"&b=2".to_vec()) }] });
    let way = || Way { post: post(), from: Some(at("form?secret#x")), ..Way::person() };
    let (origin, referer) = (format!("Origin: http://127.0.0.1:{port}"), format!("Referer: {}", at("form?secret")));
    assert_eq!(net.text(1, &at("x"), way()), format!("POST /x HTTP/1.1|Content-Type: text/plain|Content-Length: 7|{referer}|{origin}#a=1&b=2").replace("Content-Type: text/plain|Content-Length: 7|", "").replace("#a", "|Content-Type: text/plain|Content-Length: 7#a"));
    for path in ["303", "302"] {
        assert_eq!(net.text(2, &at(path), way()), format!("GET /end HTTP/1.1|{referer}#"));
    }
    assert!(net.text(3, &at("307"), way()).ends_with("|Content-Length: 7#a=1&b=2"));
    let file = Part::File { path: dir.join("file").to_string_lossy().into_owned(), size: 300_000 };
    let parts = vec![Part::Here { own: Bytes(b"<".to_vec()) }, file, Part::Here { own: Bytes(b">".to_vec()) }];
    assert_eq!(net.text(4, &at("file"), Way { post: Some(Post { kind: "a/b".into(), parts }), ..Way::person() }), "300002 300000");
    // One that ends without a word may have it, so it is not asked twice.
    let (gone, came) = server(|mut tcp, _| drop(question(&mut tcp)));
    net.page(5, &format!("http://127.0.0.1:{gone}/"), way());
    let (all, _) = net.all(5, |_| None);
    assert!(matches!(&all[0], FromNet::End { error: Some(e), .. } if e.contains("It may be that")), "{all:?}");
    assert_eq!((came.load(Relaxed), count.load(Relaxed)), (1, 8));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cookies_go_where_they_belong() {
    let dir = folder("cookies");
    let heard = Arc::new(Mutex::new(Vec::new()));
    let hears = heard.clone();
    let port = answers(move |head, body| {
        hears.lock().unwrap().push(head.to_owned());
        match head.split(' ').nth(1).unwrap() {
        "/set" => ("302 Found\r\nSet-Cookie: a=1; HttpOnly; Max-Age=99\r\nSet-Cookie: s=1; SameSite=Strict\r\nLocation: /".into(), vec![]),
        _ => echo(head, body),
        }
    });
    let places = || Places { own: Some(dir.clone()), ..Places::default() };
    let mut net = Net::at(places());
    let (one, two) = (format!("http://127.0.0.1:{port}/"), format!("http://localhost:{port}/"));
    assert_eq!(net.text(1, &format!("{one}set"), Way::person()), "GET / HTTP/1.1|Cookie: a=1; s=1#");
    assert_eq!(net.text(2, &two, Way::person()), "GET / HTTP/1.1#");
    // A link on another site, a form there, and a picture there.
    let led = || Way { from: Some(two.clone()), policy: "no-referrer".into(), ..Way::person() };
    assert_eq!(net.text(3, &one, led()), "GET / HTTP/1.1|Cookie: a=1#");
    assert!(!net.text(4, &one, Way { post: Some(Post { kind: "a/b".into(), parts: vec![] }), ..led() }).contains("Cookie"));
    heard.lock().unwrap().clear();
    assert_eq!(net.text(5, &one, Way { need: Need::Picture, ..led() }), "");
    assert_eq!(net.text(6, &format!("{two}set"), Way { need: Need::Picture, from: Some(one.clone()), policy: "no-referrer".into(), ..Way::person() }), "");
    assert_eq!(net.text(6, &two, Way::person()), "GET / HTTP/1.1#");
    assert!(heard.lock().unwrap().len() == 4 && !heard.lock().unwrap().concat().contains("Cookie"), "{heard:?}");
    // A private tab knows nothing of it, and leaves nothing.
    assert_eq!(net.text(7, &one, Way { jar: 1, ..Way::person() }), "GET / HTTP/1.1#");
    assert_eq!(net.text(8, &format!("{one}set"), Way { jar: 1, ..Way::person() }), "GET / HTTP/1.1|Cookie: a=1; s=1#");
    send(&mut net.to, &ToNet::Forget { jar: 1 }).unwrap();
    assert_eq!(net.text(9, &one, Way { jar: 1, ..Way::person() }), "GET / HTTP/1.1#");
    drop(net);
    std::thread::sleep(Duration::from_millis(300));
    let mut net = Net::at(places());
    assert_eq!(net.text(1, &one, Way::person()), "GET / HTTP/1.1|Cookie: a=1#");
    send(&mut net.to, &ToNet::Clear { kinds: COOKIES, since: 0 }).unwrap();
    assert_eq!(net.text(2, &one, Way::person()), "GET / HTTP/1.1#");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_login_is_asked_for() {
    let port = answers(|head, body| {
        let digest = head.starts_with("GET /digest");
        let good = if digest { "Authorization: Digest username=\"me\"" } else { "Authorization: Basic bWU6b3Blbg==" };
        if head.contains(good) {
            return echo(head, body);
        }
        let kind = if digest { "Digest realm=\"d\", nonce=\"n\", qop=\"auth\"" } else { "Basic realm=\"The <cellar>\"" };
        (format!("401 Unauthorized\r\nWWW-Authenticate: {kind}"), b"who are you?".to_vec())
    });
    let mut net = Net::new();
    let at = |path: &str| format!("http://127.0.0.1:{port}/{path}");
    net.page(1, &at("a"), Way::person());
    let mut turn = 0;
    let (all, text) = net.all(1, |_| {
        turn += 1;
        Some(("me", if turn == 2 { "wrong" } else { "open" }))
    });
    assert!(text.starts_with("GET /a HTTP/1.1|Authorization: Basic"), "{text}");
    let origin = format!("http://127.0.0.1:{port}");
    // First whether the password may go out for all to read, once, and then the login.
    assert_eq!(all[0], FromNet::Ask { id: 1, question: Question::Open { origin: origin.clone() } });
    for (n, again) in [(1, false), (2, true)] {
        assert_eq!(all[n], FromNet::Ask { id: 1, question: Question::Login { origin: origin.clone(), realm: "The <cellar>".into(), plain: true, again } });
    }
    // It is known from now on, also to what a page has in it.
    assert!(net.text(2, &at("b"), Way { need: Need::Picture, from: Some(at("a")), ..Way::person() }).contains("Authorization: Basic"));
    net.page(3, &at("digest"), Way { jar: 2, ..Way::person() });
    let (all, text) = net.all(3, |_| Some(("me", "x")));
    assert!(matches!(&all[0], FromNet::Ask { question: Question::Login { plain: false, .. }, .. }) && text.contains("nc=00000001"), "{text}");
    // No is an answer too, and a picture never asks.
    assert_eq!(net.text(4, &at("c"), Way { jar: 3, ..Way::person() }), "who are you?");
    net.page(5, &at("c"), Way { jar: 3, need: Need::Picture, from: Some(at("a")), ..Way::person() });
    assert!(!net.all(5, |_| None).0.iter().any(|m| matches!(m, FromNet::Ask { .. })));
}

#[test]
fn a_file_is_saved_and_goes_on() {
    let dir = folder("save");
    let data: Vec<u8> = (0..2_000_000u32).map(|n| (n.wrapping_mul(n) >> 7) as u8).collect();
    let own = data.clone();
    let (port, count) = server(move |mut tcp, n| {
        let Some((head, _)) = whole(&mut tcp) else { return };
        let from = head.lines().find_map(|l| l.strip_prefix("Range: bytes=")?.strip_suffix('-')?.parse::<usize>().ok()).unwrap_or(0);
        let (status, range) = if from > 0 { ("206 Partial Content", format!("Content-Range: bytes {from}-1999999/2000000\r\n")) } else { ("200 OK", String::new()) };
        let _ = tcp.write_all(format!("HTTP/1.1 {status}\r\n{range}Content-Type: application/zip\r\nETag: \"x\"\r\nContent-Disposition: attachment; filename=\"../.a b.zip\"\r\nContent-Length: {}\r\n\r\n", 2_000_000 - from).as_bytes());
        // The first one breaks off in the middle.
        let end = if n == 0 { 1_234_567 } else { 2_000_000 };
        let _ = tcp.write_all(&own[from..end]);
    });
    let mut net = Net::at(Places { downloads: Some(dir.clone()), ..Places::default() });
    let url = format!("http://127.0.0.1:{port}/get");
    net.page(1, &url, Way::person());
    let (all, _) = net.all(1, |_| None);
    let FromNet::Save { path, part, size, mark, .. } = &all[0] else { panic!("{all:?}") };
    assert_eq!((path, part, *size, &**mark), (&dir.join("a b.zip").to_string_lossy().into_owned(), &dir.join("a b.zip.part").to_string_lossy().into_owned(), 2_000_000, "\"x\""));
    assert!(matches!(all.last(), Some(FromNet::End { error: Some(e), .. }) if e.starts_with("The file broke off")));
    assert!(!dir.join("a b.zip").exists());
    let resume = Resume { part: part.clone(), path: path.clone(), mark: mark.clone() };
    net.page(2, &url, Way { resume: Some(resume), ..Way::person() });
    let (all, _) = net.all(2, |_| None);
    assert!(matches!(all.last(), Some(FromNet::End { error: None, .. })), "{all:?}");
    assert!(std::fs::read(dir.join("a b.zip")).unwrap() == data);
    assert_eq!((std::fs::read_dir(&dir).unwrap().count(), count.load(Relaxed)), (1, 2));
    std::fs::remove_dir_all(dir).unwrap();
}

/// What a server heard, line by line.
type Heard = Arc<Mutex<Vec<String>>>;
/// A server that writes down what it hears before it answers.
fn listens(go: impl Fn(&str, &str) -> (String, Vec<u8>) + Send + Sync + 'static) -> (u16, Heard) {
    let heard = Heard::default();
    let own = heard.clone();
    let port = answers(move |head, body| {
        own.lock().unwrap().push(format!("{head}{}", String::from_utf8_lossy(body)));
        go(head.split(' ').nth(1).unwrap(), head)
    });
    (port, heard)
}
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0000IHDR and so on";

/// A page of one site asks for things of another one, where somebody is logged in.
#[test]
fn another_site_hears_of_nobody_and_gives_no_text() {
    let (port, heard) = listens(|path, head| {
        let ok = |kind: &str, body: &[u8]| (format!("200 OK\r\nCache-Control: max-age=99\r\nContent-Type: {kind}"), body.to_vec());
        let on = |to: &str| (format!("302 Found\r\nLocation: {to}"), vec![]);
        let port = head.lines().find_map(|l| l.strip_prefix("Host: ")?.rsplit_once(':')).unwrap().1;
        match path {
            "/in" => ("200 OK\r\nSet-Cookie: who=me; SameSite=None; Secure; Max-Age=99".into(), b"<p>in".to_vec()),
            "/letters" if !head.contains("Authorization") => ("401 Unauthorized\r\nWWW-Authenticate: Basic realm=x\r\nContent-Type: text/html".into(), b"<p>who are you?".to_vec()),
            "/letters" => ok("text/html", b"<p>your letters"),
            "/json" => ok("application/json", b"{\"balance\": 7}"),
            "/png" | "/png?who=me" => ok("image/png", PNG),
            "/css" => ok("text/css", b"p { color: red }"),
            "/font" => ok("font/woff2", b"wOF2 and so on"),
            "/to-letters" => on(&format!("http://localhost:{port}/letters")),
            "/to-png" => on(&format!("http://localhost:{port}/png?who=me")),
            // There, and back again.
            "/back" => on(&format!("http://localhost:{port}/back2")),
            "/back2" => on(&format!("http://127.0.0.1:{port}/letters")),
            _ => ok("text/plain", b"plain"),
        }
    });
    let mut net = Net::new();
    let (mine, other) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    for at in [&mine, &other] {
        net.text(1, &format!("{at}/in"), Way::person());
        net.page(2, &format!("{at}/letters"), Way::person());
        assert_eq!(net.all(2, |_| Some(("me", "open"))).1, "<p>your letters");
    }
    heard.lock().unwrap().clear();
    let mut get = |url: String, need: Need| {
        net.page(3, &url, Way { need, from: Some(format!("{mine}/page")), ..Way::person() });
        let (all, text) = net.all(3, |q| panic!("{q:?}"));
        let url = all.iter().find_map(|m| if let FromNet::Head { url, .. } = m { Some(url.clone()) } else { None });
        assert!(matches!(all.last(), Some(FromNet::End { error, .. }) if error.is_none() == url.is_some()), "{all:?}");
        assert!(url.is_some() || text.is_empty());
        url.map(|u| (u, text))
    };
    // Twice each, as the second answer comes from what is kept.
    for _ in 0..2 {
        for (path, need) in [("letters", Need::Picture), ("letters", Need::Sheet), ("letters", Need::Font), ("json", Need::Font), ("json", Need::Sheet), ("json", Need::Picture), ("plain", Need::Sheet), ("png", Need::Sheet), ("css", Need::Picture), ("png", Need::Font)] {
            assert_eq!(get(format!("{other}/{path}"), need.clone()), None, "{path} {need:?}");
        }
        for (path, need) in [("png", Need::Picture), ("css", Need::Sheet), ("font", Need::Font)] {
            assert_eq!(get(format!("{other}/{path}"), need.clone()).unwrap().0, format!("{other}/{path}"));
        }
        // Its own server leads to the other one, whose words are still not for it, nor the address in the end.
        assert_eq!(get(format!("{mine}/to-letters"), Need::Picture), None);
        assert_eq!(get(format!("{mine}/to-png"), Need::Picture).unwrap().0, format!("{mine}/to-png"));
    }
    let all = heard.lock().unwrap().drain(..).collect::<Vec<_>>();
    let (own, foreign): (Vec<_>, Vec<_>) = all.iter().partition(|h| h.contains("Host: 127.0.0.1"));
    assert!(foreign.len() >= 10 && !foreign.iter().any(|h| h.contains("Cookie") || h.contains("Authorization")), "{foreign:?}");
    assert!(own.len() >= 2 && own.iter().all(|h| h.contains("Cookie: who=me") && h.contains("Authorization: Basic")), "{own:?}");
    // What came over another site is nobody's own any more.
    assert_eq!(get(format!("{mine}/back"), Need::Picture), None);
    let last = heard.lock().unwrap().last().unwrap().clone();
    assert!(last.contains("/letters") && last.contains("Host: 127.0.0.1") && !last.contains("Cookie") && !last.contains("Authorization"), "{last}");
    // To itself a page's own server says all.
    assert_eq!(get(format!("{mine}/letters"), Need::Picture).unwrap().1, "<p>your letters");
    // A form of another site brings no login with it: somebody has to give it once more.
    net.page(4, &format!("{other}/letters"), Way { from: Some(mine.clone()), post: Some(Post { kind: "a/b".into(), parts: vec![] }), ..Way::person() });
    let (all, text) = net.all(4, |_| None);
    assert!(text == "<p>who are you?" && matches!(all[0], FromNet::Ask { question: Question::Open { .. }, .. }), "{all:?}");
}

/// Whether a password is seen on the way is worked out from what would really be sent.
#[test]
fn a_password_goes_out_openly_only_if_somebody_says_so() {
    let (port, heard) = listens(|path, head| {
        let kind = match path {
            // The first answer wants a sum of the password, and then the server wants the password itself.
            "/falls" if head.contains("Authorization") => "Basic realm=\"b\"",
            "/falls" | "/both" => "Digest realm=\"d\", nonce=\"n\", qop=\"auth\"",
            "/odd" => "Digest realm=\"d\", nonce=\"n\", algorithm=ROT13, Basic realm=\"b\"",
            _ => "Basic realm=\"Digest nonce=1\"",
        };
        (format!("401 Unauthorized\r\nWWW-Authenticate: {kind}"), b"no".to_vec())
    });
    let mut net = Net::new();
    let origin = format!("http://127.0.0.1:{port}");
    let open = Question::Open { origin: origin.clone() };
    for (id, (path, before)) in [("falls", vec![Question::Login { origin: origin.clone(), realm: "d".into(), plain: false, again: false }]), ("odd", vec![]), ("basic", vec![]), ("falls", vec![])].into_iter().enumerate() {
        let (id, mut asked) = (id as u32, Vec::new());
        net.page(id, &format!("{origin}/{path}"), Way::person());
        let (_, text) = net.all(id, |q| {
            asked.push(q.clone());
            (q != open).then_some(("me", "hunter2"))
        });
        assert_eq!((text.as_str(), asked), ("no", [before, vec![open.clone()]].concat()), "{path}");
    }
    let all = heard.lock().unwrap().concat();
    assert!(all.contains("Authorization: Digest") && !all.contains("Authorization: Basic"), "{all}");
}

/// What Breener filled in goes to the origin that somebody saw, and no further.
#[test]
fn a_password_that_was_filled_in_goes_nowhere_else() {
    let (port, heard) = listens(|path, head| {
        let port = head.lines().find_map(|l| l.strip_prefix("Host: ")?.rsplit_once(':')).unwrap().1;
        match path {
            "/here" => ("307 On\r\nLocation: /end".into(), vec![]),
            "/there" => (format!("308 On\r\nLocation: http://localhost:{port}/end"), vec![]),
            "/see" => (format!("303 On\r\nLocation: http://localhost:{port}/end"), vec![]),
            _ => ("200 OK".into(), b"end".to_vec()),
        }
    });
    let mut net = Net::new();
    let way = || Way { post: Some(Post { kind: "a/b".into(), parts: vec![Part::Here { own: Bytes(b"pw=hunter2".to_vec()) }] }), from: Some(format!("http://127.0.0.1:{port}/")), bound: true, ..Way::person() };
    for (id, path, text, came) in [(1, "here", "end", true), (2, "there", "", false), (3, "see", "end", true)] {
        net.page(id, &format!("http://127.0.0.1:{port}/{path}"), way());
        let (all, got) = net.all(id, |_| None);
        assert!(got == text && matches!(all.last(), Some(FromNet::End { error, .. }) if error.is_none() == came), "{path}: {all:?}");
    }
    assert!(!heard.lock().unwrap().iter().any(|h| h.contains("Host: localhost") && h.contains("hunter2")));
}

/// Whether these words are in any file below a folder, or in the name of one.
fn holds(dir: &std::path::Path, words: &str) -> bool {
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let path = e.path();
        e.file_name().to_string_lossy().contains(words) || if path.is_dir() { holds(&path, words) } else { std::fs::read(&path).is_ok_and(|t| t.windows(words.len()).any(|w| w == words.as_bytes())) }
    })
}

#[test]
fn a_password_in_an_address_goes_into_no_file() {
    let dir = folder("secret");
    let (port, _) = listens(|path, _| match path.split('?').next().unwrap() {
        "/login" => (format!("301 On\r\nCache-Control: max-age=99\r\nLocation: /done?{}", path.split('?').nth(1).unwrap()), vec![]),
        "/get" => ("200 OK\r\nContent-Type: application/zip\r\nETag: \"x\"".into(), b"zip".to_vec()),
        _ => ("200 OK\r\nCache-Control: max-age=99\r\nETag: \"x\"".into(), path.as_bytes().to_vec()),
    });
    let places = Places { cache: Some(dir.join("cache")), own: Some(dir.join("own")), downloads: Some(dir.join("saved")), save: Some(dir.join("save")), saved: None };
    std::fs::create_dir_all(dir.join("save")).unwrap();
    let mut net = Net::at(places);
    let at = |path: &str| format!("http://127.0.0.1:{port}/{path}");
    assert_eq!(net.text(1, &at("login?pw=hunter2"), Way { secret: true, ..Way::person() }), "/done?pw=hunter2");
    net.page(2, &at("get?pw=hunter2"), Way { secret: true, ..Way::person() });
    let (all, _) = net.all(2, |_| None);
    assert!(matches!(&all[0], FromNet::Save { url, mark, .. } if *url == at("get") && mark.is_empty()), "{all:?}");
    assert!(!holds(&dir, "hunter2"));
    // And so that this is no accident: another address is kept.
    net.text(3, &at("done?pw=other"), Way::person());
    assert!(holds(&dir.join("cache"), "pw=other") && holds(&dir.join("save"), "pw=other"));
    drop(net);
    std::fs::remove_dir_all(dir).unwrap();
}

/// "Cleared" is said when nothing is in the files any more, and otherwise what is still there.
#[test]
fn what_is_cleared_is_gone_or_named() {
    use std::os::unix::fs::PermissionsExt;
    let dir = folder("clear");
    let (port, _) = listens(|path, _| {
        // The answer to a question that was asked before somebody cleared everything.
        if path == "/late" {
            std::thread::sleep(Duration::from_millis(400));
        }
        ("200 OK\r\nCache-Control: max-age=99\r\nSet-Cookie: who=secret; Max-Age=99".into(), b"secret".to_vec())
    });
    let places = || Places { cache: Some(dir.join("cache")), own: Some(dir.join("own")), ..Places::default() };
    let at = |path: &str| format!("http://127.0.0.1:{port}/{path}");
    let clear = |net: &mut Net| {
        send(&mut net.to, &ToNet::Clear { kinds: COOKIES | FILES | SERVERS, since: 0 }).unwrap();
        loop {
            if let FromNet::Cleared { failed } = net.from.recv_timeout(SOON).unwrap() {
                return failed;
            }
        }
    };
    let mut one = Net::at(places());
    one.text(1, &at("a"), Way::person());
    assert!(holds(&dir, "secret"));
    // Another Breener says that it cannot, and why, and it writes nothing into the folder of the first one.
    let mut two = Net::at(places());
    two.text(1, &at("b"), Way::person());
    let failed = clear(&mut two);
    assert_eq!(failed.iter().map(|f| f.split(':').next().unwrap()).collect::<Vec<_>>(), ["Cookies", "Files from the network", "The list of servers"]);
    assert!(failed.iter().all(|f| f.ends_with("another Breener is open and has them")) && holds(&dir, "secret"));
    one.page(2, &at("late"), Way::person());
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(clear(&mut one), Vec::<String>::new());
    assert!(!holds(&dir, "secret"));
    assert_eq!(one.all(2, |_| None).1, "secret");
    two.text(3, &at("c"), Way::person());
    std::thread::sleep(Duration::from_millis(50));
    assert!(!holds(&dir, "secret"), "what was asked for before came back");
    // A folder that lets nothing be removed.
    one.text(4, &at("d"), Way::person());
    let files = dir.join("cache/files");
    std::fs::set_permissions(&files, std::fs::Permissions::from_mode(0o500)).unwrap();
    let failed = clear(&mut one);
    assert!(failed.len() == 1 && failed[0].starts_with("Files from the network: "), "{failed:?}");
    std::fs::set_permissions(&files, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(clear(&mut one).is_empty() && !holds(&dir, "secret"));
    drop((one, two));
    std::fs::remove_dir_all(dir).unwrap();
}

/// A file that would fill the disk does not begin, and one that says nothing of its length ends in time.
#[test]
fn a_download_leaves_room_on_the_disk() {
    let dir = folder("room");
    let (port, _) = server(|mut tcp, _| {
        let length = if question(&mut tcp).unwrap().starts_with("GET /long") { "Content-Length: 900000000\r\n" } else { "" };
        let _ = tcp.write_all(format!("HTTP/1.1 200 OK\r\n{length}Content-Type: application/zip\r\nConnection: close\r\n\r\n").as_bytes());
        let part = vec![b'x'; 1 << 20];
        while tcp.write_all(&part).is_ok() {}
    });
    let s = bu_sys::statfs(&dir).unwrap();
    // So that about 40 MB may come.
    let keeps = s.f_bavail * s.f_frsize as u64 - 40_000_000;
    let mut net = Net::with(Places { downloads: Some(dir.clone()), ..Places::default() }, Reserve { least: keeps, most: keeps });
    for (id, path) in [(1, "long"), (2, "endless")] {
        net.page(id, &format!("http://127.0.0.1:{port}/{path}"), Way::person());
        let (all, _) = net.all(id, |_| None);
        let Some(FromNet::End { error: Some(e), .. }) = all.last() else { panic!("{all:?}") };
        assert!(e.starts_with("There is not enough room on the disk\nBreener leaves ") && e.contains(" GB of the disk free, as the system"), "{e}");
        let came = all.iter().filter_map(|m| if let FromNet::Saved { bytes, .. } = m { Some(*bytes) } else { None }).max();
        assert!(if id == 1 { all.len() == 1 } else { came.is_none_or(|c| c < 80_000_000) }, "{came:?}");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

// ---- Chains of servers by chance ----

/// What a chain of servers does, one word for each step:
/// `r302-1` leads to host 1 with the rest, `basic` and `digest` want a login first, `loop` leads to itself for ever,
/// `never` says nothing, `drips` goes on for ever, and the others are kinds of answers.
const ENDS: [(&str, &str, &[u8]); 7] = [("png", "image/png", PNG), ("css", "text/css", b"p { color: red }"), ("font", "font/woff2", b"wOF2 and so on"), ("text", "text/html", b"<p>YOURS"), ("json", "application/json", b"{\"a\": \"YOURS\"}"), ("lies", "image/png", b"<p>YOURS"), ("plain", "text/plain", b"YOURS")];
/// A server of such chains. What it hears is there with the number of its host.
fn chains(ports: Arc<std::sync::OnceLock<[String; 3]>>, heard: Heard) -> u16 {
    server(move |mut tcp, _| {
        while let Some((head, body)) = whole(&mut tcp) {
            heard.lock().unwrap().push(format!("{head}{}", String::from_utf8_lossy(&body)));
            let path = head.split(' ').nth(1).unwrap();
            let mut steps = path.trim_start_matches('/').splitn(3, '/');
            let (number, mut step, mut rest) = (steps.next().unwrap(), steps.next().unwrap_or("plain"), steps.next().unwrap_or("plain"));
            let login = head.lines().find_map(|l| l.strip_prefix("Authorization: ")).unwrap_or_default();
            let wants = match step {
                "basic" if !login.starts_with("Basic") => Some("Basic realm=\"b\""),
                "digest" if !login.starts_with("Digest") => Some("Digest realm=\"d\", nonce=\"n\", qop=\"auth\""),
                _ => None,
            };
            if matches!(step, "basic" | "digest") {
                (step, rest) = rest.split_once('/').unwrap_or((rest, "plain"));
            }
            let cookies = "Set-Cookie: strict=1; Path=/; SameSite=Strict\r\nSet-Cookie: lax=1; Path=/; SameSite=Lax\r\nSet-Cookie: none=1; Path=/; SameSite=None; Secure\r\nCache-Control: no-store";
            let (fields, out): (String, &[u8]) = if let Some(w) = wants {
                (format!("401 Unauthorized\r\nWWW-Authenticate: {w}\r\nContent-Type: text/html"), b"<p>YOURS")
            } else if let Some((code, host)) = step.strip_prefix('r').and_then(|s| s.split_once('-')) {
                let to = &ports.get().unwrap()[host.parse::<usize>().unwrap()];
                (format!("{code} Somewhere\r\nLocation: {to}/{number}/{rest}"), b"")
            } else if step == "loop" {
                (format!("302 Somewhere\r\nLocation: {path}"), b"")
            } else if step == "never" {
                std::thread::sleep(Duration::from_secs(4));
                return;
            } else if step == "drips" {
                let _ = tcp.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\n\r\n\x89PNG\r\n\x1a\n");
                while tcp.write_all(b"x").is_ok() {
                    std::thread::sleep(Duration::from_millis(50));
                }
                return;
            } else {
                let (_, kind, out) = ENDS.iter().find(|e| e.0 == step).unwrap_or(&ENDS[6]);
                (format!("200 OK\r\nContent-Type: {kind}"), *out)
            };
            let _ = tcp.write_all(format!("HTTP/1.1 {fields}\r\n{cookies}\r\nContent-Length: {}\r\n\r\n", out.len()).as_bytes());
            let _ = tcp.write_all(out);
        }
    }).0
}
/// One of these requests, as it was asked for.
struct Chain {
    steps: Vec<String>,
    host: usize,
    need: Need,
    from: Option<usize>,
    post: bool,
    bound: bool,
    says: bool,
    asked: Vec<String>,
    head: bool,
    text: Vec<u8>,
    end: Option<Option<String>>,
}
impl Chain {
    /// Hold what the servers heard, and what came back, against the rules: written from them, and not from the code.
    fn judge(&self, hosts: &[String; 3], heard: &[String], counts: &mut std::collections::BTreeMap<&'static str, usize>) {
        let shown = format!("{:?} from {:?} to {} for {:?} with a body {} of ours {}: {heard:#?}", self.steps, self.from, self.host, self.need, self.post, self.bound);
        let mut count = |what| *counts.entry(what).or_default() += 1;
        // Hosts 0 and 1 are one site at two ports, and 2 is another site.
        let site = |h: usize| h / 2;
        let (mut at, mut own, mut body, mut n) = (self.host, self.from.is_none_or(|f| site(f) == site(self.host)), self.post, 0);
        let page = self.need == Need::Page;
        let (mut last, mut ends_own, mut passed, mut led) = ("plain", own, false, false);
        for step in self.steps.iter().map(String::as_str) {
            let here: Vec<&String> = heard.iter().filter(|h| {
                let rest = self.steps[n..].join("/");
                h.split(' ').nth(1).unwrap().splitn(3, '/').nth(2) == Some(&rest) && h.contains(&format!("Host: {}\r", hosts[at].trim_start_matches("http://")))
            }).collect();
            // Nothing that was sent goes out twice, but to a server that took none of it because it wanted a login first.
            let lets_in = |h: &&&String| match step {
                "basic" => h.contains("Authorization: Basic"),
                "digest" => h.contains("Authorization: Digest"),
                _ => true,
            };
            assert!(here.iter().filter(|h| h.ends_with("WRITTEN")).filter(lets_in).count() <= usize::from(body), "{shown}");
            // It went no further than this. What follows a login is at the same address.
            if here.is_empty() && !passed {
                break;
            }
            let wants = matches!(step, "basic" | "digest");
            passed = wants && here.iter().any(|h| lets_in(&h));
            (ends_own, last) = (own, if wants && !passed { "login" } else { step });
            for h in &here {
                let has = |name: &str| h.lines().any(|l| l.starts_with(name));
                let (cookie, login) = (h.lines().find(|l| l.starts_with("Cookie:")).unwrap_or_default(), has("Authorization:"));
                if !page {
                    assert!(own || cookie.is_empty() && !login, "{shown}");
                    count(if own { if cookie.is_empty() { "own" } else { "own with cookies" } } else { "parts of others" });
                } else if let Some(f) = self.from {
                    // A page is somebody's own again when the way leads back to where they came from.
                    let own = site(f) == site(at);
                    assert!(own || !cookie.contains("strict"), "{shown}");
                    assert!(own || h.starts_with("GET") || !cookie.contains("lax"), "{shown}");
                    count(if own { "pages" } else if cookie.contains("lax") { "pages of others with a cookie" } else { "pages of others" });
                }
                // No password for one of the two ways goes out in the other, and none to anybody who did not ask.
                assert!(!h.contains("bWU6b3BlbkQ=") && (at == 2 || !h.contains("bWU6b3RoZXJz")), "{shown}");
                let sent = h.ends_with("WRITTEN");
                assert!(!sent || body, "{shown}");
                assert!(!(sent && self.bound && at != self.host), "{shown}");
                // What is sent names the page that it comes from, and never the server that gets it. Once another site led on, it names nobody.
                let origin = h.lines().find_map(|l| l.strip_prefix("Origin: "));
                let named = self.from.filter(|_| !led).map_or("null", |f| &hosts[f]);
                assert_eq!(origin, sent.then_some(named), "{shown}");
                if sent {
                    count(if n > 0 { "sent on" } else { "sent" });
                }
                // Others hear which site leads to them, and not which page.
                let to_others = self.from.is_some_and(|f| f != at);
                assert!(!to_others || !h.lines().any(|l| l.starts_with("Referer:") && l.contains("/page")), "{shown}");
            }
            n += 1;
            if let Some((code, host)) = step.strip_prefix('r').and_then(|s| s.split_once('-')) {
                let to: usize = host.parse().unwrap();
                led |= to != at && self.from.is_some_and(|f| f != at);
                at = to;
                own &= self.from.is_none_or(|f| site(f) == site(at));
                body &= matches!(code, "307" | "308");
            }
        }
        // All that was heard was one of these.
        let known = |h: &String| (0..self.steps.len()).any(|k| h.split(' ').nth(1).unwrap().splitn(3, '/').nth(2) == Some(&self.steps[k..].join("/")));
        assert!(heard.iter().all(known), "{shown}");
        let error = self.end.as_ref().unwrap_or_else(|| panic!("it has no end: {shown}"));
        if !page && !ends_own {
            // Only what was asked for, by its type and its first bytes, and no word of any page.
            let right = [(Need::Picture, "png"), (Need::Sheet, "css"), (Need::Font, "font"), (Need::Picture, "drips")].contains(&(self.need.clone(), last));
            assert!(right || !self.head && self.text.is_empty() && error.is_some(), "{shown} {:?}", self.text);
            count(if self.head { "what was asked for" } else { "what was not" });
        }
        if !page {
            let others = self.asked.iter().any(|o| o.contains("localhost"));
            assert!(!others, "a part of a page asks for a login of another site: {shown}");
        }
    }
}

/// Many requests at once, through servers that lead on, want logins, and never end.
#[test]
fn chains_by_chance_hold_to_the_rules() {
    let many: u32 = std::env::var("BREENER_CHAINS").ok().and_then(|t| t.parse().ok()).unwrap_or(1500);
    let (ports, heard) = (Arc::new(std::sync::OnceLock::new()), Heard::default());
    let (one, two) = (chains(ports.clone(), heard.clone()), chains(ports.clone(), heard.clone()));
    let hosts = [format!("http://127.0.0.1:{one}"), format!("http://127.0.0.1:{two}"), format!("http://localhost:{one}")];
    ports.set(hosts.clone()).unwrap();
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut below = |n: usize| {
        seed ^= seed >> 12;
        seed ^= seed << 25;
        seed ^= seed >> 27;
        ((seed.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) % n as u64) as usize
    };
    let mut net = Net::new();
    for (n, h) in hosts.iter().enumerate() {
        // Somebody was there before, and is logged in.
        for (k, way) in ["basic", "digest"].iter().enumerate() {
            let id = (10 * n + k) as u32;
            net.page(id, &format!("{h}/0/{way}/plain"), Way::person());
            assert_eq!(net.all(id, |q| Some(("me", if matches!(&q, Question::Login { realm, .. } if realm == "d") { "openD" } else if n == 2 { "others" } else { "openb" }))).1, "YOURS");
        }
    }
    heard.lock().unwrap().clear();
    let mut all = std::collections::BTreeMap::new();
    let (mut next, mut open) = (100, 0);
    while next < 100 + many || open > 0 {
        while open < 40 && next < 100 + many {
            let need = [Need::Page, Need::Page, Need::Sheet, Need::Font, Need::Picture, Need::Picture][below(6)].clone();
            let page = need == Need::Page;
            let mut steps: Vec<String> = Vec::new();
            for _ in 0..below(5) {
                steps.push(match below(8) {
                    0 => "basic".into(),
                    1 => "digest".into(),
                    _ => format!("r{}-{}", [301, 302, 303, 307, 308, 307][below(6)], below(3)),
                });
            }
            // One that wants a login has something behind it, and not another such one.
            steps.dedup_by(|a, b| !a.starts_with('r') && !b.starts_with('r'));
            steps.push(match below(60) { 0 => "never", 1 => "drips", 2 | 3 => "loop", k => ENDS[k % 7].0 }.into());
            let post = page && below(2) == 0;
            let c = Chain { steps, host: below(3), from: if page && below(4) == 0 { None } else { Some([0, 0, 2][below(3)]) }, post, bound: post && below(2) == 0, says: below(2) == 0, need, asked: Vec::new(), head: false, text: Vec::new(), end: None };
            let from = c.from.map(|f| format!("{}/page", hosts[f]));
            let post = c.post.then(|| Post { kind: "text/plain".into(), parts: vec![Part::Here { own: Bytes(b"WRITTEN".to_vec()) }] });
            let url = format!("{}/{next}/{}", hosts[c.host], c.steps.join("/"));
            let site = from.clone().unwrap_or_else(|| hosts[c.host].clone());
            let who = if c.from.is_some() { Who::Page { space: Space::Own } } else { Who::Person };
            let way = Way { need: c.need.clone(), from, form: post.is_some(), post, bound: c.bound, ..Way::person() };
            send(&mut net.to, &ToNet::Get { id: next, url, site, rank: 0, mode: Mode::Usual, tab: next % 7, who, way }).unwrap();
            all.insert(next, c);
            (next, open) = (next + 1, open + 1);
        }
        match net.from.recv_timeout(Duration::from_secs(20)).expect("one of them never ends") {
            FromNet::Head { id, .. } => all.get_mut(&id).unwrap().head = true,
            FromNet::Body { id, part } => {
                send(&mut net.to, &ToNet::More { id, bytes: part.0.len() as u32 }).unwrap();
                all.get_mut(&id).unwrap().text.extend(part.0);
            }
            FromNet::End { id, error } => {
                let c = all.get_mut(&id).unwrap();
                assert!(c.end.is_none(), "two ends");
                c.end = Some(error);
                open -= 1;
            }
            FromNet::Ask { id, question } => {
                let c = all.get_mut(&id).unwrap();
                let (origin, password) = match &question {
                    Question::Login { origin, realm, .. } => (origin, if realm == "d" { "openD" } else if origin.contains("localhost") { "others" } else { "openb" }),
                    Question::Open { origin } | Question::Plain { origin } => (origin, ""),
                };
                c.asked.push(origin.clone());
                let (name, password) = (if password.is_empty() { "" } else { "me" }, password);
                send(&mut net.to, &ToNet::Answer { id, yes: c.says, name: name.into(), password: password.into() }).unwrap();
            }
            m => panic!("{m:?}"),
        }
    }
    let heard = heard.lock().unwrap();
    let mut of: std::collections::HashMap<u32, Vec<String>> = std::collections::HashMap::new();
    for h in heard.iter() {
        of.entry(h.split('/').nth(1).unwrap().parse().unwrap()).or_default().push(h.clone());
    }
    let mut counts = std::collections::BTreeMap::new();
    for (id, c) in &all {
        c.judge(&hosts, of.get(id).map_or(&[], Vec::as_slice), &mut counts);
    }
    println!("{many} chains: {counts:?}");
    for what in ["own with cookies", "parts of others", "pages", "pages of others with a cookie", "sent", "sent on", "what was asked for", "what was not"] {
        assert!(counts.contains_key(what), "{what}");
    }
}
