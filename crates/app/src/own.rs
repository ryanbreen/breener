//! What belongs to the person in front of the window: where they have been, their bookmarks, the tabs for the next start,
//! and what they saved. Cookies and logins are none of it: those stay with the process of the network.

use breener_net::{Way, Who};
use breener_store::past::{History, Kept, Mark, Marking, Marks, Tabs, Window};
use breener_store::{now, Log};
use std::io;
use std::path::Path;

/// A file that is saved, or was.
#[derive(Clone, Debug)]
pub struct Download {
    /// The request of the network that brings it, as long as it is on its way.
    pub id: Option<u32>,
    pub url: String,
    pub who: Who,
    pub jar: u32,
    /// Where it belongs, and where it is until it is whole.
    pub path: String,
    pub part: String,
    /// 0 if nobody knows it.
    pub size: u64,
    pub bytes: u64,
    /// By this the server knows its file again. Without it there is no going on.
    pub mark: String,
    pub state: State,
    pub at: i64,
    /// What could not be done for the file when it was whole. It is not offered to be opened then.
    pub lacks: Option<String>,
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum State {
    Going,
    Done,
    Stopped,
    /// The reason.
    Failed(String),
}
impl Download {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
    pub fn can_go_on(&self) -> bool {
        !self.mark.is_empty() && matches!(self.state, State::Stopped | State::Failed(_))
    }
    /// Whether Breener leads somebody to the file.
    pub fn can_open(&self) -> bool {
        self.state == State::Done && self.lacks.is_none()
    }
    /// How it is, in a few words.
    pub fn says(&self) -> String {
        match &self.state {
            State::Going if self.size > 0 => format!("{} of {}", bytes(self.bytes), bytes(self.size)),
            State::Going => format!("{} so far", bytes(self.bytes)),
            State::Done => self.lacks.as_ref().map_or_else(|| bytes(self.bytes), |why| format!("Be careful. {why} {}", bytes(self.bytes))),
            State::Stopped => format!("Stopped at {}", bytes(self.bytes)),
            State::Failed(why) => why.replace('\n', ". "),
        }
    }
}
/// A number of bytes as people read it.
pub fn bytes(n: u64) -> String {
    match n {
        1 => "1 byte".to_owned(),
        0..=999 => format!("{n} bytes"),
        1000..=999_999 => format!("{} KB", n / 1000),
        1_000_000..=999_999_999 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.2} GB", n as f64 / 1e9),
    }
}

/// How many downloads the list has. Those that are on their way are never left out.
const MOST: usize = 200;

#[derive(Default)]
pub struct Own {
    pub history: History,
    pub marks: Log<Marks>,
    tabs: Log<Tabs>,
    /// The newest first.
    pub downloads: Vec<Download>,
}
impl Own {
    /// Everything of a folder, or of nothing, which is gone at the end.
    pub fn open(at: Option<&Path>) -> Self {
        let Some(at) = at.filter(|p| breener_store::folder(p).is_ok()) else { return Self::default() };
        Self { history: Log::open(&at.join("history")), marks: Log::open(&at.join("bookmarks")), tabs: Log::open(&at.join("tabs")), downloads: Vec::new() }
    }
    /// The tabs of the last time, once.
    pub fn before(&self) -> Option<Window> {
        self.tabs.0.clone()
    }
    /// Write down what is open. To FORGET what was open before, the file is written as a whole.
    pub fn keep_tabs(&mut self, shown: usize, tabs: Vec<Kept>, forget: bool) -> io::Result<()> {
        let new = Window { shown: shown as u32, tabs };
        if forget {
            self.tabs.change_here(new);
            return self.tabs.wipe();
        }
        if self.tabs.0.as_ref() == Some(&new) {
            return Ok(());
        }
        self.tabs.change(new)
    }
    /// Make a bookmark, or take it away. Whether it is there now.
    pub fn mark(&mut self, url: &str, title: &str) -> io::Result<bool> {
        let there = self.marks.has(url);
        self.marks.change(if there {
            Marking::Drop { url: url.to_owned() }
        } else {
            Marking::Add { mark: Mark { url: url.to_owned(), title: title.chars().take(300).collect(), at: now() } }
        })?;
        Ok(!there)
    }
    pub fn download(&mut self, d: Download) {
        // One that goes on is the same one.
        self.downloads.retain(|o| o.part != d.part);
        self.downloads.insert(0, d);
        while self.downloads.len() > MOST {
            let Some(old) = self.downloads.iter().rposition(|d| d.state != State::Going) else { break };
            self.downloads.remove(old);
        }
    }
    pub fn of(&mut self, id: u32) -> Option<&mut Download> {
        self.downloads.iter_mut().find(|d| d.id == Some(id))
    }
}

/// What the network is asked when a download goes on.
pub fn again(d: &Download) -> Way {
    Way {
        save: true,
        jar: d.jar,
        resume: d.can_go_on().then(|| breener_net::Resume { part: d.part.clone(), path: d.path.clone(), mark: d.mark.clone() }),
        ..Way::person()
    }
}
