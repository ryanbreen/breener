(function ($) {
  'use strict';
  // Frames (HTML, sections 4.8.5 and 7.3). The document of a frame of the page's own origin is read and is there for
  // scripts. It is not shown yet, and its own scripts do not run. A frame of another origin is not fetched at all,
  // and its window tells nothing but that it is there.
  const { global, need, add, DOMException } = $;
  const { defineProperty, getOwnPropertyDescriptor } = Object;
  const fail = (name, text) => { throw new DOMException(text, name); };
  const document = global.document;
  const states = new WeakMap(), views = new WeakMap();

  // What every window has. Names that the page's scripts made are not among them.
  const names = new Set();
  for (let o = global; o && o !== Object.prototype; o = Object.getPrototypeOf(o)) for (const key of Reflect.ownKeys(o)) names.add(key);
  const OPEN = new Set(['window', 'self', 'frames', 'parent', 'top', 'opener', 'closed', 'length', 'postMessage', 'focus', 'blur', 'close', 'location', 'then', Symbol.toStringTag, Symbol.hasInstance, Symbol.isConcatSpreadable]);

  const locationOf = st => {
    const now = () => $.url(st.url);
    const go = (to, replace) => { void replace; const u = $.url(`${to}`, document.baseURI); if (!u) fail('SyntaxError', `${to} is no address`); load(st, u[0]); };
    const own = {
      set href(v) { go(v); },
      get href() { return near(st), now()[0]; },
      get origin() { return near(st), st.url.startsWith('about:') ? global.origin : now()[10]; },
      get protocol() { return near(st), now()[1]; },
      get host() { return near(st), now()[4]; },
      get hostname() { return near(st), now()[5]; },
      get port() { return near(st), now()[6]; },
      get pathname() { return near(st), now()[7]; },
      get search() { near(st); const q = now()[8]; return q ? '?' + q : ''; },
      get hash() { near(st); const f = now()[9]; return f ? '#' + f : ''; },
      assign(v) { near(st); go(v); },
      replace(v) { go(v); },
      reload() { near(st); load(st, st.url); },
      toString() { return near(st), st.url; },
    };
    return Object.setPrototypeOf(own, global.Location.prototype);
  };
  const near = st => { if (st.far) fail('SecurityError', 'the frame is of another origin'); };

  const windowOf = st => {
    const own = Object.create(null), bound = new Map();
    const fixed = {
      window: () => me, self: () => me, frames: () => me, parent: () => global, top: () => global, opener: () => null, closed: () => !st.node.isConnected, length: () => st.far ? 0 : st.doc.querySelectorAll('iframe').length,
      location: () => st.location, document: () => st.doc, frameElement: () => st.node, name: () => st.node.getAttribute('name') ?? '',
      postMessage: () => post, focus: () => none, blur: () => none, close: () => none, origin: () => global.origin,
    };
    const none = () => {}, post = function postMessage() { need(arguments, 1, 'postMessage'); };
    const target = Object.create(global.Window.prototype);
    const me = new Proxy(target, {
      get(o, key) {
        if (st.far && !OPEN.has(key)) near(st);
        if (key === 'then' && !(key in own)) return undefined;
        if (Object.hasOwn(fixed, key)) return fixed[key]();
        if (key in own) return own[key];
        if (!names.has(key)) return undefined;
        const v = global[key];
        if (typeof v !== 'function' || 'prototype' in v) return v;
        if (!bound.has(key)) bound.set(key, v.bind(undefined));
        return bound.get(key);
      },
      set(o, key, v) {
        if (key === 'location') { st.location.href = v; return true; }
        near(st);
        if (!Object.hasOwn(fixed, key) || key === 'name') own[key] = v;
        return true;
      },
      has(o, key) { if (st.far && !OPEN.has(key)) near(st); return key in own || names.has(key) || Object.hasOwn(fixed, key); },
      deleteProperty(o, key) { near(st); delete own[key]; return true; },
      defineProperty(o, key, p) { near(st); return Reflect.defineProperty(own, key, { ...p, configurable: true }) && (!('configurable' in p) || p.configurable || fail('NotSupportedError', 'a property of a frame stays changeable')); },
      getOwnPropertyDescriptor(o, key) { near(st); const p = getOwnPropertyDescriptor(own, key); return p && { ...p, configurable: true }; },
      ownKeys() { near(st); return Reflect.ownKeys(own); },
      getPrototypeOf() { return st.far ? null : global.Window.prototype; },
      setPrototypeOf() { return false; },
      preventExtensions() { return false; },
    });
    return me;
  };

  const show = (st, doc, url) => { st.doc = doc; st.url = url; st.written = ''; views.set(doc, st); };
  const blank = () => $.readDocument('', 'text/html', 'about:blank');
  const done = st => { if (st.node.isConnected) $.tell(st.node, 'load'); };
  // Go to an address. LATER says that the event comes as a task of its own.
  const load = (st, url, later = true) => {
    const turn = ++st.turn;
    const end = () => { if (later) $.task(() => { if (turn === st.turn) done(st); }); else done(st); };
    st.stop?.();
    st.stop = null;
    if (/^about:blank/i.test(url)) { st.far = false; show(st, blank(), url); return end(); }
    if (/^javascript:/i.test(url)) return end();
    const u = $.url(url);
    if (u?.[10] !== global.origin || global.origin === 'null') {
      st.far = true;
      st.url = url;
      later = true;
      return end();
    }
    $.hold(1);
    let held = true;
    const free = () => { if (held) { held = false; $.hold(-1); } };
    const id = $.load('GET', u[0], [], null, 'same-origin', 'same-origin', 'follow', '', '', (error, status, text, heads, bytes, at) => {
      if (turn !== st.turn) return free();
      st.stop = null;
      at ||= url;
      if (error || $.url(at)?.[10] !== global.origin) { st.far = true; st.url = at; done(st); return free(); }
      const type = (heads.find(h => h[0].toLowerCase() === 'content-type')?.[1] ?? 'text/html').toLowerCase(), kind = type.split(';')[0].trim();
      const words = () => $.decodeBody(bytes, /charset\s*=\s*["']?([^;"'\s]+)/.exec(type)?.[1] ?? null);
      const hash = url.includes('#') && !at.includes('#') ? url.slice(url.indexOf('#')) : '';
      let doc;
      if (kind === 'text/html' || /[/+]xml$/.test(kind)) doc = $.readDocument(words(), ['text/html', 'image/svg+xml', 'application/xhtml+xml', 'text/xml'].includes(kind) ? kind : 'application/xml', at + hash);
      else {
        doc = $.readDocument('', 'text/html', at + hash);
        if (/^text\/|json$|javascript$/.test(kind)) { const pre = doc.createElement('pre'); pre.textContent = words(); doc.body.append(pre); }
      }
      st.far = false;
      show(st, doc, at + hash);
      done(st);
      free();
    });
    st.stop = () => { $.stop(id); free(); };
  };
  const start = (st, later) => {
    const n = st.node, text = n.getAttribute('srcdoc');
    if (n.localName === 'iframe' && text !== null) {
      const turn = ++st.turn;
      return $.task(() => { if (turn !== st.turn) return; st.far = false; show(st, $.readDocument(text, 'text/html', 'about:srcdoc'), 'about:srcdoc'); done(st); });
    }
    const src = n.getAttribute(n.localName === 'object' ? 'data' : 'src');
    if (n.localName === 'object' && !src) return;
    load(st, src ? $.url(src.trim(), document.baseURI)?.[0] ?? 'about:blank' : 'about:blank', later);
  };
  const stateOf = (n, later = true) => {
    if (!n.isConnected || n.ownerDocument !== document) return null;
    let st = states.get(n);
    if (!st) {
      st = { node: n, doc: null, url: 'about:blank', far: false, turn: 0, stop: null, written: '', window: null, location: null };
      states.set(n, st);
      show(st, blank(), 'about:blank');
      st.location = locationOf(st);
      st.window = windowOf(st);
      start(st, later);
    }
    return st;
  };
  // What the host calls: for a frame that came into the page, left it, or got another address, and for all of them
  // once the page is read.
  $.store('frame', (n, what) => {
    if (what === 'in') { states.delete(n); stateOf(n, false); }
    else if (what === 'out') { const st = states.get(n); if (st) { st.turn++; st.stop?.(); states.delete(n); } }
    else if (states.has(n)) start(states.get(n), true);
    else stateOf(n);
  });
  $.store('frames', () => { for (const n of document.querySelectorAll('iframe, frame, object[data]')) stateOf(n); });
  $.store('frameAt', n => stateOf(document.querySelectorAll('iframe, frame')[n] ?? document)?.window);

  const inner = {
    get contentDocument() { const st = stateOf(this); return !st || st.far ? null : st.doc; },
    get contentWindow() { return stateOf(this)?.window ?? null; },
    getSVGDocument() { const st = stateOf(this); return !st || st.far ? null : st.doc; },
  };
  for (const name of ['HTMLIFrameElement', 'HTMLFrameElement', 'HTMLObjectElement']) add(name, inner);
  const plain = name => getOwnPropertyDescriptor(global.Document.prototype, name);
  const view = plain('defaultView').get;
  const old = { open: plain('open').value, close: plain('close').value, write: plain('write').value, writeln: plain('writeln').value };
  const again = (doc, st) => { doc.replaceChildren(); doc.append(...$.readDocument(st.written, 'text/html', st.url).childNodes); };
  const put = (doc, st, text) => { if (!st.opened) { st.opened = true; st.written = ''; } st.written += text; again(doc, st); };
  add('Document', {
    get defaultView() { const st = views.get(this); return st && st.doc === this ? st.window : view.call(this); },
    open(...all) { const st = views.get(this); if (!st) return old.open.apply(this, all); st.opened = true; st.written = ''; this.replaceChildren(); return this; },
    close() { const st = views.get(this); if (!st) return old.close.call(this); if (st.opened) { st.opened = false; if (!this.documentElement) again(this, st); $.task(() => done(st)); } },
    write(...all) { const st = views.get(this); if (!st) return old.write.apply(this, all); put(this, st, all.join('')); },
    writeln(...all) { const st = views.get(this); if (!st) return old.writeln.apply(this, all); put(this, st, all.join('') + '\n'); },
  });
  void defineProperty;
})
