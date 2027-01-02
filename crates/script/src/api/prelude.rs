//! What the part of the library that is written in JavaScript gets: an object with these functions.

use crate::bind::{class, number, Cx, Give};
use crate::events::{new_target, Target};
use crate::href::Record;
use crate::scripts::{Load, LoadKind};
use crate::worker::Errand;
use breener_dom::NodeId;
use breener_html::encoding::{Decoder, Encoding};
use bu_js::{Call, NativeFn, Res, Value, Vm};

pub const FUNCTIONS: &[(&str, NativeFn)] = &[
    ("store", store), ("trace", trace), ("target", new_target), ("say", say), ("load", load), ("loadNow", load_now), ("stop", stop), ("random", random), ("now", now), ("define", define),
    ("encode", encode), ("decode", decode), ("encoding", encoding), ("base64", base64), ("unbase64", unbase64), ("url", url), ("setUrl", set_url),
    ("media", media), ("fire", fire), ("isHeard", is_heard), ("task", task), ("describe", describe), ("timeZone", time_zone), ("digest", digest),
    ("refuses", refuses), ("sheet", sheet), ("sheetMark", sheet_mark), ("hold", hold), ("looks", looks), ("zone", zone), ("useSheets", use_sheets), ("styleOf", style_of), ("setStyleText", set_style_text), ("entries", entries),
    ("isBusy", is_busy), ("setState", set_state), ("wrong", wrong), ("startOf", start_of), ("isNode", is_node), ("copyNode", copy_node),
    ("handler", handler), ("setHandler", set_handler), ("decodeBody", decode_body), ("bytes", bytes), ("pageSize", page_size),
    ("canvas", canvas), ("color", color), ("go", go), ("readDocument", read_document), ("write", write), ("box", box_of), ("upgrade", upgrade), ("supports", supports),
    ("iterators", iterators), ("latin", latin), ("internalsOf", internals_of), ("userAgent", user_agent), ("fixBase", fix_base), ("isPage", is_page), ("isDark", is_dark),
    ("workerName", worker_name), ("workerUrl", worker_url), ("workerModule", worker_module), ("startWorker", start_worker), ("send", send), ("endWorker", end_worker), ("forget", forget), ("runText", run_text),
];

macro_rules! host {
    ($name:ident, $cx:ident, $c:ident, $body:expr) => {
        fn $name(vm: &mut Vm, $c: &Call) -> Res {
            let $cx = &mut Cx::new(vm);
            let out = $body;
            out
        }
    };
}
fn text(cx: &mut Cx, c: &Call, n: usize) -> Res<String> {
    let v = c.arg(cx.vm, n);
    cx.text(v)
}
fn maybe(cx: &mut Cx, c: &Call, n: usize) -> Res<Option<String>> {
    let v = c.arg(cx.vm, n);
    if v.is_nullish() { Ok(None) } else { cx.text(v).map(Some) }
}
/// The bytes of a buffer, or of a view of one.
fn data(cx: &mut Cx, v: Value) -> Vec<u8> {
    cx.vm.bytes_of(v).unwrap_or_default()
}
fn node(cx: &mut Cx, c: &Call, n: usize) -> Res<NodeId> {
    let v = c.arg(cx.vm, n);
    match cx.node_of(v) {
        Some(n) => Ok(n),
        None => cx.type_error("the argument is no node"),
    }
}

