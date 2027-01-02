//! What has to come of cookies and of fields, as a file says it. Each line is a word and its fields between tabs, where
//! `\xNN` is a byte:
//!
//! - `case NAME`: the start of a case, with no cookies and no page.
//! - `set SECONDS ADDRESS WAY COOKIE`: an answer from there with this cookie. WAY has an `o` for a page of the same site,
//!   a `v` for a visit, an `s` for a method that only asks, and a `j` for a script.
//! - `get SECONDS ADDRESS WAY WANT`: what goes there with a request.
//! - `page ADDRESS TEXT`: a page.
//! - `type ID TEXT`, `tick ID`, and `choose ID OPTION...`: what somebody does with it, and `set-value ID TEXT` a script.
//! - `wrong ID NAME yes|no`: whether that is wrong with a field, where `any` is anything.
//! - `send FORM BUTTON ADDRESS TYPE BODY`: what its form sends. The line between the parts of a body is `BOUNDARY`.

use breener_dom::{a, Document, NodeId};
use breener_form as form;
use breener_store::cookies::{Ask, Jar};
use breener_url::Url;
use std::path::Path;

fn bytes(field: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = field.as_bytes();
    while let [first, more @ ..] = rest {
        rest = more;
        match more {
            [b'x', h, l, after @ ..] if *first == b'\\' => {
                let digit = |b: &u8| (*b as char).to_digit(16).unwrap_or(0) as u8;
                out.push(digit(h) * 16 + digit(l));
                rest = after;
            }
            _ => out.push(*first),
        }
    }
    out
}
fn text(field: &str) -> String {
    String::from_utf8_lossy(&bytes(field)).into_owned()
}
fn shown(b: &[u8]) -> String {
    b.escape_ascii().to_string()
}

#[derive(Default)]
struct Case {
    name: String,
    jar: Jar,
    page: Option<(Url, Document)>,
    bad: Option<String>,
}
impl Case {
    fn line(&mut self, f: &[&str]) -> Option<()> {
        match *f {
            ["set" | "get", now, url, way, last] => {
                let url = Url::parse(url)?;
                let has = |c| way.contains(c);
                let ask = Ask { url: &url, own: has('o'), visit: has('v'), safe: has('s'), script: has('j') };
                let (now, last) = (now.parse().ok()?, bytes(last));
                if f[0] == "set" {
                    self.jar.set(&ask, &last, now);
                } else {
                    let got = self.jar.get(&ask, now);
                    if got != last {
                        self.bad = Some(format!("{} where it should be {}", shown(&got), shown(&last)));
                    }
                }
            }
            ["page", url, page] => self.page = Some((Url::parse(url)?, form::settled(breener_html::parse(&text(page))))),
            [word, ref rest @ ..] => {
                let (url, doc) = self.page.as_mut()?;
                let by = |doc: &Document, id: &str| -> Option<NodeId> { doc.all(doc.root()).find(|n| doc.el(*n).is_some_and(|e| e.attr(a::ID) == Some(id))) };
                let n = by(doc, rest.first()?);
                let index = form::Index::new(doc);
                match (word, &rest[1..]) {
                    ("type", [t]) => form::write(doc, n?, &text(t)),
                    ("set-value", [t]) => form::set_value(doc, n?, &text(t)),
                    ("tick", []) => {
                        form::click(doc, &index, n?);
                    }
                    ("choose", these) => {
                        let these: Option<Vec<NodeId>> = these.iter().map(|o| by(doc, o)).collect();
                        form::choose(doc, n?, &these?);
                    }
                    ("wrong", [name, want]) => {
                        let all = form::wrong(doc, &index, n?);
                        let is = if *name == "any" { !all.is_empty() } else { all.iter().any(|w| w.name() == *name) };
                        if is != (*want == "yes") {
                            self.bad = Some(format!("{name} is {is}, and all is {all:?}"));
                        }
                    }
                    ("send", [button, want, kind, body]) => {
                        let utf8 = |t: &str| t.as_bytes().to_vec();
                        let sent = form::submission(doc, &index, n?, by(doc, button), (3, 4), (url, url), ("UTF-8", &utf8), &|_| false, 7)?;
                        let (own, parts) = sent.post.unwrap_or_default();
                        let parts: Vec<u8> = parts.into_iter().flat_map(|p| if let form::Part::Bytes(b) = p { b } else { Vec::new() }).collect();
                        let line = form::boundary(7);
                        let got = [sent.url.to_string(), own.replace(&line, "BOUNDARY"), shown(&parts).replace(&line, "BOUNDARY")];
                        if got != [text(want), text(kind), shown(&bytes(body))] {
                            self.bad = Some(format!("{}\n    where it should be {want} | {kind} | {body}", got.join(" | ")));
                        }
                    }
                    _ => return None,
                }
            }
            [] => {}
        }
        Some(())
    }
}

/// Go through all cases of a file, and say which are not as they should be.
pub fn run(file: &Path) -> bool {
    let all = match std::fs::read_to_string(file) {
        Ok(all) => all,
        Err(e) => {
            eprintln!("{}: {e}", file.display());
            return false;
        }
    };
    let (mut count, mut bad) = (0, 0);
    let mut end = |c: &Case| {
        count += usize::from(!c.name.is_empty());
        if let Some(why) = &c.bad {
            bad += 1;
            if bad <= 60 {
                println!("{}\n    {why}", c.name);
            }
        }
    };
    let mut case = Case::default();
    for l in all.lines() {
        let fields: Vec<&str> = l.split('\t').collect();
        if let ["case", name] = fields[..] {
            end(&case);
            case = Case { name: text(name), ..Case::default() };
        } else if case.bad.is_none() && case.line(&fields).is_none() {
            case.bad = Some(format!("nothing came of: {l}"));
        }
    }
    end(&case);
    println!("{} of {count} are as they should be", count - bad);
    bad == 0
}
