//! The other processes: one for the network, and one for each page. Each is this same program, started anew, with no
//! more than its two pipes. Nothing here waits for them: what they say lands in a box, and what they are told goes
//! through a thread of its own, so one that hangs or ends leaves the window as it is. What a page says is looked at and
//! made ready by the thread that reads it, and is counted in the page's account before it is there.

use crate::account::{Account, Gate, Hold, Ticket, MOST};
use crate::{draw, shelf};
use breener_net::{FromNet, ToNet};
use breener_page::scene::{FromPage, Scene, ToPage};
use breener_wire::{body, length, receive, send, Wire};
use libgfx::ttf_font::Font;
use libimg::Decoded;
use std::collections::VecDeque;
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// What a page said, ready for the window.
pub enum Heard {
    Say(FromPage),
    Scene(Box<Scene>, Hold),
    Picture(u32, Option<Decoded<'static>>, Hold),
    Font(u16, Option<Font>, Hold),
}
/// A part of a file of this computer.
pub enum File {
    Begin,
    Part(Vec<u8>, Ticket),
    /// The reason, if it did not come as a whole.
    End(Option<String>),
}
pub enum News {
    Net(FromNet),
    NetGone,
    /// From the page with this number. The ticket is for its place before the window's door.
    Page(u64, Heard, Ticket),
    /// A page ended, and why, if the window ended it.
    PageGone(u64, Option<&'static str>),
    /// For a request of a page.
    File(u64, u32, File),
    /// Something is ready that the last frame of a page went without.
    Ready(u64),
}

/// Where everybody puts what they have to say, and the pipe that wakes the window.
pub struct Post {
    news: Mutex<VecDeque<News>>,
    rung: AtomicBool,
    bell: PipeWriter,
}
#[derive(Clone)]
pub struct Inbox(Arc<Post>);
impl Inbox {
    pub fn new() -> io::Result<(Self, PipeReader)> {
        let (hear, bell) = io::pipe()?;
        Ok((Self(Arc::new(Post { news: Mutex::default(), rung: AtomicBool::new(false), bell })), hear))
    }
    pub fn put(&self, news: News) {
        self.0.news.lock().unwrap_or_else(PoisonError::into_inner).push_back(news);
        self.ring();
    }
    /// Wake the window. One byte is enough until somebody looks.
    pub fn ring(&self) {
        if !self.0.rung.swap(true, Ordering::AcqRel) {
            let _ = (&self.0.bell).write_all(&[1]);
        }
    }
    /// All there is. HEAR has a byte waiting, or somebody looks without being called.
    pub fn take(&self, hear: &mut PipeReader) -> VecDeque<News> {
        if self.0.rung.load(Ordering::Acquire) {
            let _ = hear.read(&mut [0; 8]);
            self.0.rung.store(false, Ordering::Release);
        }
        std::mem::take(&mut *self.0.news.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// A message on its way, and what goes away as soon as the other side has it.
pub(crate) struct Out<T>(pub(crate) T, Option<Hold>, Option<Box<dyn Send>>);

/// A process and the way to it. It ends with this value.
pub struct Process<T> {
    child: Option<Child>,
    to: Sender<Out<T>>,
    account: Account,
    inbox: Inbox,
    number: u64,
}
impl<T> Process<T> {
    pub fn pid(&self) -> u32 {
        self.child.as_ref().map_or(0, Child::id)
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
}
impl Process<ToNet> {
    pub fn say(&self, m: ToNet) {
        // One that is gone says so by itself.
        let _ = self.to.send(Out(m, None, None));
    }
    /// What tells the network that so many bytes of an answer arrived, when it goes away.
    pub fn receipt(&self, id: u32, bytes: usize) -> Box<dyn Send> {
        Box::new(Receipt(self.to.clone(), id, bytes as u32))
    }
}
struct Receipt(Sender<Out<ToNet>>, u32, u32);
impl Drop for Receipt {
    fn drop(&mut self) {
        let _ = self.0.send(Out(ToNet::More { id: self.1, bytes: self.2 }, None, None));
    }
}
impl Process<ToPage> {
    pub fn say(&self, m: ToPage) {
        self.hand(m, None);
    }
    /// Say something, and let RECEIPT go as soon as the page has it. A page that reads nothing and asks for more and
    /// more ends here.
    pub fn hand(&self, m: ToPage, receipt: Option<Box<dyn Send>>) {
        let size = 64 + match &m {
            ToPage::Body { part, .. } => part.0.len(),
            ToPage::Font { bytes: Some(b), .. } => b.0.len(),
            ToPage::Open { url: s, .. } | ToPage::Head { url: s, .. } | ToPage::Anchor { name: s } => s.len(),
            _ => 0,
        };
        match self.account.take(size) {
            Some(hold) => drop(self.to.send(Out(m, Some(hold), receipt))),
            None => self.inbox.put(News::PageGone(self.number, Some(TOO_MUCH))),
        }
    }
}
impl<T> Drop for Process<T> {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            // One that had much memory takes a while to go.
            std::thread::spawn(move || child.wait());
        }
    }
}
pub const TOO_MUCH: &str = "It wanted more memory than a page may have.";
pub const NO_SENSE: &str = "It said something that makes no sense.";

#[cfg_attr(test, allow(dead_code))]
fn spawn(arguments: &[String]) -> io::Result<(Child, ChildStdin, ChildStdout)> {
    let own = std::env::current_exe().or_else(|_| std::env::args_os().next().map(PathBuf::from).ok_or(io::ErrorKind::NotFound))?;
    let mut child = Command::new(own).args(arguments).env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    match (child.stdin.take(), child.stdout.take()) {
        (Some(to), Some(from)) => Ok((child, to, from)),
        _ => Err(io::ErrorKind::BrokenPipe.into()),
    }
}
fn write<T: Wire>(told: Receiver<Out<T>>, mut to: impl Write) {
    for Out(m, hold, receipt) in told {
        if send(&mut to, &m).is_err() {
            return;
        }
        drop((m, hold, receipt));
    }
}

/// For tests: pages and a network that are no processes. Whoever plays them takes here what they are told.
#[cfg(test)]
pub(crate) mod played {
    use super::*;
    use std::cell::RefCell;
    thread_local! {
        pub static PAGES: RefCell<Vec<(u64, Receiver<Out<ToPage>>, Account)>> = RefCell::default();
        pub static NETS: RefCell<Vec<Receiver<Out<ToNet>>>> = RefCell::default();
    }
    fn process<T>(number: u64, inbox: &Inbox) -> (Process<T>, Receiver<Out<T>>) {
        let (to, told) = channel();
        (Process { child: None, to, account: Account::default(), inbox: inbox.clone(), number }, told)
    }
    pub fn page(number: u64, inbox: &Inbox) -> io::Result<Process<ToPage>> {
        let (p, told) = process(number, inbox);
        PAGES.with_borrow_mut(|a| a.push((number, told, p.account.clone())));
        Ok(p)
    }
    /// What the window hears when a page says this.
    pub fn news(number: u64, bytes: &[u8], account: &Account) -> News {
        match hear(&mut &bytes[..], account) {
            Ok(Some(m)) => News::Page(number, m, Gate::new(1).enter(1)),
            Ok(None) => News::PageGone(number, None),
            Err(why) => News::PageGone(number, Some(why)),
        }
    }
    pub fn net(_: &[String], inbox: &Inbox) -> io::Result<Process<ToNet>> {
        let (p, told) = process(0, inbox);
        NETS.with_borrow_mut(|a| a.push(told));
        Ok(p)
    }
}
#[cfg(test)]
pub(crate) use played::{net, page};

#[cfg(not(test))]
pub fn page(number: u64, inbox: &Inbox) -> io::Result<Process<ToPage>> {
    let (child, to, from) = spawn(&["--page".into()])?;
    Ok(talk(number, inbox, Some(child), to, from))
}
/// Talk to a page through these two ends.
pub fn talk(number: u64, inbox: &Inbox, child: Option<Child>, to: impl Write + Send + 'static, mut from: impl Read + Send + 'static) -> Process<ToPage> {
    let (tell, told) = channel();
    std::thread::spawn(move || write(told, to));
    let (account, own) = (Account::default(), inbox.clone());
    let process = Process { child, to: tell, account: account.clone(), inbox: inbox.clone(), number };
    std::thread::spawn(move || {
        let door = Gate::new(AT_THE_DOOR);
        let why = loop {
            match hear(&mut from, &account) {
                Ok(Some(m)) => {
                    let ticket = door.enter(1);
                    own.put(News::Page(number, m, ticket));
                }
                Ok(None) => break None,
                Err(why) => break Some(why),
            }
        };
        own.put(News::PageGone(number, why));
    });
    process
}
/// How many messages of one page wait for the window. The page waits then before it can say more.
const AT_THE_DOOR: usize = 64;

/// Count so much. What the page took back just now goes as soon as the window hears of it, so this waits a moment.
fn room_for(account: &Account, bytes: usize) -> Result<Hold, &'static str> {
    let start = Instant::now();
    loop {
        match account.take(bytes) {
            Some(hold) => return Ok(hold),
            None if start.elapsed() > Duration::from_secs(2) || bytes > MOST => return Err(TOO_MUCH),
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}
/// The next message of a page, made ready. None at the end of the talk, and the reason if the window ends it.
fn hear(from: &mut impl Read, account: &Account) -> Result<Option<Heard>, &'static str> {
    let Ok(n) = length(from) else { return Ok(None) };
    let Some(n) = n else { return Ok(None) };
    // The bytes as they came, and what is made of them.
    let raw = room_for(account, n)?;
    // What is made of them is about as long.
    drop(room_for(account, n)?);
    let room = account.free();
    let (m, size) = match body::<FromPage>(from, n, room) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::OutOfMemory => return Err(TOO_MUCH),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => return Err(NO_SENSE),
        Err(_) => return Ok(None),
    };
    let mut hold = room_for(account, size)?;
    drop(raw);
    Ok(Some(match m {
        FromPage::Picture { id, w, h, pixels, .. } => {
            let size = pixels.0.len();
            let _meanwhile = room_for(account, 2 * size)?;
            let image = shelf::pack(w, h, pixels.0);
            hold.shrink(if image.is_some() { size } else { 0 });
            Heard::Picture(id, image, hold)
        }
        FromPage::OwnFont { number, bytes } => Heard::Font(number, draw::read_font(&bytes.0), hold),
        FromPage::Scene { scene } => Heard::Scene(Box::new(scene), hold),
        FromPage::Title { text } => Heard::Say(FromPage::Title { text: text.chars().take(1000).collect() }),
        other => Heard::Say(other),
    }))
}

#[cfg(not(test))]
pub fn net(arguments: &[String], inbox: &Inbox) -> io::Result<Process<ToNet>> {
    let all: Vec<String> = ["--net".to_owned()].into_iter().chain(arguments.iter().cloned()).collect();
    let (child, to, mut from) = spawn(&all)?;
    let (tell, told) = channel();
    std::thread::spawn(move || write(told, to));
    let own = inbox.clone();
    std::thread::spawn(move || {
        while let Ok(Some(m)) = receive::<FromNet>(&mut from) {
            own.put(News::Net(m));
        }
        own.put(News::NetGone);
    });
    Ok(Process { child: Some(child), to: tell, account: Account::default(), inbox: inbox.clone(), number: 0 })
}

/// How much of a file of this computer is on its way to a page at once, and how long one may be.
const ON_THE_WAY: usize = 1 << 20;
pub const LONGEST: u64 = breener_net::LONGEST as u64;
/// Read a file for a page. It is one that has an end, and not too long.
pub fn read(path: PathBuf, page: u64, id: u32, inbox: &Inbox) {
    let inbox = inbox.clone();
    std::thread::spawn(move || {
        let all = || -> Result<(), String> {
            let failed = |e: io::Error| format!("This file cannot be read\n{e}.");
            let usual = |m: std::fs::Metadata| if !m.is_file() {
                Err("This is not a file to read\nIt is a folder, a device, or something else that has no end.".to_owned())
            } else if m.len() > LONGEST {
                Err(format!("This file is too large\nIt has {} MB, and Breener reads up to {}.", m.len() >> 20, LONGEST >> 20))
            } else {
                Ok(())
            };
            // Before it is opened, as some things wait for somebody when they are, and after, as it can have changed.
            std::fs::metadata(&path).map_err(failed).and_then(usual)?;
            let mut file = std::fs::File::open(&path).map_err(failed)?;
            file.metadata().map_err(failed).and_then(usual)?;
            inbox.put(News::File(page, id, File::Begin));
            let door = Gate::new(ON_THE_WAY);
            let mut left = LONGEST;
            loop {
                let mut part = Vec::new();
                let n = (&mut file).take(left.min(1 << 16)).read_to_end(&mut part).map_err(failed)?;
                if n == 0 {
                    return Ok(());
                }
                left -= n as u64;
                let ticket = door.enter(n);
                inbox.put(News::File(page, id, File::Part(part, ticket)));
            }
        };
        let end = all().err();
        inbox.put(News::File(page, id, File::End(end)));
    });
}

/// What the process of a page does.
pub fn be_page() {
    // The window waits when a page is slow to read, and it makes the network wait.
    let (to, from) = sync_channel(64);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(Some(m)) = receive::<ToPage>(&mut input) {
            if to.send(m).is_err() {
                return;
            }
        }
    });
    // A page with very many elements inside each other needs room.
    let run = std::thread::Builder::new().stack_size(256 << 20).spawn(move || {
        let mut out = io::BufWriter::with_capacity(1 << 16, io::stdout());
        breener_page::run(from, Box::new(move |m| {
            if send(&mut out, &m).is_err() {
                std::process::exit(0);
            }
        }));
    });
    if run.map(std::thread::JoinHandle::join).is_err() {
        std::process::exit(1);
    }
}
const _: () = assert!(MOST > 4 * breener_page::PICTURE);
