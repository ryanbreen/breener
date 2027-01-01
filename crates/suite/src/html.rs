//! html5lib-tests: the tokenizer's, in JSON, and those of tree construction, which web-platform-tests keeps now.

use breener_dom::{a, tree, Atom, Kind, Ns, Quirks};
use breener_html::tokenizer::{State, Token, Tokenizer};
use breener_html::Parser;
use libjson::Value;
use std::path::{Path, PathBuf};

fn files(folder: &Path, kind: &str) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == kind)).collect();
    all.sort();
    all
}

/// Undo `\uXXXX`, which the tests that need odd characters write twice. None where half a pair stands alone,
/// which no text of ours can hold.
fn unescaped(text: &str) -> Option<String> {
    let mut units = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("\\u") {
        units.extend(rest[..at].encode_utf16());
        units.push(u16::from_str_radix(rest.get(at + 2..at + 6)?, 16).ok()?);
        rest = &rest[at + 6..];
    }
    units.extend(rest.encode_utf16());
    String::from_utf16(&units).ok()
}

pub fn tokenizer(folder: &Path, show: bool) {
    let (mut good, mut bad, mut left) = (0, 0, 0);
    for file in files(folder, "test") {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let Ok(root) = libjson::from_str::<Value>(&text) else {
            println!("{}: not read", file.display());
            continue;
        };
        let tests = root.get("tests").or_else(|| root.get("xmlViolationTests")).and_then(Value::as_array);
        let xml = root.get("tests").is_none();
        for test in tests.into_iter().flatten() {
            let twice = test.get("doubleEscaped").and_then(Value::as_bool) == Some(true);
            let read = |v: &Value| v.as_str().and_then(|s| if twice { unescaped(s) } else { Some(s.to_owned()) });
            let name = test.get("description").and_then(Value::as_str).unwrap_or("");
            let Some(input) = test.get("input").and_then(&read) else {
                left += 1;
                continue;
            };
            let expected: Option<Vec<String>> = test.get("output").and_then(Value::as_array).map(|a| a.as_slice()).unwrap_or(&[]).iter()
                .map(|token| expect(token, &read)).collect();
            // Rules for a tree that becomes XML are of no use here.
            let Some(expected) = expected.filter(|_| !xml) else {
                left += 1;
                continue;
            };
            let states: Vec<&str> = test.get("initialStates").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
            let states = if states.is_empty() { vec!["Data state"] } else { states };
            let last = test.get("lastStartTag").and_then(Value::as_str).unwrap_or("");
            for state in states {
                let state = match state {
                    "Data state" => State::Data,
                    "RCDATA state" => State::Rcdata,
                    "RAWTEXT state" => State::Rawtext,
                    "Script data state" => State::Script,
                    "PLAINTEXT state" => State::Plaintext,
                    _ => State::Cdata,
                };
                let whole = run(state, last, &[&input]);
                let parts: Vec<&str> = input.char_indices().map(|(at, c)| &input[at..at + c.len_utf8()]).collect();
                if whole == expected && run(state, last, &parts) == expected {
                    good += 1;
                } else {
                    bad += 1;
                    if show {
                        println!("{} {name} {state:?}\n  input    {input:?}\n  expected {expected:?}\n  found    {whole:?}", file.display());
                    }
                }
            }
        }
    }
    println!("tokenizer: {good} pass, {bad} fail, {left} not run");
}

fn expect(token: &Value, read: &dyn Fn(&Value) -> Option<String>) -> Option<String> {
    let parts = token.as_array()?;
    let text = |n: usize| parts.get(n).and_then(read);
    Some(match parts.first()?.as_str()? {
        "Character" => format!("text {:?}", text(1)?),
        "Comment" => format!("comment {:?}", text(1)?),
        "DOCTYPE" => format!("doctype {:?} {:?} {:?} {}", text(1), text(2), text(3), parts.get(4).and_then(Value::as_bool) == Some(false)),
        "EndTag" => format!("end {:?}", text(1)?),
        "StartTag" => {
            let mut attrs = Vec::new();
            if let Some(Value::Object(map)) = parts.get(2) {
                for (name, value) in map.iter() {
                    attrs.push((read(&Value::String(name.to_string()))?, read(value)?));
                }
            }
            attrs.sort();
            format!("start {:?} {attrs:?} {}", text(1)?, parts.get(3).and_then(Value::as_bool) == Some(true))
        }
        _ => return None,
    })
}

