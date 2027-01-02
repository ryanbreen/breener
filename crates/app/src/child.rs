//! The other processes: one for the network, and one for each page. Each is this same program, started anew, with no
//! more than its two pipes. Nothing here waits for them: what they say lands in a box, and what they are told goes
//! through a thread of its own, so one that hangs or ends leaves the window as it is.

use breener_net::{FromNet, ToNet};
use breener_page::scene::{FromPage, ToPage};
use breener_wire::{receive, send, Wire};
use std::collections::VecDeque;
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, PoisonError};

pub enum News {
    Net(FromNet),
    NetGone,
    /// From the page with this number.
    Page(u64, FromPage),
    PageGone(u64),
    /// A file of this computer, for a request of a page: its bytes, or why there are none.
    File(u64, u32, io::Result<Vec<u8>>),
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
        // One byte is enough until somebody looks.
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

/// A process and the way to it. It ends with this value.
pub struct Process<T> {
    child: Child,
    to: Sender<T>,
}
impl<T> Process<T> {
    pub fn say(&self, m: T) {
        // One that is gone says so by itself.
        let _ = self.to.send(m);
    }
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
}
impl<T> Drop for Process<T> {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start<T, F>(arguments: &[String], inbox: &Inbox, news: impl Fn(F) -> News + Send + 'static, gone: News) -> io::Result<Process<T>>
where
    T: Wire + Send + 'static,
    F: Wire,
{
    let own = std::env::current_exe().or_else(|_| std::env::args_os().next().map(PathBuf::from).ok_or(io::ErrorKind::NotFound))?;
    let mut child = Command::new(own).args(arguments).env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let (Some(mut to), Some(mut from)) = (child.stdin.take(), child.stdout.take()) else { return Err(io::ErrorKind::BrokenPipe.into()) };
    let (tell, told) = channel::<T>();
    std::thread::spawn(move || {
        for m in told {
            if send(&mut to, &m).is_err() {
                return;
            }
        }
    });
    let inbox = inbox.clone();
    std::thread::spawn(move || {
        while let Ok(Some(m)) = receive::<F>(&mut from) {
            inbox.put(news(m));
        }
        inbox.put(gone);
    });
    Ok(Process { child, to: tell })
}

/// How the scripts of pages run.
#[derive(Clone, Copy, Default)]
pub struct PageOptions {
    /// Not at all.
    pub quiet: bool,
    /// Write down which names they ask for in vain.
    pub missing: bool,
}

pub fn page(number: u64, options: PageOptions, inbox: &Inbox) -> io::Result<Process<ToPage>> {
    let mut a = vec!["--page".to_owned()];
    a.extend(options.quiet.then(|| "--no-scripts".to_owned()));
    a.extend(options.missing.then(|| "--missing".to_owned()));
    start(&a, inbox, move |m: FromPage| News::Page(number, m), News::PageGone(number))
}
pub fn net(arguments: &[String], inbox: &Inbox) -> io::Result<Process<ToNet>> {
    let all: Vec<String> = ["--net".to_owned()].into_iter().chain(arguments.iter().cloned()).collect();
    start(&all, inbox, News::Net, News::NetGone)
}

/// What the process of a page does.
pub fn be_page(options: PageOptions) {
    let options = breener_page::Options { quiet: options.quiet, missing: options.missing };
    let (to, from) = channel();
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
        }), options);
    });
    if run.map(std::thread::JoinHandle::join).is_err() {
        std::process::exit(1);
    }
}
