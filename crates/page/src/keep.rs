//! What somebody wrote into a page, so that it is there again when they come back to it. The window keeps it as bytes that
//! only this process reads, and gives it to nobody but the same origin.
//!
//! A password is not kept, nor what a page asks to be forgotten with `autocomplete=off`, nor the number of a card.

use crate::{scene::FromPage, Page};
use breener_dom::{a, Atom, Document, NodeId};
use breener_form::{self as form, Index, Kind};
use breener_wire::{pack, wire, Bytes};

/// How many fields are kept, and how many bytes of them. What is larger is not kept at all.
const MOST: usize = 4096;
pub const LONGEST: usize = 2 << 20;
/// While somebody writes, no more than this is said again for each letter.
const AT_ONCE: usize = 64 << 10;

wire! {
    struct Said {
        /// Which field of the page it is, and what it is called, so that a page that changed does not get it in a wrong one.
        at: u32,
        name: String,
        value: Option<String>,
        on: Option<bool>,
        chosen: Option<Vec<u32>>,
    }
}
wire! {
    struct All {
        fields: Vec<Said>,
    }
}

fn is_kept(doc: &Document, index: &Index, n: NodeId, kind: Kind) -> bool {
    let word = |n: NodeId| doc.el(n).and_then(|e| e.attr(Atom::new("autocomplete"))).map(str::to_ascii_lowercase);
    let own = word(n);
    let secret = own.as_deref().is_some_and(|w| w.split_ascii_whitespace().any(|w| w == "off" || w == "one-time-code" || w.starts_with("cc-") || w.ends_with("-password")));
    let of_form = own.is_none() && index.form(n).and_then(word).as_deref() == Some("off");
    !secret && !of_form && kind != Kind::Password
}
fn name(doc: &Document, n: NodeId, kind: Kind) -> String {
    format!("{kind:?} {}", doc.el(n).and_then(|e| e.attr(a::NAME)).unwrap_or(""))
}

impl Page {
    /// Say what the fields of the page say now, if that is something else than the page itself had in them.
    pub(crate) fn keep(&mut self) {
        if !self.hands.unkept {
            return;
        }
        let said = self.with(|p, doc| {
            let index = p.index(doc);
            let (mut all, mut size) = (Vec::new(), 0);
            for (at, &n) in index.all().iter().enumerate() {
                let Some((kind, s)) = form::kind(doc, n).zip(doc.el(n)) else { continue };
                let own = s.state.as_deref();
                let value = own.filter(|s| s.written).and_then(|s| s.value.as_deref());
                let on = own.and_then(|s| s.checked).filter(|_| matches!(kind, Kind::Checkbox | Kind::Radio));
                let chosen = (kind == Kind::Select).then(|| form::options(doc, n)).filter(|o| o.iter().any(|o| doc.el(*o).is_some_and(|e| e.state.as_ref().is_some_and(|s| s.checked.is_some()))));
                if value.is_none() && on.is_none() && chosen.is_none() || !is_kept(doc, &index, n, kind) {
                    continue;
                }
                let chosen = chosen.map(|all| all.iter().enumerate().filter(|(_, o)| form::is_chosen(doc, **o)).map(|o| o.0 as u32).collect::<Vec<_>>());
                size += value.map_or(0, str::len) + chosen.as_ref().map_or(0, Vec::len) * 4;
                if all.len() == MOST || size > LONGEST / 2 {
                    return (size, None);
                }
                all.push(Said { at: at as u32, name: name(doc, n, kind), value: value.map(str::to_owned), on, chosen });
            }
            (size, Some(all))
        });
        let Some((size, all)) = said else { return };
        if size > AT_ONCE && self.hands.writing {
            return;
        }
        self.hands.unkept = false;
        let bytes = match all {
            Some(fields) if !fields.is_empty() => pack(&All { fields }),
            _ => Vec::new(),
        };
        if bytes.len() <= LONGEST {
            self.say(FromPage::Kept { fields: Bytes(bytes) });
        }
    }
    /// Put back what was written here before.
    pub(crate) fn give_back(&mut self, doc: &mut Document) {
        let Some(bytes) = self.hands.before_all.take() else { return };
        let mut rest = bytes.0.as_slice();
        let Ok(Some(All { fields })) = breener_wire::receive::<All>(&mut rest) else { return };
        let index = Index::new(doc);
        for f in fields {
            let Some(&n) = index.all().get(f.at as usize) else { continue };
            let Some(kind) = form::kind(doc, n).filter(|k| name(doc, n, *k) == f.name && is_kept(doc, &index, n, *k)) else { continue };
            if let Some(t) = f.value {
                form::write(doc, n, &t);
            }
            match f.on {
                Some(on) if kind == Kind::Checkbox || on => form::set_checked(doc, &index, n, on),
                _ => {}
            }
            if let Some(these) = f.chosen {
                let options = form::options(doc, n);
                let these: Vec<NodeId> = these.iter().filter_map(|o| options.get(*o as usize).copied()).collect();
                form::choose(doc, n, &these);
            }
        }
        self.hands.unkept = true;
    }
}
