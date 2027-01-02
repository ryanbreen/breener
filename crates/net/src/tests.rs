//! Servers that want to hold the network, and what a page beside them still gets.

use crate::connect::{Limits, Pool, Stop};
use crate::{serve_with, FromNet, Mode, Part, Places, Post, Question, Resume, Space, ToNet, Way, Who, COOKIES, LONGEST};
use breener_wire::Bytes;
use breener_wire::{receive, send};
use std::io::{PipeWriter, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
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
        let (input, to) = std::io::pipe().unwrap();
        let (mut hear, output) = std::io::pipe().unwrap();
        std::thread::spawn(move || serve_with(input, output, places, SHORT));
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
        send(&mut self.to, &ToNet::Get { id, url, site: format!("http://{tab}"), rank: 3, mode: Mode::Usual, tab, who, way: Way { page: false, ..Way::person() } }).unwrap();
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
        let pool = Arc::new(Pool::new(None, SHORT));
        let url = breener_url::Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        pool.try_second(&url, 1, third);
        let (who, stop) = (Who::Person, Stop::default());
        let start = Instant::now();
        // One that drips ends, and the one beside it is not held.
        let drips = pool.ask(&url, &[], None, 1, &who, &stop).unwrap();
        let mut out = Vec::new();
        pool.ask(&url, &[], None, 1, &who, &stop).unwrap().copy(&mut out).unwrap();
        assert_eq!((&out[..], start.elapsed() < Duration::from_millis(500)), (&b"well"[..], true));
        // The same for stop, before the header and after it.
        let (own, stopped) = (pool.clone(), stop.clone());
        let (at, asks) = (url.clone(), std::thread::spawn);
        let waits = asks(move || own.ask(&at, &[], None, 1, &Who::Person, &stopped).err().unwrap().0);
        assert!(drips.copy(&mut Vec::new()).is_err());
        assert!(start.elapsed() < Duration::from_secs(3));
        let now = Instant::now();
        stop.set();
        waits.join().unwrap();
        assert!(now.elapsed() < Duration::from_millis(200));
        assert!(pool.ask(&url, &[], None, 1, &who, &stop).is_err());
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
    let port = answers(|head, body| match head.split(' ').nth(1).unwrap() {
        "/set" => ("302 Found\r\nSet-Cookie: a=1; HttpOnly; Max-Age=99\r\nSet-Cookie: s=1; SameSite=Strict\r\nLocation: /".into(), vec![]),
        _ => echo(head, body),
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
    assert_eq!(net.text(5, &one, Way { page: false, ..led() }), "GET / HTTP/1.1#");
    assert_eq!(net.text(6, &format!("{two}set"), Way { page: false, from: Some(one.clone()), policy: "no-referrer".into(), ..Way::person() }), "GET / HTTP/1.1#");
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
        Some(("me", if turn == 1 { "wrong" } else { "open" }))
    });
    assert!(text.starts_with("GET /a HTTP/1.1|Authorization: Basic"), "{text}");
    let origin = format!("http://127.0.0.1:{port}");
    for (n, again) in [(0, false), (1, true)] {
        assert_eq!(all[n], FromNet::Ask { id: 1, question: Question::Login { origin: origin.clone(), realm: "The <cellar>".into(), plain: true, again } });
    }
    // It is known from now on, also to what a page has in it.
    assert!(net.text(2, &at("b"), Way { page: false, ..Way::person() }).contains("Authorization: Basic"));
    net.page(3, &at("digest"), Way { jar: 2, ..Way::person() });
    let (all, text) = net.all(3, |_| Some(("me", "x")));
    assert!(matches!(&all[0], FromNet::Ask { question: Question::Login { plain: false, .. }, .. }) && text.contains("nc=00000001"), "{text}");
    // No is an answer too, and a picture never asks.
    assert_eq!(net.text(4, &at("c"), Way { jar: 3, ..Way::person() }), "who are you?");
    net.page(5, &at("c"), Way { jar: 3, page: false, ..Way::person() });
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
