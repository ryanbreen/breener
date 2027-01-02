//! The `pattern` of a field, which is a regular expression of ECMAScript with the flag `v` that fits the whole value.
//! Wonderland's engine reads it, in a room and a time of its own.

use bu_js::{Host, Limits, Value, Vm};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

struct Clock(Instant);
impl Host for Clock {
    fn now(&self) -> f64 {
        0.0
    }
    fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }
    fn random(&self) -> u64 {
        1
    }
}
/// How long one pattern may look at one value. It is asked again at every letter.
const TIME: Duration = Duration::from_millis(50);
const KNOWN: usize = 256;
/// A longer value or pattern is nobody's postal code.
const LONGEST: usize = 1 << 16;

fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for u in text.encode_utf16() {
        match u8::try_from(u) {
            Ok(b) if b.is_ascii_alphanumeric() || b == b' ' => out.push(b as char),
            _ => out.push_str(&format!("\\u{u:04x}")),
        }
    }
    out.push('"');
    out
}

/// Whether a value fits. One that is no pattern, or that takes too long, fits everything.
pub fn fits(pattern: &str, value: &str) -> bool {
    thread_local! {
        static KNOWN_ONES: RefCell<HashMap<(Box<str>, Box<str>), bool>> = RefCell::default();
    }
    if pattern.len() > LONGEST || value.len() > LONGEST {
        return true;
    }
    let key = (Box::from(pattern), Box::from(value));
    if let Some(known) = KNOWN_ONES.with_borrow(|k| k.get(&key).copied()) {
        return known;
    }
    let out = ask(pattern, value);
    KNOWN_ONES.with_borrow_mut(|k| {
        if k.len() >= KNOWN {
            k.clear();
        }
        k.insert(key, out);
    });
    out
}
fn ask(pattern: &str, value: &str) -> bool {
    let limits = Limits { memory: 16 << 20, frames: 100, stack: 256 << 10, time: Some(TIME) };
    let mut vm = Vm::new(Rc::new(Clock(Instant::now())), limits);
    vm.restart_clock();
    // The pattern has to be one by itself: `a)(b` is none.
    let script = format!("new RegExp({0}, 'v'); new RegExp('^(?:' + {0} + ')$', 'v').test({1})", quoted(pattern), quoted(value));
    !matches!(vm.run_script("pattern", script), Ok(Value::Bool(false)))
}

#[test]
fn patterns_are_whole_and_end() {
    for (p, v, fit) in [("a|bc", "bc", true), ("a|bc", "abc", false), ("a)(b", "x", true), ("\\p{L}+", "\u{e9}t\u{e9}", true), ("[a-z&&[^q]]", "q", false), (".", "\u{1f600}", true), ("(", "x", true), ("a\"'\\\\", "a\"'\\", true)] {
        assert_eq!(fits(p, v), fit, "{p} {v}");
    }
    let start = Instant::now();
    fits("(a*)*b", &"a".repeat(64));
    assert!(start.elapsed() < Duration::from_secs(2));
}