host!(trace, cx, c, {
    let (name, message) = (text(cx, c, 1)?, text(cx, c, 2)?);
    if let Some(o) = c.arg(cx.vm, 0).obj() {
        cx.vm.add_trace(o, &name, &message);
    }
    Ok(Value::Undefined)
});
host!(store, cx, c, {
    let name = text(cx, c, 0)?;
    let v = c.arg(cx.vm, 1);
    let w = cx.w.clone();
    w.scripts.borrow_mut().store(cx.vm, &name, v);
    Ok(Value::Undefined)
});
host!(say, cx, c, {
    let t = text(cx, c, 0)?;
    cx.w.say(t);
    Ok(Value::Undefined)
});
/// What a request of the prelude is: `method, url, headers, body, mode, credentials, redirect, referrer, policy`.
fn load_of(cx: &mut Cx, c: &Call) -> Res<Load> {
    let (method, url) = (text(cx, c, 0)?, text(cx, c, 1)?);
    let list = { let v = c.arg(cx.vm, 2); cx.vm.list_of(v)? };
    let mut headers = vec![];
    for two in list.chunks(2) {
        if let [k, v] = two {
            headers.push((cx.text(*k)?, cx.text(*v)?));
        }
    }
    let body = c.arg(cx.vm, 3);
    let body = if body.is_nullish() { None } else { Some(data(cx, body)) };
    let (mode, credentials, redirect, referrer, policy) = (text(cx, c, 4)?, text(cx, c, 5)?, text(cx, c, 6)?, text(cx, c, 7)?, text(cx, c, 8)?);
    let policy = if policy.is_empty() { cx.w.referrer_policy() } else { policy };
    Ok(Load { id: 0, url, what: LoadKind::Fetch, method, headers, body, mode, credentials, redirect, referrer, policy })
}
host!(load, cx, c, {
    let load = load_of(cx, c)?;
    let f = c.arg(cx.vm, 9);
    Ok(cx.load(load, f).into())
});
// The last one is how many milliseconds to wait.
host!(load_now, cx, c, {
    let load = load_of(cx, c)?;
    let v = c.arg(cx.vm, 9);
    let wait = cx.number(v)?;
    let all = cx.load_now(&load, std::time::Duration::from_secs_f64(wait.clamp(1.0, 60_000.0) / 1000.0));
    Ok(cx.vm.new_array(all).into())
});
host!(looks, cx, _c, {
    cx.w.looks.set(true);
    Ok(Value::Undefined)
});
host!(stop, cx, c, {
    let v = c.arg(cx.vm, 0);
    let id = cx.whole::<u32>(v)?;
    cx.stop_load(id);
    Ok(Value::Undefined)
});
host!(random, cx, c, {
    let v = c.arg(cx.vm, 0);
    let n = cx.whole::<u32>(v)?.min(65536);
    Ok(cx.vm.new_array_buffer(super::window::random_bytes(n as usize)).into())
});
host!(now, cx, _c, Ok(cx.w.now().into()));
// `$.define(name, local, constructor, callbacks, names of attributes)`.
host!(define, cx, c, {
    let (name, local) = (text(cx, c, 0)?, text(cx, c, 1)?);
    let make = c.arg(cx.vm, 2);
    let calls = { let v = c.arg(cx.vm, 3); cx.vm.list_of(v)? };
    let names = { let v = c.arg(cx.vm, 4); cx.vm.list_of(v)? };
    let names = names.into_iter().map(|v| cx.text(v)).collect::<Res<Vec<_>>>()?;
    cx.define_element(&name, &local, make, &calls, names);
    Ok(Value::Undefined)
});
host!(encode, cx, c, {
    let t = text(cx, c, 0)?;
    Ok(cx.vm.new_array_buffer(t.into_bytes()).into())
});
// `$.encoding(label)`: its name, or null.
host!(encoding, cx, c, {
    let t = text(cx, c, 0)?;
    Encoding::name(&t).map(str::to_ascii_lowercase).give(cx)
});
// `$.decode(bytes, label)`: the text of all of them, in which what is no letter is U+FFFD.
host!(decode, cx, c, {
    let v = c.arg(cx.vm, 0);
    let b = data(cx, v);
    let label = text(cx, c, 1)?;
    let t = match Encoding::of(&label) {
        None | Some(Encoding::Utf8) => String::from_utf8_lossy(&b).into_owned(),
        Some(e) => Decoder::new(e).decode(&b, true),
    };
    Ok(cx.vm.text(t))
});
// As `decode`, for what came over the net: a mark at the beginning says more than the label.
host!(decode_body, cx, c, {
    let v = c.arg(cx.vm, 0);
    let b = data(cx, v);
    let label = maybe(cx, c, 1)?;
    Ok(cx.vm.text(breener_html::encoding::decode(&b, label.as_deref().or(Some("utf-8")))))
});
host!(base64, cx, c, {
    let v = c.arg(cx.vm, 0);
    let b = data(cx, v);
    Ok(cx.vm.text(crate::hash::base64(&b)))
});
host!(unbase64, cx, c, {
    let t = text(cx, c, 0)?;
    Ok(crate::hash::unbase64(&t).map_or(Value::Null, |b| cx.vm.new_array_buffer(b).into()))
});
// The bytes of a buffer or of a view, as a buffer of their own.
host!(bytes, cx, c, {
    let v = c.arg(cx.vm, 0);
    Ok(cx.vm.bytes_of(v).map_or(Value::Null, |b| cx.vm.new_array_buffer(b).into()))
});
fn parts(cx: &mut Cx, u: &Record) -> Res {
    let list: Vec<Option<String>> = vec![
        Some(u.to_string()), Some(format!("{}:", u.scheme)), Some(u.username.clone()), Some(u.password.clone()), Some(u.host_text()), Some(u.host.clone().unwrap_or_default()),
        Some(u.port.map_or(String::new(), |p| p.to_string())), Some(u.path_text()), u.query.clone(), u.fragment.clone(), Some(u.origin()),
    ];
    let mut out = vec![];
    for t in list {
        out.push(t.give(cx)?);
    }
    Ok(cx.vm.new_array(out).into())
}
// `$.url(text, base)`: the whole, the protocol, the user, the password, the host, the name of the host, the port,
// the path, the query, the fragment, and the origin. Null if it is no address.
host!(url, cx, c, {
    let t = text(cx, c, 0)?;
    let base = match maybe(cx, c, 1)? {
        None => None,
        Some(b) => match Record::parse(&b, None) { Some(b) => Some(b), None => return Ok(Value::Null) },
    };
    match Record::parse(&t, base.as_ref()) {
        Some(u) => parts(cx, &u),
        None => Ok(Value::Null),
    }
});
host!(set_url, cx, c, {
    let (t, name, v) = (text(cx, c, 0)?, text(cx, c, 1)?, text(cx, c, 2)?);
    let Some(mut u) = Record::parse(&t, None) else { return Ok(Value::Null) };
    u.set(&name, &v);
    parts(cx, &u)
});
host!(media, cx, c, {
    let t = text(cx, c, 0)?;
    Ok(cx.w.show().is_some_and(|s| s.media(&t)).into())
});
// Let an event happen that Breener itself makes.
host!(fire, cx, c, {
    let (t, e) = (c.arg(cx.vm, 0), c.arg(cx.vm, 1));
    let (Some(t), Some(o)) = (cx.target_of(t), e.obj()) else { return Ok(Value::Undefined) };
    let id = cx.event_id(o).unwrap_or(0);
    if let Some(e) = cx.w.events.borrow_mut().get_mut(id) {
        e.mark.trusted = true;
    }
    Ok(cx.dispatch(o, t, false).into())
});
host!(is_heard, cx, c, {
    let t = c.arg(cx.vm, 0);
    let kind = text(cx, c, 1)?;
    Ok(cx.target_of(t).is_some_and(|t| cx.is_heard(&kind, t)).into())
});
host!(task, cx, c, {
    let f = c.arg(cx.vm, 0);
    cx.add_task(f);
    Ok(Value::Undefined)
});
host!(describe, cx, c, {
    let v = c.arg(cx.vm, 0);
    let t = cx.vm.describe(v);
    Ok(cx.vm.text(t))
});
host!(time_zone, cx, _c, Ok(cx.vm.text(crate::clock::name())));
host!(digest, cx, c, {
    let name = text(cx, c, 0)?;
    let v = c.arg(cx.vm, 1);
    let b = data(cx, v);
    let out = match &*name.to_ascii_uppercase() {
        "SHA-1" => crate::hash::sha1(&b),
        "SHA-256" => crate::hash::sha256(&b).to_vec(),
        "SHA-384" => crate::hash::sha384(&b),
        "SHA-512" => crate::hash::sha512(&b),
        _ => return Ok(Value::Null),
    };
    Ok(cx.vm.new_array_buffer(out).into())
});
// Whether the policy of the page refuses a connection.
host!(refuses, cx, c, {
    let t = text(cx, c, 0)?;
    let Some(u) = breener_url::Url::parse(&t) else { return Ok(true.into()) };
    let what = maybe(cx, c, 1)?;
    let s = cx.w.scripts.borrow();
    let allows = match what.as_deref() {
        Some("worker") => s.policy.allows_worker(&u),
        Some("script") => s.policy.allows_script(&u, None, false),
        _ => s.policy.allows_connection(&u),
    };
    Ok((!allows).into())
});
// Workers.
host!(worker_name, cx, _c, {
    let name = cx.w.role.borrow().as_ref().map(|r| r.name.clone());
    Ok(name.map_or(Value::Null, |n| cx.vm.text(n)))
});
host!(worker_url, cx, _c, {
    let url = cx.w.url().to_string();
    Ok(cx.vm.text(url))
});
host!(worker_module, cx, _c, Ok(cx.w.role.borrow().as_ref().is_some_and(|r| r.module).into()));
host!(start_worker, cx, c, {
    let (url, text, name) = (text(cx, c, 0)?, text(cx, c, 1)?, text(cx, c, 2)?);
    let module = matches!(c.arg(cx.vm, 3), Value::Bool(true));
    Ok(f64::from(cx.w.start_worker(url, text, name, module)).into())
});
host!(send, cx, c, {
    let to = c.arg(cx.vm, 0);
    let to = cx.whole::<u32>(to)?;
    let t = text(cx, c, 1)?;
    let list = { let v = c.arg(cx.vm, 2); cx.vm.list_of(v)? };
    let buffers = list.into_iter().map(|b| data(cx, b)).collect();
    cx.w.errands.borrow_mut().push(Errand::Send { to, text: t, buffers });
    Ok(Value::Undefined)
});
host!(end_worker, cx, c, {
    let id = c.arg(cx.vm, 0);
    let id = cx.whole::<u32>(id)?;
    cx.w.errands.borrow_mut().push(Errand::End(id));
    Ok(Value::Undefined)
});
host!(forget, cx, c, {
    let name = text(cx, c, 0)?;
    let global = cx.vm.global();
    cx.vm.forget(global, &name);
    Ok(Value::Undefined)
});
host!(run_text, cx, c, {
    let (name, t) = (text(cx, c, 0)?, text(cx, c, 1)?);
    cx.vm.run_text_inside(&name, &t)
});
// The offset of a named zone at a time, in milliseconds, and its short name. Null for a zone that nobody knows.
host!(zone, cx, c, {
    let name = text(cx, c, 0)?;
    let v = c.arg(cx.vm, 1);
    let at = cx.number(v)?;
    let Some((by, name)) = crate::clock::named(&name, at) else { return Ok(Value::Null) };
    let name = cx.vm.text(name);
    Ok(cx.vm.new_array(vec![number(by), name]).into())
});
// The page is not complete while something is held.
host!(hold, cx, c, {
    let v = c.arg(cx.vm, 0);
    let by = cx.whole::<i32>(v)?;
    let mut s = cx.w.scripts.borrow_mut();
    s.holding = s.holding.saturating_add_signed(by);
    Ok(Value::Undefined)
});
// A number that says whether the text of such a sheet is still the one that it was.
host!(sheet_mark, cx, c, {
    let n = node(cx, c, 0)?;
    let own = cx.w.sheets.borrow().get(&n).map(|t| std::rc::Rc::as_ptr(t).cast::<u8>() as usize as f64);
    own.or_else(|| cx.w.show().and_then(|s| s.sheet_mark(n))).give(cx)
});
// The text of a sheet that an element brings, as scripts left it.
host!(sheet, cx, c, {
    let n = node(cx, c, 0)?;
    let v = c.arg(cx.vm, 1);
    if v.is_undefined() {
        let known = cx.w.sheets.borrow().get(&n).cloned();
        if let Some(t) = known {
            return Ok(cx.vm.text(&*t));
        }
        return cx.w.show().and_then(|s| s.sheet(n)).give(cx);
    }
    let t = cx.text(v)?;
    cx.w.sheets.borrow_mut().insert(n, t.as_str().into());
    cx.w.doc.borrow_mut().note(breener_dom::Change::Sheets(n));
    Ok(Value::Undefined)
});
// Sheets that a document or a shadow tree took over: the node, and their texts.
host!(use_sheets, cx, c, {
    let n = node(cx, c, 0)?;
    let all = { let v = c.arg(cx.vm, 1); cx.vm.list_of(v)? };
    let all = all.into_iter().map(|v| cx.text(v)).collect::<Res<Vec<_>>>()?;
    {
        let mut list = cx.w.adopted.borrow_mut();
        list.retain(|a| a.0 != n);
        list.extend(all.into_iter().map(|t| (n, t.as_str().into())));
    }
    cx.w.doc.borrow_mut().note(breener_dom::Change::Sheets(n));
    Ok(Value::Undefined)
});
// The declarations of a rule as an object that scripts change: `$.styleOf(text, function)`.
host!(style_of, cx, c, {
    let t = text(cx, c, 0)?;
    let f = c.arg(cx.vm, 1);
    let id = cx.w.styled.borrow_mut().add(super::style::Styled::Rule(super::style::Declared::read(&t)));
    let proto = cx.proto(crate::glue::i::CSS_STYLE_DECLARATION);
    let o = cx.vm.new_outside(class::STYLE, id, proto);
    cx.vm.hold_in(o, crate::bind::slot::INIT, f);
    Ok(o.into())
});
host!(set_style_text, cx, c, {
    let v = c.arg(cx.vm, 0);
    let t = text(cx, c, 1)?;
    if let Some((class::STYLE, id)) = cx.vm.name_of(v) {
        if let Some(s) = cx.w.styled.borrow_mut().get_mut(id) {
            *s = super::style::Styled::Rule(super::style::Declared::read(&t));
        }
    }
    Ok(Value::Undefined)
});
// What a form sends, as names and values one after the other.
host!(entries, cx, c, {
    let n = node(cx, c, 0)?;
    let v = c.arg(cx.vm, 1);
    let button = cx.node_of(v);
    let all = crate::forms::entries(cx, n, button);
    let mut out = vec![];
    for (k, v) in all {
        out.push(cx.vm.text(k));
        out.push(cx.vm.text(v));
    }
    Ok(cx.vm.new_array(out).into())
});
host!(is_busy, cx, _c, Ok((cx.w.ready.get() < 2).into()));
host!(set_state, cx, c, {
    let n = node(cx, c, 0)?;
    let v = c.arg(cx.vm, 1);
    let t = cx.text(v)?;
    crate::forms::set_value(cx, n, &t);
    Ok(Value::Undefined)
});
// What is wrong with a field, as the names of ValidityState.
host!(wrong, cx, c, {
    let n = node(cx, c, 0)?;
    let all = crate::forms::wrong(&cx.w.doc.borrow(), n);
    let all = all.into_iter().map(|t| cx.vm.name(t)).collect();
    Ok(cx.vm.new_array(all).into())
});
host!(start_of, cx, _c, {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0) - cx.w.now();
    Ok(number((at * 10.0).round() / 10.0))
});
host!(is_node, cx, c, {
    let v = c.arg(cx.vm, 0);
    Ok(cx.node_of(v).is_some().into())
});
host!(copy_node, cx, c, {
    let n = node(cx, c, 0)?;
    let owner = cx.doc().root();
    let new = cx.copy_node(n, true, owner);
    Ok(cx.wrap(new))
});
// `$.handler(target, kind)` and `$.setHandler(target, kind, function)`: what `onload` and the like are.
host!(handler, cx, c, {
    let v = c.arg(cx.vm, 0);
    let kind = text(cx, c, 1)?;
    match cx.target_of(v) { Some(t) => cx.handler(t, &kind), None => Ok(Value::Null) }
});
host!(set_handler, cx, c, {
    let (v, f) = (c.arg(cx.vm, 0), c.arg(cx.vm, 2));
    let kind = text(cx, c, 1)?;
    match cx.target_of(v) { Some(t) => cx.set_handler(t, &kind, f), None => Ok(Value::Undefined) }
});
// `$.go(url, replace)`: whether it is an address at all.
host!(go, cx, c, {
    let t = text(cx, c, 0)?;
    let v = c.arg(cx.vm, 1);
    let replace = cx.vm.truthy(v);
    let (base, here) = (cx.w.base.borrow().clone(), cx.w.url());
    let Some(u) = base.join(&t) else { return Ok(false.into()) };
    if u.fragment.is_some() && u.bare() == here.bare() && u != here {
        cx.to_fragment(u.clone(), replace);
    }
    cx.navigate(&u.to_string(), replace);
    Ok(true.into())
});
host!(read_document, cx, c, {
    let (t, kind) = (text(cx, c, 0)?, text(cx, c, 1)?);
    let n = cx.read_document(&t, &kind);
    if let Some(u) = maybe(cx, c, 2)?.and_then(|u| breener_url::Url::parse(&u)) {
        if let Some(i) = cx.w.infos.borrow_mut().get_mut(&n) {
            i.url = u;
        }
    }
    Ok(cx.wrap(n))
});
// A node as XML.
host!(write, cx, c, {
    let n = node(cx, c, 0)?;
    let t = crate::markup::outer_xml(&cx.doc(), n);
    Ok(cx.vm.text(t))
});
// `$.box(node)`: the left edge, the top, the width, and the height of the border's edge in the window, the widths
// of the border and the padding (top, right, bottom, left), and whether it stands in a line. Null without a box.
host!(box_of, cx, c, {
    let n = node(cx, c, 0)?;
    let Some(show) = cx.w.show() else { return Ok(Value::Null) };
    let Some(s) = show.sizes(n) else { return Ok(Value::Null) };
    let (x, y) = if s.fixed { (0.0, 0.0) } else { show.scroll() };
    let mut all = vec![s.at[0] - x, s.at[1] - y, s.at[2], s.at[3]];
    all.extend(s.border);
    all.extend(s.padding);
    all.push(f32::from(u8::from(s.is_inline)));
    let all = all.into_iter().map(|v| number(v.into())).collect();
    Ok(cx.vm.new_array(all).into())
});
// Each byte as the letter with its number.
host!(latin, cx, c, {
    let v = c.arg(cx.vm, 0);
    let t: String = data(cx, v).into_iter().map(char::from).collect();
    Ok(cx.vm.text(t))
});
// The element that ElementInternals belong to.
host!(internals_of, cx, c, {
    let v = c.arg(cx.vm, 0);
    match cx.vm.name_of(v) {
        Some((class::INTERNALS, id)) => Ok(cx.wrap(NodeId::from_number(id))),
        _ => cx.type_error("Illegal invocation"),
    }
});
host!(upgrade, cx, c, {
    let n = node(cx, c, 0)?;
    cx.upgrade_below(n);
    Ok(Value::Undefined)
});
host!(supports, cx, c, {
    let t = text(cx, c, 0)?;
    Ok(breener_css::sheet::knows(&t).into())
});
// Whether somebody wants to hear of nodes before they are taken out.
host!(iterators, cx, c, {
    let v = c.arg(cx.vm, 0);
    let on = cx.vm.truthy(v);
    cx.w.iterators.set(on);
    Ok(Value::Undefined)
});
host!(user_agent, cx, _c, Ok(cx.vm.text("Mozilla/5.0")));
host!(fix_base, cx, _c, {
    cx.find_base();
    Ok(Value::Undefined)
});
host!(is_page, cx, c, {
    let n = node(cx, c, 0)?;
    Ok((n == cx.doc().root()).into())
});
host!(is_dark, cx, _c, Ok(cx.w.show().is_some_and(|s| s.is_dark()).into()));
// `$.color(text)`: four bytes, or null for what is no color.
host!(color, cx, c, {
    let t = breener_css::syntax::tokens(&text(cx, c, 0)?);
    let found = breener_css::values::color(breener_css::syntax::trim(&t), &breener_css::values::Context::default());
    Ok(match found {
        Some(breener_css::Color::Is(own)) => own.0.iter().fold(vec![], |mut v: Vec<Value>, n| { v.push(number(f64::from(*n))); v }),
        Some(breener_css::Color::Current) => [0, 0, 0, 255].map(|n| number(f64::from(n))).to_vec(),
        None => return Ok(Value::Null),
    }).map(|v| cx.vm.new_array(v).into())
});
// `$.canvas(element, order, numbers, text, bytes, another canvas)`: null, or a buffer with what was asked for.
host!(canvas, cx, c, {
    let n = node(cx, c, 0)?;
    let (name, said) = (text(cx, c, 1)?, maybe(cx, c, 3)?.unwrap_or_default());
    let (numbers, bytes, from) = (c.arg(cx.vm, 2), c.arg(cx.vm, 4), c.arg(cx.vm, 5));
    let numbers: Vec<f64> = cx.vm.bytes_of(numbers).unwrap_or_default().chunks_exact(8).map(|b| f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])).collect();
    let bytes = cx.vm.bytes_of(bytes).unwrap_or_default();
    let from = cx.node_of(from);
    let out = cx.w.show().and_then(|s| s.canvas(n, &crate::show::Order { name: &name, numbers: &numbers, text: &said, bytes: &bytes, from }));
    Ok(out.map_or(Value::Null, |b| cx.vm.new_array_buffer(b).into()))
});
host!(page_size, cx, _c, {
    let (w, h) = cx.w.show().map_or((0.0, 0.0), |s| { let w = s.window(); (w.0, w.1) });
    let _ = Target::Window;
    Ok(cx.vm.new_array(vec![number(w.into()), number(h.into())]).into())
});