fn run(state: State, last: &str, parts: &[&str]) -> Vec<String> {
    let mut tokens = Tokenizer::new(state, last);
    let mut out: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut take = |tokens: &mut Tokenizer| {
        while let Some(token) = tokens.next(state == State::Cdata) {
            if let Token::Text(t) = token {
                text += &t;
                continue;
            }
            if !text.is_empty() {
                out.push(format!("text {:?}", std::mem::take(&mut text)));
            }
            out.push(match token {
                Token::Eof => return,
                Token::Comment(t) => format!("comment {t:?}"),
                Token::Instruction(t, d) => format!("instruction {t:?} {d:?}"),
                Token::Doctype { name, public, system, quirks } => format!("doctype {name:?} {public:?} {system:?} {quirks}"),
                Token::End(tag) => format!("end {:?}", tag.name.as_str()),
                Token::Start(tag) => {
                    let mut attrs: Vec<(String, String)> = tag.attrs.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
                    attrs.sort();
                    format!("start {:?} {attrs:?} {}", tag.name.as_str(), tag.closed)
                }
                Token::Text(_) => String::new(),
            });
        }
    };
    for part in parts {
        tokens.feed(part);
        take(&mut tokens);
    }
    tokens.end();
    take(&mut tokens);
    out
}

#[derive(Default)]
struct Case {
    data: String,
    tree: String,
    context: Option<String>,
    /// Scripts are on, or off. Without either the answer is the same.
    scripts: Option<bool>,
    scripted: bool,
}

fn cases(text: &str) -> Vec<Case> {
    let mut all: Vec<Case> = Vec::new();
    let mut part = "";
    for line in text.split('\n') {
        match line {
            "#data" if matches!(part, "" | "#document" | "#description") => {
                all.push(Case::default());
                part = line;
                continue;
            }
            "#errors" | "#new-errors" | "#document-fragment" | "#script-on" | "#script-off" | "#document" | "#description"
                if !part.is_empty() && (part != "#document" || line == "#description") => {
                part = line;
                if let (Some(case), "#script-on" | "#script-off") = (all.last_mut(), line) {
                    case.scripts = Some(line == "#script-on");
                }
                continue;
            }
            _ => {}
        }
        let Some(case) = all.last_mut() else { continue };
        match part {
            "#data" => case.data = format!("{}{line}\n", case.data),
            "#document" => case.tree = format!("{}{line}\n", case.tree),
            "#document-fragment" if !line.is_empty() => case.context = Some(line.into()),
            _ => {}
        }
    }
    for case in &mut all {
        case.data.pop();
        case.tree = case.tree.trim_end_matches('\n').into();
    }
    all
}

pub fn construction(folder: &Path, show: bool) {
    let (mut good, mut bad, mut left) = (0, 0, Vec::new());
    for file in files(folder, "dat") {
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let Ok(text) = std::fs::read(&file) else { continue };
        let text = String::from_utf8_lossy(&text).into_owned();
        for mut case in cases(&text) {
            case.scripted = name.starts_with("scripted");
            // These change the tree with a script of their own.
            if case.scripted || case.scripts.is_none() && case.data.contains("document.") {
                left.push(format!("{name}: {}", case.data.lines().next().unwrap_or("")));
                continue;
            }
            let modes = case.scripts.map_or(vec![false, true], |on| vec![on]);
            for scripts in modes {
                let found = built(&case, scripts);
                if found == case.tree {
                    good += 1;
                } else {
                    bad += 1;
                    if show {
                        println!("{name} scripts {scripts} {:?}\n{}\n-- expected\n{}\n-- found\n{found}\n", case.context, case.data, case.tree);
                    }
                }
            }
        }
    }
    println!("tree construction: {good} pass, {bad} fail, {} not run", left.len());
    left.iter().for_each(|l| println!("  needs scripts: {l}"));
}

fn built(case: &Case, scripts: bool) -> String {
    let text = match &case.context {
        None => {
            let mut parser = Parser::new(scripts);
            parser.feed(&case.data);
            let doc = parser.end();
            tree(&doc, doc.root())
        }
        Some(context) => {
            let (ns, name) = match context.split_once(' ') {
                Some(("svg", name)) => (Ns::Svg, name),
                Some((_, name)) => (Ns::MathMl, name),
                None => (Ns::Html, context.as_str()),
            };
            let mut parser = Parser::fragment(ns, Atom::new(name), vec![], Quirks::No, scripts);
            parser.feed(&case.data);
            let doc = parser.end();
            let Some(html) = doc.children(doc.root()).find(|&n| doc.is(n, a::HTML)) else { return String::new() };
            debug_assert!(matches!(doc.kind(html), Kind::Element(_)));
            tree(&doc, html)
        }
    };
    text.trim_end_matches('\n').into()
}
