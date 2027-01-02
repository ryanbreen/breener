(function ($) {
  'use strict';
  // What belongs to the document and the window, and is short enough to be written in JavaScript.
  const { global, KEY, need, scalar, face, add, DOMException, reTarget, handlers } = $;
  const { defineProperty, getOwnPropertyDescriptor } = Object;
  const Target = global.EventTarget, document = global.document;
  const fail = (name, text) => { throw new DOMException(text, name); };
  const hidden = (o, key, value) => defineProperty(o, key, { value, writable: true, configurable: true });
  const visible = (key, value) => defineProperty(global, key, { value, writable: true, enumerable: true, configurable: true });
  const reading = (key, get) => defineProperty(global, key, {
    get, set(v) { visible(key, v); }, enumerable: true, configurable: true,
  });
  const nothing = () => {}, frame = global.requestAnimationFrame, later = global.setTimeout;
  const soon = () => frame(nothing);

  // Performance (High Resolution Time; User Timing; Performance Timeline).
  const origin = $.startOf(), marks = [], watchers = new Set();
  class PerformanceEntry {
    #name; #type; #start; #duration;
    constructor(key, name, type, start, duration) { $.illegal(key); this.#name = name; this.#type = type; this.#start = start; this.#duration = duration; }
    get name() { return this.#name; }
    get entryType() { return this.#type; }
    get startTime() { return this.#start; }
    get duration() { return this.#duration; }
    toJSON() {
      const out = {};
      for (const key of ['name', 'entryType', 'startTime', 'duration']) out[key] = this[key];
      if ('detail' in this) out.detail = this.detail;
      return out;
    }
  }
  face(PerformanceEntry);
  class PerformanceMark extends PerformanceEntry {
    #detail;
    constructor(name, init = {}) {
      const at = init?.startTime;
      if (at < 0) throw new TypeError('a mark before the beginning');
      super(KEY, `${name}`, 'mark', at === undefined ? $.now() : +at, 0);
      this.#detail = init?.detail == null ? null : copy(init.detail);
    }
    get detail() { return this.#detail; }
  }
  face(PerformanceMark);
  class PerformanceMeasure extends PerformanceEntry {
    #detail;
    constructor(key, name, from, to, detail) { super(key, name, 'measure', from, to - from); this.#detail = detail == null ? null : copy(detail); }
    get detail() { return this.#detail; }
  }
  face(PerformanceMeasure);
  const enter = e => {
    marks.push(e);
    for (const w of watchers) w.put(e);
    return e;
  };
  const when = (name, usual) => {
    if (name === undefined) return usual;
    if (typeof name === 'number') return name < 0 ? (() => { throw new TypeError('a time before the beginning'); })() : name;
    for (let n = marks.length; n--;) if (marks[n].entryType === 'mark' && marks[n].name === `${name}`) return marks[n].startTime;
    return name in timing ? timing[name] - origin : fail('SyntaxError', `there is no mark ${name}`);
  };
  const timing = { navigationStart: origin };
  for (const key of ['unloadEventStart', 'unloadEventEnd', 'redirectStart', 'redirectEnd', 'secureConnectionStart']) timing[key] = 0;
  for (const key of ['fetchStart', 'domainLookupStart', 'domainLookupEnd', 'connectStart', 'connectEnd', 'requestStart', 'responseStart', 'responseEnd', 'domLoading']) timing[key] = origin;
  for (const key of ['domInteractive', 'domContentLoadedEventStart', 'domContentLoadedEventEnd', 'domComplete', 'loadEventStart', 'loadEventEnd']) timing[key] = 0;
  const reached = (...names) => () => { for (const name of names) timing[name] = Math.round(origin + $.now()); };
  document.addEventListener('DOMContentLoaded', reached('domInteractive', 'domContentLoadedEventStart', 'domContentLoadedEventEnd'), { once: true });
  global.addEventListener('load', reached('domComplete', 'loadEventStart', 'loadEventEnd'), { once: true });
  const sorted = list => list.sort((a, b) => a.startTime - b.startTime);
  class Performance extends Target {
    constructor(key) { $.illegal(key); super(); }
    now() { return $.now(); }
    get timeOrigin() { return origin; }
    get timing() { return timing; }
    get navigation() { return { type: 0, redirectCount: 0 }; }
    toJSON() { return { timeOrigin: origin, timing, navigation: this.navigation }; }
    mark(name, init) { need(arguments, 1, 'mark'); return enter(new PerformanceMark(name, init)); }
    measure(name, from, to) {
      need(arguments, 1, 'measure');
      let detail = null;
      if (from !== null && typeof from === 'object') {
        const { start, end, duration } = from;
        detail = from.detail;
        if (start === undefined && end === undefined && duration === undefined && detail === undefined) from = undefined;
        else {
          if (to !== undefined || start === undefined && end === undefined || start !== undefined && end !== undefined && duration !== undefined) throw new TypeError('a measure needs a beginning or an end');
          to = end !== undefined ? when(end) : duration !== undefined ? when(start, 0) + duration : undefined;
          from = start !== undefined ? when(start) : duration !== undefined ? to - duration : undefined;
        }
      }
      const last = when(to, $.now());
      return enter(new PerformanceMeasure(KEY, `${name}`, when(from, 0), last, detail));
    }
    clearMarks(name) { clear('mark', name); }
    clearMeasures(name) { clear('measure', name); }
    clearResourceTimings() {}
    setResourceTimingBufferSize() {}
    getEntries() { return sorted([...marks]); }
    getEntriesByType(type) { return sorted(marks.filter(e => e.entryType === `${type}`)); }
    getEntriesByName(name, type) { return sorted(marks.filter(e => e.name === `${name}` && (type === undefined || e.entryType === `${type}`))); }
  }
  const clear = (type, name) => {
    for (let n = marks.length; n--;) if (marks[n].entryType === type && (name === undefined || marks[n].name === `${name}`)) marks.splice(n, 1);
  };
  face(Performance);
  visible('performance', new Performance(KEY));
  class PerformanceObserverEntryList {
    #all;
    constructor(key, all) { $.illegal(key); this.#all = sorted(all); }
    getEntries() { return [...this.#all]; }
    getEntriesByType(type) { return this.#all.filter(e => e.entryType === `${type}`); }
    getEntriesByName(name, type) { return this.#all.filter(e => e.name === `${name}` && (type === undefined || e.entryType === `${type}`)); }
  }
  face(PerformanceObserverEntryList);
  class PerformanceObserver {
    #f; #types = new Set(); #all = []; #waits = false; #own;
    constructor(f) {
      if (typeof f !== 'function') throw new TypeError('this is no function');
      this.#f = f;
      this.#own = {
        put: e => {
          if (!this.#types.has(e.entryType)) return;
          this.#all.push(e);
          if (this.#waits) return;
          this.#waits = true;
          $.task(() => {
            this.#waits = false;
            const all = this.takeRecords();
            if (all.length) this.#f.call(this, new PerformanceObserverEntryList(KEY, all), this, {});
          });
        },
      };
    }
    static get supportedEntryTypes() { return Object.freeze(['mark', 'measure']); }
    observe(init = {}) {
      const { entryTypes, type, buffered } = init;
      if (entryTypes === undefined && type === undefined) throw new TypeError('nothing to watch');
      if (entryTypes !== undefined && (type !== undefined || buffered !== undefined)) throw new TypeError('either a list or one kind');
      const known = (entryTypes === undefined ? [type] : [...entryTypes]).map(String).filter(t => t === 'mark' || t === 'measure');
      if (!known.length) return;
      if (entryTypes !== undefined) this.#types.clear();
      for (const t of known) this.#types.add(t);
      watchers.add(this.#own);
      if (buffered && type !== undefined) for (const e of marks) if (e.entryType === type) this.#own.put(e);
    }
    disconnect() { watchers.delete(this.#own); this.#all = []; this.#types.clear(); }
    takeRecords() { const all = this.#all; this.#all = []; return all; }
  }
  face(PerformanceObserver);
  global.requestIdleCallback = function requestIdleCallback(f, init) {
    if (typeof f !== 'function') throw new TypeError('this is no function');
    return later(() => {
      const start = $.now();
      f({ didTimeout: false, timeRemaining: () => Math.max(0, 50 - ($.now() - start)) });
    }, 1);
  };
  global.cancelIdleCallback = function cancelIdleCallback(n) { global.clearTimeout(n); };

  // Copies (HTML, section 2.7). What can be handed over is emptied in its old place.
  const TYPED = Object.getPrototypeOf(Uint8Array), tag = Object.getOwnPropertyDescriptor(TYPED.prototype, Symbol.toStringTag).get;
  const is = (v, f) => { try { f.call(v); return true; } catch { return false; } };
  const dateOf = Date.prototype.getTime, mapOf = getOwnPropertyDescriptor(Map.prototype, 'size').get, setOf = getOwnPropertyDescriptor(Set.prototype, 'size').get;
  const sizeOf = getOwnPropertyDescriptor(ArrayBuffer.prototype, 'byteLength').get, sourceOf = getOwnPropertyDescriptor(RegExp.prototype, 'source').get;
  const viewOf = getOwnPropertyDescriptor(DataView.prototype, 'byteLength').get;
  const numberOf = Number.prototype.valueOf, textOf = String.prototype.valueOf, truthOf = Boolean.prototype.valueOf, bigOf = BigInt.prototype.valueOf;
  const ERRORS = { EvalError, RangeError, ReferenceError, SyntaxError, TypeError, URIError };
  const copiers = [$.early];
  const no = v => fail('DataCloneError', `${typeof v === 'symbol' ? 'a symbol' : $.show(v)} cannot be copied`);
  const copy = (top, given) => {
    const done = new Map(given), left = [];
    const one = v => {
      if (v === null || typeof v !== 'object' && typeof v !== 'function' && typeof v !== 'symbol') return v;
      if (typeof v !== 'object') return no(v);
      const known = done.get(v);
      if (known !== undefined) return known;
      let out;
      const keep = o => { out = o; done.set(v, o); return o; };
      if (Array.isArray(v)) {
        keep(new Array(v.length));
        left.push([v, out]);
      } else if (is(v, dateOf)) keep(new Date(dateOf.call(v)));
      else if (v instanceof RegExp && is(v, sourceOf)) keep(new RegExp(v.source, v.flags));
      else if (is(v, mapOf)) {
        keep(new Map());
        const all = [...Map.prototype.entries.call(v)];
        left.push(() => { for (const [k, x] of all) out.set(one(k), one(x)); });
      } else if (is(v, setOf)) {
        keep(new Set());
        const all = [...Set.prototype.values.call(v)];
        left.push(() => { for (const x of all) out.add(one(x)); });
      } else if (is(v, sizeOf)) {
        if (v.detached) return no(v);
        keep(v.resizable ? new ArrayBuffer(v.byteLength, { maxByteLength: v.maxByteLength }) : new ArrayBuffer(v.byteLength));
        new Uint8Array(out).set(new Uint8Array(v));
      } else if (tag.call(v) !== undefined) {
        const make = global[tag.call(v)];
        keep(new make(one(v.buffer), v.byteOffset, v.length));
      } else if (is(v, viewOf)) keep(new DataView(one(v.buffer), v.byteOffset, v.byteLength));
      else if (is(v, numberOf)) keep(new Number(numberOf.call(v)));
      else if (is(v, textOf)) keep(new String(textOf.call(v)));
      else if (is(v, truthOf)) keep(new Boolean(truthOf.call(v)));
      else if (is(v, bigOf)) keep(Object(bigOf.call(v)));
      else if (v instanceof DOMException) keep(new DOMException(v.message, v.name));
      else if (Error.isError ? Error.isError(v) : v instanceof Error) {
        const name = ERRORS[v.name] ? v.name : 'Error', p = getOwnPropertyDescriptor(v, 'message');
        keep(new (ERRORS[name] ?? Error)(...p && 'value' in p ? [`${p.value}`] : []));
        if (typeof v.stack === 'string') hidden(out, 'stack', v.stack);
        if (Object.hasOwn(v, 'cause')) left.push(() => hidden(out, 'cause', one(v.cause)));
      } else {
        for (const f of copiers) {
          const own = f(v, one);
          if (own) return keep(own);
        }
        // An object of the page's library or of ours is no plain one.
        const proto = Object.getPrototypeOf(v), kind = Object.prototype.toString.call(v);
        if ($.isNode(v) || v === global || proto !== null && v instanceof Target || ['[object Promise]', '[object WeakMap]', '[object WeakSet]', '[object WeakRef]', '[object Generator]'].includes(kind) && Object.keys(v).length === 0) return no(v);
        keep({});
        left.push([v, out]);
      }
      return out;
    };
    const out = one(top);
    while (left.length) {
      const next = left.pop();
      if (typeof next === 'function') next();
      else {
        const [from, to] = next;
        for (const key of Object.keys(from)) if (Object.hasOwn(from, key)) defineProperty(to, key, { value: one(from[key]), writable: true, enumerable: true, configurable: true });
      }
    }
    return out;
  };
  const cloned = $.clone = (v, list = []) => {
    const given = [], all = [...list];
    if (new Set(all).size !== all.length) fail('DataCloneError', 'the same object twice');
    for (const one of all) {
      if (is(one, sizeOf)) {
        if (one.detached) fail('DataCloneError', 'the buffer is empty already');
        given.push([one, one]);
      } else if (ports.has(one)) {
        if (ports.get(one).gone) fail('DataCloneError', 'the port is gone already');
        given.push([one, one]);
      } else fail('DataCloneError', 'this cannot be handed over');
    }
    // All is looked at before anything is taken away.
    const moved = new Map();
    const value = copy(v, given);
    for (const [one] of given) moved.set(one, ports.has(one) ? movePort(one) : one.transfer());
    if (!moved.size) return { value, ports: [] };
    const seen = new Set(), change = o => {
      if (moved.has(o)) return moved.get(o);
      if (o === null || typeof o !== 'object' || seen.has(o)) return o;
      seen.add(o);
      if (o instanceof Map) { const all = [...o]; o.clear(); for (const [k, x] of all) o.set(change(k), change(x)); }
      else if (o instanceof Set) { const all = [...o]; o.clear(); for (const x of all) o.add(change(x)); }
      else if (tag.call(o) !== undefined) return moved.has(o.buffer) ? new global[tag.call(o)](moved.get(o.buffer), ...views.get(o)) : o;
      else for (const key of Object.keys(o)) o[key] = change(o[key]);
      return o;
    };
    const views = new Map();
    return { value: change(value), ports: all.filter(p => ports.has(p)).map(p => moved.get(p)) };
  };
  $.store('clone', v => copy(v));
  visible('structuredClone', function structuredClone(value, options) {
    need(arguments, 1, 'structuredClone');
    return cloned(value, options?.transfer).value;
  });

  // Ports, and messages to the window itself (HTML, sections 9.3 and 9.4).
  const ports = new Map();
  const Message = global.MessageEvent;
  class MessagePort extends Target {
    constructor(key) {
      $.illegal(key);
      super();
      ports.set(this, { other: null, queue: [], on: false, gone: false });
    }
    postMessage(message, options) {
      need(arguments, 1, 'postMessage');
      const own = ports.get(this);
      const list = Array.isArray(options) || options && Symbol.iterator in options ? options : options?.transfer ?? [];
      const sent = cloned(message, list);
      if (own.other) deliver(own.other, sent);
    }
    start() {
      const own = ports.get(this);
      if (own.on) return;
      own.on = true;
      const all = own.queue;
      own.queue = [];
      for (const m of all) deliver(this, m);
    }
    close() {
      const own = ports.get(this);
      if (own.other) ports.get(own.other).other = null;
      own.other = null;
      own.gone = true;
      ports.delete(this);
      ports.set(this, own);
    }
    get onmessage() { return $.handler(this, 'message'); }
    set onmessage(f) { $.setHandler(this, 'message', f); this.start(); }
  }
  const deliver = (port, m) => {
    const own = ports.get(port);
    if (!own.on) return void own.queue.push(m);
    $.task(() => { if (!own.gone) $.tell(port, 'message', Message, { data: m.value, ports: m.ports }); });
  };
  const movePort = old => {
    const own = ports.get(old), made = new MessagePort(KEY), now = ports.get(made);
    now.other = own.other;
    now.queue = own.queue;
    if (now.other) ports.get(now.other).other = made;
    own.other = null;
    own.gone = true;
    return made;
  };
  face(MessagePort);
  handlers(MessagePort, ['messageerror', 'close']);
  class MessageChannel {
    #one = new MessagePort(KEY); #two = new MessagePort(KEY);
    constructor() { ports.get(this.#one).other = this.#two; ports.get(this.#two).other = this.#one; }
    get port1() { return this.#one; }
    get port2() { return this.#two; }
  }
  face(MessageChannel);
  const channels = new Set();
  class BroadcastChannel extends Target {
    #name; #gone = false;
    constructor(name) { need(arguments, 1, 'BroadcastChannel'); super(); this.#name = `${name}`; channels.add(this); }
    get name() { return this.#name; }
    postMessage(message) {
      if (this.#gone) fail('InvalidStateError', 'the channel is closed');
      for (const c of channels) {
        if (c === this || c.#name !== this.#name) continue;
        const data = copy(message);
        $.task(() => { if (!c.#gone) $.tell(c, 'message', Message, { data, origin: global.origin }); });
      }
    }
    close() { this.#gone = true; channels.delete(this); }
  }
  face(BroadcastChannel);
  handlers(BroadcastChannel, ['message', 'messageerror']);
  visible('postMessage', function postMessage(message, to, transfer) {
    need(arguments, 1, 'postMessage');
    if (to !== null && typeof to === 'object') ({ targetOrigin: to = '/', transfer } = to);
    to = to === undefined ? '/' : `${to}`;
    if (to !== '*' && to !== '/') {
      const u = $.url(to);
      if (!u) fail('SyntaxError', 'this is no origin');
      to = u[10];
    }
    const sent = cloned(message, transfer ?? []), from = global.origin;
    $.task(() => {
      if (to === '*' || to === '/' || to === global.origin) $.tell(global, 'message', Message, { data: sent.value, ports: sent.ports, origin: from, source: global });
    });
  });

  // Location (HTML, section 7.2.4).
  const parts = () => $.url(document.URL);
  const go = (to, replace) => { if (!$.go(scalar(to), replace)) fail('SyntaxError', `${to} is no address`); };
  class Location { constructor(key) { $.illegal(key); } }
  face(Location);
  const location = new Location(KEY);
  const change = (name, v) => {
    const u = $.setUrl(document.URL, name, scalar(v));
    if (u) go(u[0], false);
  };
  const own = {
    get href() { return parts()[0]; },
    set href(v) { go(v, document.readyState !== 'complete'); },
    get origin() { return parts()[10]; },
    get protocol() { return parts()[1]; },
    set protocol(v) { change('protocol', v); },
    get host() { return parts()[4]; },
    set host(v) { change('host', v); },
    get hostname() { return parts()[5]; },
    set hostname(v) { change('hostname', v); },
    get port() { return parts()[6]; },
    set port(v) { change('port', v); },
    get pathname() { return parts()[7]; },
    set pathname(v) { change('pathname', v); },
    get search() { const q = parts()[8]; return q ? '?' + q : ''; },
    set search(v) { change('search', v); },
    get hash() { const f = parts()[9]; return f ? '#' + f : ''; },
    set hash(v) {
      const old = parts()[9], u = $.setUrl(document.URL, 'hash', scalar(v));
      if (u && (u[9] ?? '') !== (old ?? '')) go(u[0].includes('#') ? u[0] : u[0] + '#', false);
    },
    assign(url) { need(arguments, 1, 'assign'); go(url, false); },
    replace(url) { need(arguments, 1, 'replace'); go(url, true); },
    reload() { global.history.go(0); },
    get ancestorOrigins() { return []; },
    toString() { return parts()[0]; },
  };
  const fixed = { value: undefined, enumerable: false, writable: false, configurable: false };
  for (const key of Object.keys(own)) {
    const p = getOwnPropertyDescriptor(own, key);
    p.configurable = false;
    if ('writable' in p) p.writable = false;
    defineProperty(location, key, p);
  }
  defineProperty(location, 'valueOf', { ...fixed, value: Object.prototype.valueOf });
  defineProperty(location, Symbol.toPrimitive, fixed);
  defineProperty(global, 'location', { get() { return location; }, set(v) { location.href = v; }, enumerable: true, configurable: false });
  add('Document', {
    get location() { return $.isPage(this) ? location : null; },
    set location(v) { location.href = v; },
  });

  // Stores that live as long as the page (HTML, section 12). A later round keeps them.
  const stores = new WeakMap(), LARGEST = 5 << 20;
  class Storage {
    constructor(key) { $.illegal(key); }
    get length() { return stores.get(this).size; }
    key(n) { need(arguments, 1, 'key'); return [...stores.get(this).keys()][n >>> 0] ?? null; }
    getItem(key) { need(arguments, 1, 'getItem'); return stores.get(this).get(`${key}`) ?? null; }
    setItem(key, v) { need(arguments, 2, 'setItem'); put(stores.get(this), `${key}`, `${v}`); }
    removeItem(key) { need(arguments, 1, 'removeItem'); stores.get(this).delete(`${key}`); }
    clear() { stores.get(this).clear(); }
  }
  const put = (all, key, v) => {
    let size = key.length + v.length;
    for (const [k, x] of all) if (k !== key) size += k.length + x.length;
    if (size > LARGEST) fail('QuotaExceededError', 'the store is full');
    all.set(key, v);
  };
  face(Storage);
  const store = () => {
    const all = new Map(), plain = new Storage(KEY);
    const own = (o, key) => typeof key === 'string' && all.has(key) && !(key in Storage.prototype);
    const p = new Proxy(plain, {
      get: (o, key, me) => own(o, key) ? all.get(key) : Reflect.get(o, key, me),
      set: (o, key, v, me) => {
        if (typeof key !== 'string') return Reflect.set(o, key, v);
        put(all, key, `${v}`);
        return true;
      },
      has: (o, key) => own(o, key) || Reflect.has(o, key),
      deleteProperty: (o, key) => { if (typeof key === 'string') all.delete(key); return true; },
      ownKeys: o => [...[...all.keys()].filter(k => !(k in Storage.prototype)), ...Reflect.ownKeys(o)],
      getOwnPropertyDescriptor: (o, key) => own(o, key) ? { value: all.get(key), writable: true, enumerable: true, configurable: true } : Reflect.getOwnPropertyDescriptor(o, key),
      defineProperty: (o, key, d) => { if (typeof key !== 'string') return Reflect.defineProperty(o, key, d); put(all, key, `${d.value}`); return true; },
    });
    stores.set(plain, all);
    stores.set(p, all);
    return p;
  };
  for (const name of ['localStorage', 'sessionStorage']) {
    const own = store();
    reading(name, () => global.origin === 'null' && location.protocol === 'data:' ? fail('SecurityError', 'this page has no store') : own);
  }
  // Cookies of this page alone. None of them is sent.
  const cookies = new Map();
  add('Document', {
    get cookie() { return $.isPage(this) ? [...cookies].filter(c => !(c[1].ends < Date.now())).map(([k, c]) => k ? `${k}=${c.value}` : c.value).join('; ') : ''; },
    set cookie(text) {
      const [first, ...more] = scalar(text).split(';'), at = first.indexOf('=');
      const name = at < 0 ? '' : first.slice(0, at).trim(), value = first.slice(at + 1).trim();
      let ends = Infinity, age;
      for (const m of more) {
        const [k, v = ''] = m.split('=').map(t => t.trim());
        if (/^max-age$/i.test(k) && /^-?\d+$/.test(v)) age = Date.now() + v * 1000;
        else if (/^expires$/i.test(k) && !isNaN(Date.parse(v.replace(/-/g, ' ')))) ends = Date.parse(v.replace(/-/g, ' '));
        else if (/^httponly$/i.test(k)) return;
      }
      if (age !== undefined) ends = age;
      if (!name && !value || name.length + value.length > 4096) return;
      if (ends <= Date.now()) cookies.delete(name);
      else if (cookies.size < 300 || cookies.has(name)) cookies.set(name, { value, ends });
    },
  });

  // Questions about the window (CSSOM View, section 4.2).
  const medias = new Set();
  class MediaQueryListEvent extends global.Event {
    #media; #matches;
    constructor(type, init = {}) { super(type, init); this.#media = `${init.media ?? ''}`; this.#matches = !!init.matches; }
    get media() { return this.#media; }
    get matches() { return this.#matches; }
  }
  face(MediaQueryListEvent);
  class MediaQueryList extends Target {
    #text; #was;
    constructor(key, text) { $.illegal(key); super(); this.#text = text; this.#was = $.media(text); }
    get media() { return this.#text; }
    get matches() { return $.media(this.#text); }
    addListener(f) { if (f) this.addEventListener('change', f); }
    removeListener(f) { if (f) this.removeEventListener('change', f); }
    addEventListener(type, f, options) { medias.add(this); super.addEventListener(type, f, options); }
    get onchange() { return $.handler(this, 'change'); }
    set onchange(f) { medias.add(this); $.setHandler(this, 'change', f); }
    static look(key, one) {
      $.illegal(key);
      const now = $.media(one.#text);
      if (now === one.#was) return false;
      one.#was = now;
      $.tell(one, 'change', MediaQueryListEvent, { media: one.#text, matches: now });
      return true;
    }
  }
  const lookAgain = MediaQueryList.look;
  delete MediaQueryList.look;
  face(MediaQueryList);
  const words = text => text.trim().replace(/\s+/g, ' ').replace(/\(\s+/g, '(').replace(/\s+\)/g, ')').replace(/\s*:\s*/g, ': ').replace(/[A-Z]+/g, t => t.toLowerCase());
  visible('matchMedia', function matchMedia(text) { need(arguments, 1, 'matchMedia'); return new MediaQueryList(KEY, words(scalar(text))); });
  class Screen {
    constructor(key) { $.illegal(key); }
    get width() { return $.pageSize()[0]; }
    get height() { return $.pageSize()[1]; }
    get availWidth() { return this.width; }
    get availHeight() { return this.height; }
    get colorDepth() { return 24; }
    get pixelDepth() { return 24; }
    get orientation() { return turn; }
  }
  face(Screen);
  class ScreenOrientation extends Target {
    constructor(key) { $.illegal(key); super(); }
    get type() { return $.pageSize()[0] >= $.pageSize()[1] ? 'landscape-primary' : 'portrait-primary'; }
    get angle() { return 0; }
    unlock() {}
  }
  face(ScreenOrientation);
  handlers(ScreenOrientation, ['change']);
  const turn = new ScreenOrientation(KEY), screen = new Screen(KEY);
  reading('screen', () => screen);
  class VisualViewport extends Target {
    constructor(key) { $.illegal(key); super(); }
    get offsetLeft() { return 0; }
    get offsetTop() { return 0; }
    get pageLeft() { return global.scrollX; }
    get pageTop() { return global.scrollY; }
    get width() { return global.innerWidth; }
    get height() { return global.innerHeight; }
    get scale() { return 1; }
  }
  face(VisualViewport);
  handlers(VisualViewport, ['resize', 'scroll', 'scrollend']);
  const viewport = new VisualViewport(KEY);
  reading('visualViewport', () => viewport);
  for (const name of ['locationbar', 'menubar', 'personalbar', 'scrollbars', 'statusbar', 'toolbar']) reading(name, () => ({ visible: true }));
  for (const name of ['moveTo', 'moveBy', 'resizeTo', 'resizeBy', 'captureEvents', 'releaseEvents']) visible(name, { [name]() {} }[name]);
  // Nobody is asked while a page keeps the process, so that nobody can be held by a page.
  visible('alert', function alert(text = '') { $.say(`alert: ${text}`); });
  visible('confirm', function confirm(text = '') { $.say(`confirm: ${text}`); return false; });
  visible('prompt', function prompt(text = '') { $.say(`prompt: ${text}`); return null; });
  reading('originAgentCluster', () => false);
  reading('external', () => ({ AddSearchProvider() {}, IsSearchProviderInstalled() {} }));

  // Navigator (HTML, section 8.9.1).
  class Navigator {
    constructor(key) { $.illegal(key); }
    get appCodeName() { return 'Mozilla'; }
    get appName() { return 'Netscape'; }
    get appVersion() { return $.userAgent().slice(8); }
    get platform() { return ''; }
    get product() { return 'Gecko'; }
    get productSub() { return '20030107'; }
    get userAgent() { return $.userAgent(); }
    get vendor() { return ''; }
    get vendorSub() { return ''; }
    get language() { return 'en-US'; }
    get languages() { return LANGUAGES; }
    get onLine() { return true; }
    get cookieEnabled() { return true; }
    get hardwareConcurrency() { return 4; }
    get maxTouchPoints() { return 0; }
    get webdriver() { return false; }
    get pdfViewerEnabled() { return false; }
    get plugins() { return NONE; }
    get mimeTypes() { return NONE; }
    get doNotTrack() { return null; }
    javaEnabled() { return false; }
    taintEnabled() { return false; }
    sendBeacon(url, data = null) {
      need(arguments, 1, 'sendBeacon');
      const u = $.url(scalar(url), document.baseURI);
      if (!u || !/^https?:$/.test(u[1])) throw new TypeError('this is no address of the network');
      global.fetch(u[0], { method: 'POST', body: data, keepalive: true, mode: 'no-cors', credentials: 'include' }).catch(nothing);
      return true;
    }
  }
  const LANGUAGES = Object.freeze(['en-US', 'en']);
  const NONE = defineProperty({ item() { return null; }, namedItem() { return null; }, refresh() {}, *[Symbol.iterator]() {} }, 'length', { value: 0 });
  for (const key of ['item', 'namedItem', 'refresh']) defineProperty(NONE, key, { enumerable: false });
  face(Navigator);
  const navigator = new Navigator(KEY);
  reading('navigator', () => navigator);
  reading('clientInformation', () => navigator);

  // Random numbers, and sums of bytes (Web Cryptography; the keys of it are not there).
  class SubtleCrypto {
    constructor(key) { $.illegal(key); }
    async digest(name, data) {
      need(arguments, 2, 'digest');
      const bytes = $.bytes(data);
      if (!bytes) throw new TypeError('these are no bytes');
      return $.digest(`${typeof name === 'object' ? name.name : name}`, bytes) ?? fail('NotSupportedError', 'this sum is not known');
    }
  }
  for (const key of ['encrypt', 'decrypt', 'sign', 'verify', 'generateKey', 'deriveKey', 'deriveBits', 'importKey', 'exportKey', 'wrapKey', 'unwrapKey']) {
    hidden(SubtleCrypto.prototype, key, { async [key]() { fail('NotSupportedError', `${key} is not there yet`); } }[key]);
  }
  face(SubtleCrypto);
  const subtle = new SubtleCrypto(KEY);
  class Crypto {
    constructor(key) { $.illegal(key); }
    get subtle() { return global.isSecureContext ? subtle : undefined; }
    getRandomValues(array) {
      need(arguments, 1, 'getRandomValues');
      const name = array === null || typeof array !== 'object' ? undefined : tag.call(array);
      if (name === undefined) throw is(array, viewOf) ? new DOMException('only whole numbers', 'TypeMismatchError') : new TypeError('this is no array of numbers');
      if (name.startsWith('Float')) fail('TypeMismatchError', 'only whole numbers');
      if (array.byteLength > 65536) fail('QuotaExceededError', 'too many numbers at once');
      new Uint8Array(array.buffer, array.byteOffset, array.byteLength).set(new Uint8Array($.random(array.byteLength)));
      return array;
    }
    randomUUID() {
      const b = new Uint8Array($.random(16));
      b[6] = b[6] & 15 | 64;
      b[8] = b[8] & 63 | 128;
      const t = Array.from(b, n => n.toString(16).padStart(2, '0')).join('');
      return `${t.slice(0, 8)}-${t.slice(8, 12)}-${t.slice(12, 16)}-${t.slice(16, 20)}-${t.slice(20)}`;
    }
  }
  face(Crypto);
  const crypto = new Crypto(KEY);
  reading('crypto', () => crypto);

  // Base64 (HTML, section 8.3).
  visible('btoa', function btoa(text) {
    need(arguments, 1, 'btoa');
    text = `${text}`;
    const b = new Uint8Array(text.length);
    for (let n = 0; n < text.length; n++) {
      const c = text.charCodeAt(n);
      if (c > 255) fail('InvalidCharacterError', 'only letters below 256');
      b[n] = c;
    }
    return $.base64(b);
  });
  visible('atob', function atob(text) {
    need(arguments, 1, 'atob');
    const b = $.unbase64(`${text}`);
    if (!b) fail('InvalidCharacterError', 'this is no Base64');
    return $.latin(b);
  });

  // Custom elements (HTML, section 4.13.4).
  const TAKEN = ['annotation-xml', 'color-profile', 'font-face', 'font-face-src', 'font-face-uri', 'font-face-format', 'font-face-name', 'missing-glyph'];
  const fits = name => /^[a-z][^\s\0/>A-Z]*$/.test(name) && name.includes('-') && !TAKEN.includes(name);
  const isMaker = f => {
    if (typeof f !== 'function') return false;
    try { new (new Proxy(f, { construct: () => ({}) }))(); return true; } catch { return false; }
  };
  const byName = new Map(), byMaker = new Map(), waiting = new Map();
  let running = false;
  class CustomElementRegistry {
    constructor(key) { $.illegal(key); }
    define(name, make, options) {
      need(arguments, 2, 'define');
      name = `${name}`;
      if (!isMaker(make)) throw new TypeError('this is no constructor');
      if (!fits(name)) fail('SyntaxError', `${name} is no name for an element of one's own`);
      if (byName.has(name)) fail('NotSupportedError', `${name} is there already`);
      if (byMaker.has(make)) fail('NotSupportedError', 'the class has a name already');
      let local = name;
      const from = options?.extends;
      if (from !== undefined) {
        local = `${from}`;
        if (fits(local)) fail('NotSupportedError', `${local} cannot be extended`);
        if (document.createElement(local) instanceof global.HTMLUnknownElement) fail('NotSupportedError', `there is no element ${local}`);
      }
      if (running) fail('NotSupportedError', 'another one is being defined');
      running = true;
      const calls = [];
      let names = [];
      try {
        const proto = make.prototype;
        if (proto === null || typeof proto !== 'object' && typeof proto !== 'function') throw new TypeError('the prototype is no object');
        const take = key => {
          const f = proto[key];
          if (f !== undefined && typeof f !== 'function') throw new TypeError(`${key} is no function`);
          calls.push(f);
          return f;
        };
        ['connectedCallback', 'disconnectedCallback', 'adoptedCallback'].forEach(take);
        const list = v => v === undefined ? [] : [...v].map(String);
        if (take('attributeChangedCallback')) names = list(make.observedAttributes);
        list(make.disabledFeatures);
        if (make.formAssociated) ['formAssociatedCallback', 'formResetCallback', 'formDisabledCallback', 'formStateRestoreCallback'].forEach(take);
      } finally {
        running = false;
      }
      byName.set(name, make);
      byMaker.set(make, name);
      $.define(name, local, make, calls, names);
      waiting.get(name)?.resolve(make);
      waiting.delete(name);
    }
    get(name) { need(arguments, 1, 'get'); return byName.get(`${name}`); }
    getName(make) {
      need(arguments, 1, 'getName');
      if (typeof make !== 'function') throw new TypeError('this is no constructor');
      return byMaker.get(make) ?? null;
    }
    whenDefined(name) {
      name = `${name}`;
      if (!fits(name)) return Promise.reject(new DOMException(`${name} is no name for an element of one's own`, 'SyntaxError'));
      if (byName.has(name)) return Promise.resolve(byName.get(name));
      if (!waiting.has(name)) waiting.set(name, Promise.withResolvers());
      return waiting.get(name).promise;
    }
    upgrade(root) {
      need(arguments, 1, 'upgrade');
      if (!$.isNode(root)) throw new TypeError('this is no node');
      $.upgrade(root);
    }
  }
  face(CustomElementRegistry);
  const registry = new CustomElementRegistry(KEY);
  reading('customElements', () => registry);

  // What is wrong with a field (HTML, section 4.10.21).
  const told = new WeakMap(), states = new WeakMap(), flags = new WeakMap();
  const WRONG = {
    valueMissing: 'Please fill out this field.', typeMismatch: 'Please enter a value of the right kind.', patternMismatch: 'Please match the requested format.',
    tooLong: 'Please shorten this text.', tooShort: 'Please lengthen this text.', rangeUnderflow: 'The value is too small.', rangeOverflow: 'The value is too large.',
    stepMismatch: 'Please enter a valid value.', badInput: 'Please enter a value.',
  };
  const customs = n => told.get(n) ?? '';
  const seen = new WeakMap();
  class ValidityState {
    constructor(key, n) { $.illegal(key); seen.set(this, n); }
    get customError() { const n = seen.get(this); return flags.has(n) ? !!flags.get(n).customError : customs(n) !== ''; }
    get valid() { const n = seen.get(this); return flags.has(n) ? !Object.keys(flags.get(n)).length : $.wrong(n).length === 0 && customs(n) === ''; }
  }
  for (const key in WRONG) {
    defineProperty(ValidityState.prototype, key, {
      get: { get [key]() { const n = seen.get(this); return flags.has(n) ? !!flags.get(n)[key] : $.wrong(n).includes(key); } }.__lookupGetter__(key), enumerable: true, configurable: true,
    });
  }
  face(ValidityState);
  const validity = n => {
    if (!states.has(n)) states.set(n, new ValidityState(KEY, n));
    return states.get(n);
  };
  const message = n => {
    if (!n.willValidate) return '';
    if (customs(n) !== '') return customs(n);
    const first = $.wrong(n)[0];
    return first ? WRONG[first] ?? '' : '';
  };
  for (const name of ['Button', 'FieldSet', 'Input', 'Object', 'Output', 'Select', 'TextArea']) {
    add(`HTML${name}Element`, {
      get validity() { return validity(this); },
      get validationMessage() { return message(this); },
      setCustomValidity(text) { need(arguments, 1, 'setCustomValidity'); told.set(this, scalar(text).replace(/\r\n?/g, '\n')); },
    });
  }
  $.store('validity', n => flags.has(n) ? Object.keys(flags.get(n)).length > 0 : customs(n) !== '');
  const shapes = new WeakMap();
  const hostOf = $.hostOf = internals => $.internalsOf(internals);
  const formed = o => { const n = hostOf(o); if (!byMaker.has(n.constructor) || !n.constructor.formAssociated) fail('NotSupportedError', 'the element is no field'); return n; };
  add('ElementInternals', {
    setValidity(all = {}, text, anchor) {
      const n = formed(this), now = {};
      for (const key of [...Object.keys(WRONG), 'customError']) if (all?.[key]) now[key] = true;
      if (Object.keys(now).length && !text) throw new TypeError('a mistake needs a message');
      flags.set(n, now);
      told.set(n, Object.keys(now).length ? `${text}` : '');
    },
    get willValidate() { const n = formed(this); return !n.matches(':disabled') && !n.hasAttribute('readonly') && !n.closest('datalist'); },
    get validity() { const n = formed(this); if (!flags.has(n)) flags.set(n, {}); return validity(n); },
    get validationMessage() { return customs(formed(this)); },
    checkValidity() { const n = formed(this); return !Object.keys(flags.get(n) ?? {}).length || !this.willValidate || ($.tell(n, 'invalid', global.Event, { cancelable: true }), false); },
    reportValidity() { return this.checkValidity(); },
    get labels() { const n = formed(this); return n.getRootNode().querySelectorAll(n.id ? `label[for="${global.CSS.escape(n.id)}"]` : ':not(*)'); },
    get states() { const n = hostOf(this); if (!shapes.has(n)) shapes.set(n, new CustomStateSet(KEY)); return shapes.get(n); },
  });
  class CustomStateSet extends Set { constructor(key) { $.illegal(key); super(); } }
  face(CustomStateSet);

  // Walks through a tree (DOM, section 6).
  class NodeFilter { constructor() { throw new TypeError('Illegal constructor'); } }
  face(NodeFilter);
  $.constants(NodeFilter, {
    FILTER_ACCEPT: 1, FILTER_REJECT: 2, FILTER_SKIP: 3, SHOW_ALL: 0xFFFFFFFF, SHOW_ELEMENT: 1, SHOW_ATTRIBUTE: 2, SHOW_TEXT: 4, SHOW_CDATA_SECTION: 8,
    SHOW_ENTITY_REFERENCE: 16, SHOW_ENTITY: 32, SHOW_PROCESSING_INSTRUCTION: 64, SHOW_COMMENT: 128, SHOW_DOCUMENT: 256, SHOW_DOCUMENT_TYPE: 512,
    SHOW_DOCUMENT_FRAGMENT: 1024, SHOW_NOTATION: 2048,
  });
  class Walk {
    constructor(root, what, filter) { this.root = root; this.what = what; this.filter = filter; this.busy = false; }
    ask(n) {
      if (this.busy) fail('InvalidStateError', 'the filter is at work');
      if (!(this.what >>> n.nodeType - 1 & 1)) return 3;
      if (!this.filter) return 1;
      this.busy = true;
      try {
        const f = this.filter;
        if (typeof f === 'function') return f(n) & 0xFFFF;
        const g = f.acceptNode;
        if (typeof g !== 'function') throw new TypeError('the filter has no acceptNode');
        return g.call(f, n) & 0xFFFF;
      } finally {
        this.busy = false;
      }
    }
  }
  const walks = new WeakMap();
  const walk = (me, kind) => { const w = walks.get(me); if (!w) throw new TypeError('Illegal invocation'); return w; };
  const wantsNode = n => { if (!$.isNode(n)) throw new TypeError('this is no node'); return n; };
  class TreeWalker {
    constructor(key, w) { $.illegal(key); w.at = w.root; walks.set(this, w); }
    get root() { return walk(this).root; }
    get whatToShow() { return walk(this).what; }
    get filter() { return walk(this).filter; }
    get currentNode() { return walk(this).at; }
    set currentNode(n) { walk(this).at = wantsNode(n); }
    parentNode() {
      const w = walk(this);
      for (let n = w.at; n && n !== w.root;) if ((n = n.parentNode) && w.ask(n) === 1) return w.at = n;
      return null;
    }
    firstChild() { return child(walk(this), 'firstChild', 'nextSibling'); }
    lastChild() { return child(walk(this), 'lastChild', 'previousSibling'); }
    previousSibling() { return sibling(walk(this), 'lastChild', 'previousSibling'); }
    nextSibling() { return sibling(walk(this), 'firstChild', 'nextSibling'); }
    previousNode() {
      const w = walk(this);
      let n = w.at;
      while (n !== w.root) {
        for (let s = n.previousSibling; s; s = n.previousSibling) {
          n = s;
          let r = w.ask(n);
          while (r !== 2 && n.lastChild) { n = n.lastChild; r = w.ask(n); }
          if (r === 1) return w.at = n;
        }
        if (n === w.root || !n.parentNode) return null;
        n = n.parentNode;
        if (w.ask(n) === 1) return w.at = n;
      }
      return null;
    }
    nextNode() {
      const w = walk(this);
      let n = w.at, r = 1;
      for (;;) {
        while (r !== 2 && n.firstChild) {
          n = n.firstChild;
          r = w.ask(n);
          if (r === 1) return w.at = n;
        }
        let next = null;
        for (let t = n; t; t = t.parentNode) {
          if (t === w.root) return null;
          if (next = t.nextSibling) break;
        }
        if (!next) return null;
        n = next;
        r = w.ask(n);
        if (r === 1) return w.at = n;
      }
    }
  }
  const child = (w, first, next) => {
    let n = w.at[first];
    while (n) {
      const r = w.ask(n);
      if (r === 1) return w.at = n;
      if (r === 3 && n[first]) { n = n[first]; continue; }
      while (n) {
        if (n[next]) { n = n[next]; break; }
        const up = n.parentNode;
        if (!up || up === w.root || up === w.at) return null;
        n = up;
      }
    }
    return null;
  };
  const sibling = (w, first, next) => {
    let n = w.at;
    if (n === w.root) return null;
    for (;;) {
      let s = n[next];
      while (s) {
        n = s;
        const r = w.ask(n);
        if (r === 1) return w.at = n;
        s = n[first];
        if (r === 2 || !s) s = n[next];
      }
      n = n.parentNode;
      if (!n || n === w.root || w.ask(n) === 1) return null;
    }
  };
  face(TreeWalker);
  const after = (n, root, below) => {
    if (below && n.firstChild) return n.firstChild;
    for (let t = n; t && t !== root; t = t.parentNode) if (t.nextSibling) return t.nextSibling;
    return null;
  };
  const before = (n, root) => {
    if (n === root) return null;
    let p = n.previousSibling;
    if (!p) return n.parentNode;
    while (p.lastChild) p = p.lastChild;
    return p;
  };
  const iterators = new Set();
  class NodeIterator {
    constructor(key, w) {
      $.illegal(key);
      w.at = w.root;
      w.ahead = true;
      walks.set(this, w);
      iterators.add(new WeakRef(w));
      $.iterators(true);
    }
    get root() { return walk(this).root; }
    get whatToShow() { return walk(this).what; }
    get filter() { return walk(this).filter; }
    get referenceNode() { return walk(this).at; }
    get pointerBeforeReferenceNode() { return walk(this).ahead; }
    nextNode() { return step(walk(this), true); }
    previousNode() { return step(walk(this), false); }
    detach() {}
  }
  const step = (w, on) => {
    let n = w.at, ahead = w.ahead;
    for (;;) {
      if (on) {
        if (!ahead) { n = after(n, w.root, true); if (!n) return null; } else ahead = false;
      } else if (ahead) { n = before(n, w.root); if (!n) return null; } else ahead = true;
      if (w.ask(n) === 1) break;
    }
    w.at = n;
    w.ahead = ahead;
    return n;
  };
  face(NodeIterator);
  $.store('goes', gone => {
    let live = false;
    for (const ref of iterators) {
      const w = ref.deref();
      if (!w) { iterators.delete(ref); continue; }
      live = true;
      if (!gone.contains(w.at) || gone.contains(w.root)) continue;
      if (w.ahead) {
        const next = after(gone, w.root, false);
        if (next) { w.at = next; continue; }
        w.ahead = false;
      }
      let p = gone.previousSibling;
      if (!p) { w.at = gone.parentNode; continue; }
      while (p.lastChild) p = p.lastChild;
      w.at = p;
    }
    if (!live) $.iterators(false);
  });
  const walker = make => function (root, what = 0xFFFFFFFF, filter = null) {
    need(arguments, 1, 'this');
    if (filter !== null && typeof filter !== 'object' && typeof filter !== 'function') throw new TypeError('this is no filter');
    return new make(KEY, new Walk(wantsNode(root), what >>> 0, filter));
  };
  add('Document', {
    createTreeWalker(root, what, filter) { return walker(TreeWalker).apply(this, arguments); },
    createNodeIterator(root, what, filter) { return walker(NodeIterator).apply(this, arguments); },
  });

  // Documents from texts, and texts from documents (HTML, section 8.5).
  const KINDS = ['text/html', 'text/xml', 'application/xml', 'application/xhtml+xml', 'image/svg+xml'];
  class DOMParser {
    parseFromString(text, kind) {
      need(arguments, 2, 'parseFromString');
      if (!KINDS.includes(`${kind}`)) throw new TypeError(`${kind} is no kind of document`);
      return $.readDocument(`${text}`, `${kind}`);
    }
  }
  face(DOMParser);
  class XMLSerializer {
    serializeToString(n) { need(arguments, 1, 'serializeToString'); return $.write(wantsNode(n)); }
  }
  face(XMLSerializer);
  add('Document', {
    execCommand() { return false; },
    queryCommandEnabled() { return false; },
    queryCommandIndeterm() { return false; },
    queryCommandState() { return false; },
    queryCommandSupported() { return false; },
    queryCommandValue() { return ''; },
    clear() {}, captureEvents() {}, releaseEvents() {},
    getSelection() { return $.isPage(this) ? selection : null; },
    get fullscreenEnabled() { return false; },
    get fullscreen() { return false; },
    get fullscreenElement() { return null; },
    exitFullscreen() { return Promise.reject(new TypeError('nothing fills the screen')); },
    getAnimations() { return []; },
    get applets() { return this.getElementsByTagName('applet'); },
    get fonts() { return fonts; },
    get timeline() { return timeline; },
  });
  Object.defineProperty(global.Document, 'parseHTMLUnsafe', { value: function parseHTMLUnsafe(text) { need(arguments, 1, 'parseHTMLUnsafe'); return $.readDocument(`${text}`, 'text/html'); }, writable: true, enumerable: true, configurable: true });
  for (const [name, attr] of [['fgColor', 'text'], ['linkColor', 'link'], ['vlinkColor', 'vlink'], ['alinkColor', 'alink'], ['bgColor', 'bgcolor']]) {
    add('Document', { get [name]() { return this.body?.getAttribute(attr) ?? ''; }, set [name](v) { this.body?.setAttribute(attr, v === null ? '' : v); } });
  }
  add('Element', { requestFullscreen() { return Promise.reject(new TypeError('a page cannot fill the screen yet')); }, get currentCSSZoom() { return 1; } });

  // Constructors with names of their own.
  const named = (name, proto, build) => {
    const make = { [name]: function (...args) { if (!new.target) throw new TypeError(`${name} needs new`); return build(...args); } }[name];
    defineProperty(make, 'prototype', { value: global[proto].prototype, writable: false });
    hidden(global, name, make);
  };
  named('Image', 'HTMLImageElement', (w, h) => {
    const e = document.createElement('img');
    if (w !== undefined) e.width = w;
    if (h !== undefined) e.height = h;
    return e;
  });
  named('Audio', 'HTMLAudioElement', src => {
    const e = document.createElement('audio');
    e.setAttribute('preload', 'auto');
    if (src !== undefined) e.src = src;
    return e;
  });
  named('Option', 'HTMLOptionElement', (text = '', value, chosen = false, selected = false) => {
    const e = document.createElement('option');
    if (`${text}` !== '') e.append(document.createTextNode(text));
    if (value !== undefined) e.value = value;
    if (chosen) e.setAttribute('selected', '');
    e.selected = selected;
    return e;
  });

  // The choice of text (Selection API). What the person marked is not seen here yet.
  let held = null, back = false, chosen = false;
  const tellChoice = () => {
    if (chosen) return;
    chosen = true;
    $.task(() => { chosen = false; $.tell(document, 'selectionchange', global.Event); });
  };
  const inPage = n => n.getRootNode({ composed: true }) === document;
  const lengthOf = n => n.nodeType === 10 ? 0 : 'data' in n ? n.length : n.childNodes.length;
  const order = (a, b, c, d) => {
    const r = document.createRange();
    r.setStart(a, b);
    return -r.comparePoint(c, d);
  };
  const choose = (r, turned = false) => { held = r; back = turned; tellChoice(); };
  class Selection {
    constructor(key) { $.illegal(key); }
    get anchorNode() { return held ? back ? held.endContainer : held.startContainer : null; }
    get anchorOffset() { return held ? back ? held.endOffset : held.startOffset : 0; }
    get focusNode() { return held ? back ? held.startContainer : held.endContainer : null; }
    get focusOffset() { return held ? back ? held.startOffset : held.endOffset : 0; }
    get isCollapsed() { return !held || held.collapsed; }
    get rangeCount() { return held ? 1 : 0; }
    get type() { return !held ? 'None' : held.collapsed ? 'Caret' : 'Range'; }
    get direction() { return !held || held.collapsed ? 'none' : back ? 'backward' : 'forward'; }
    getRangeAt(n) { need(arguments, 1, 'getRangeAt'); if (!held || n >>> 0) fail('IndexSizeError', 'there is no such choice'); return held; }
    addRange(r) { need(arguments, 1, 'addRange'); if (!(r instanceof global.Range)) throw new TypeError('this is no range'); if (!held && inPage(r.startContainer)) choose(r); }
    removeRange(r) { need(arguments, 1, 'removeRange'); if (!(r instanceof global.Range)) throw new TypeError('this is no range'); if (r !== held) fail('NotFoundError', 'this is not the choice'); choose(null); }
    removeAllRanges() { if (held) choose(null); }
    empty() { this.removeAllRanges(); }
    getComposedRanges() { return held ? [new global.StaticRange(held)] : []; }
    collapse(n, at = 0) {
      need(arguments, 1, 'collapse');
      if (n === null) return this.removeAllRanges();
      const r = document.createRange();
      r.setStart(wantsNode(n), at);
      if (inPage(n)) choose(r);
    }
    setPosition(n, at = 0) { this.collapse(n, at); }
    collapseToStart() { if (!held) fail('InvalidStateError', 'nothing is chosen'); this.collapse(held.startContainer, held.startOffset); }
    collapseToEnd() { if (!held) fail('InvalidStateError', 'nothing is chosen'); this.collapse(held.endContainer, held.endOffset); }
    extend(n, at = 0) {
      need(arguments, 1, 'extend');
      if (!inPage(wantsNode(n))) return;
      if (!held) fail('InvalidStateError', 'nothing is chosen');
      this.setBaseAndExtent(this.anchorNode, this.anchorOffset, n, at);
    }
    setBaseAndExtent(a, b, c, d) {
      need(arguments, 4, 'setBaseAndExtent');
      wantsNode(a);
      wantsNode(c);
      b >>>= 0;
      d >>>= 0;
      if (b > lengthOf(a) || d > lengthOf(c)) fail('IndexSizeError', 'the place is behind the end');
      if (!inPage(a) || !inPage(c)) return;
      const r = document.createRange(), turned = order(a, b, c, d) > 0;
      if (turned) { r.setStart(c, d); r.setEnd(a, b); } else { r.setStart(a, b); r.setEnd(c, d); }
      choose(r, turned);
    }
    selectAllChildren(n) {
      need(arguments, 1, 'selectAllChildren');
      if (wantsNode(n).nodeType === 10) fail('InvalidNodeTypeError', 'this has no children');
      if (!inPage(n)) return;
      const r = document.createRange();
      r.setStart(n, 0);
      r.setEnd(n, n.childNodes.length);
      choose(r);
    }
    modify() {}
    deleteFromDocument() { held?.deleteContents(); }
    containsNode(n, part = false) {
      need(arguments, 1, 'containsNode');
      if (!held || !inPage(wantsNode(n))) return false;
      const up = n.parentNode;
      if (!up) return false;
      const at = [...up.childNodes].indexOf(n);
      const from = order(held.startContainer, held.startOffset, up, part ? at + 1 : at), to = order(held.endContainer, held.endOffset, up, part ? at : at + 1);
      return part ? from < 0 && to > 0 : from <= 0 && to >= 0;
    }
    toString() { return held ? held.toString() : ''; }
  }
  face(Selection);
  const selection = new Selection(KEY);
  visible('getSelection', function getSelection() { return selection; });

  // Who watches sizes and places (Resize Observer, Intersection Observer). Breener asks before each picture.
  const sizing = new Set(), crossing = new Set();
  const boxOf = n => $.box(n) ?? [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
  class ResizeObserverSize {
    #w; #h;
    constructor(key, w, h) { $.illegal(key); this.#w = w; this.#h = h; }
    get inlineSize() { return this.#w; }
    get blockSize() { return this.#h; }
  }
  face(ResizeObserverSize);
  class ResizeObserverEntry {
    #target; #rect; #border; #content; #device;
    constructor(key, target, b) {
      $.illegal(key);
      this.#target = target;
      const [w, h] = inner(target, b);
      this.#rect = new global.DOMRectReadOnly(b[11], b[8], w, h);
      const size = (w, h) => Object.freeze([new ResizeObserverSize(KEY, w, h)]), d = global.devicePixelRatio;
      this.#border = size(b[2], b[3]);
      this.#content = size(w, h);
      this.#device = size(Math.round(w * d), Math.round(h * d));
    }
    get target() { return this.#target; }
    get contentRect() { return this.#rect; }
    get borderBoxSize() { return this.#border; }
    get contentBoxSize() { return this.#content; }
    get devicePixelContentBoxSize() { return this.#device; }
  }
  face(ResizeObserverEntry);
  const inner = (n, b) => b[12] && !(n instanceof global.SVGElement) ? [0, 0] : [Math.max(0, b[2] - b[5] - b[7] - b[9] - b[11]), Math.max(0, b[3] - b[4] - b[6] - b[8] - b[10])];
  const sizeFor = (n, kind, b = boxOf(n)) => {
    if (kind === 'border-box') return [b[2], b[3]];
    const [w, h] = inner(n, b);
    return kind === 'content-box' ? [w, h] : [Math.round(w * global.devicePixelRatio), Math.round(h * global.devicePixelRatio)];
  };
  const isElement = n => { if (!$.isNode(n) || n.nodeType !== 1) throw new TypeError('this is no element'); return n; };
  class ResizeObserver {
    #f; #all = new Map(); #own;
    constructor(f) {
      need(arguments, 1, 'ResizeObserver');
      if (typeof f !== 'function') throw new TypeError('this is no function');
      this.#f = f;
      this.#own = {
        // Those below DEPTH that are another size now: [the element, its depth].
        active: depth => {
          const out = [];
          for (const [n, o] of this.#all) {
            const b = boxOf(n), now = sizeFor(n, o.box, b);
            if (now[0] === o.last[0] && now[1] === o.last[1]) continue;
            let deep = 0;
            for (let p = n; p; p = p.parentNode ?? p.host) deep++;
            out.push({ n, o, b, now, deep });
          }
          return out;
        },
        tell: list => {
          const all = list.map(({ n, o, b, now }) => { o.last = now; return new ResizeObserverEntry(KEY, n, b); });
          try { this.#f.call(this, all, this); } catch (e) { global.reportError(e); }
        },
      };
    }
    observe(n, options = {}) {
      need(arguments, 1, 'observe');
      isElement(n);
      const box = `${options?.box ?? 'content-box'}`;
      if (!['content-box', 'border-box', 'device-pixel-content-box'].includes(box)) throw new TypeError(`${box} is no box`);
      this.#all.delete(n);
      this.#all.set(n, { box, last: [-1, -1] });
      // The first look finds a box without a size too, unless it is zero, as the standard begins with zero.
      this.#all.get(n).last = [0, 0];
      sizing.add(this.#own);
      soon();
    }
    unobserve(n) { need(arguments, 1, 'unobserve'); isElement(n); this.#all.delete(n); if (!this.#all.size) sizing.delete(this.#own); }
    disconnect() { this.#all.clear(); sizing.delete(this.#own); }
  }
  face(ResizeObserver);

  const edge = text => {
    const all = `${text ?? '0px'}`.trim().split(/\s+/).map(t => {
      const m = /^([-+]?(?:\d+\.?\d*|\.\d+))(px|%)$/.exec(t) ?? (/^0$/.test(t) ? ['', 0, 'px'] : null);
      if (!m) fail('SyntaxError', `${t} is no margin`);
      return [+m[1], m[2]];
    });
    if (all.length > 4) fail('SyntaxError', 'too many margins');
    const [a = [0, 'px'], b = a, c = a, d = b] = all;
    return [a, b, c, d];
  };
  const wider = (r, m) => {
    const of = ([v, unit], size) => unit === '%' ? size * v / 100 : v, w = r[2] - r[0], h = r[3] - r[1];
    return [r[0] - of(m[3], w), r[1] - of(m[0], h), r[2] + of(m[1], w), r[3] + of(m[2], h)];
  };
  const meet = (a, b) => [Math.max(a[0], b[0]), Math.max(a[1], b[1]), Math.min(a[2], b[2]), Math.min(a[3], b[3])];
  const rectOf = r => new global.DOMRectReadOnly(r[0], r[1], Math.max(0, r[2] - r[0]), Math.max(0, r[3] - r[1]));
  class IntersectionObserverEntry {
    #v;
    constructor(v) { this.#v = { ...v }; }
    get time() { return this.#v.time; }
    get rootBounds() { return this.#v.rootBounds; }
    get boundingClientRect() { return this.#v.boundingClientRect; }
    get intersectionRect() { return this.#v.intersectionRect; }
    get isIntersecting() { return this.#v.isIntersecting; }
    get intersectionRatio() { return this.#v.intersectionRatio; }
    get target() { return this.#v.target; }
  }
  face(IntersectionObserverEntry);
  const clips = new Map();
  let fresh = 0;
  // Where an element cuts what is in it, or null. Known for one look.
  const clipOf = n => {
    let c = clips.get(n);
    if (c === undefined) {
      const s = global.getComputedStyle(n), b = s.overflowX === 'visible' && s.overflowY === 'visible' ? null : $.box(n);
      c = b && [b[0] + b[7], b[1] + b[4], b[0] + b[2] - b[5], b[1] + b[3] - b[6]];
      clips.set(n, c);
    }
    return c;
  };
  class IntersectionObserver {
    #f; #root; #margin; #scroll; #steps; #all = new Map(); #queue = []; #own; #waits = false;
    constructor(f, options = {}) {
      need(arguments, 1, 'IntersectionObserver');
      if (typeof f !== 'function') throw new TypeError('this is no function');
      const { root = null, rootMargin, scrollMargin, threshold = 0 } = options ?? {};
      if (root !== null && (!$.isNode(root) || root.nodeType !== 1 && root.nodeType !== 9)) throw new TypeError('the root is no element');
      this.#f = f;
      this.#root = root;
      this.#margin = edge(rootMargin);
      this.#scroll = edge(scrollMargin);
      const steps = (typeof threshold === 'object' ? [...threshold] : [threshold]).map(Number);
      if (steps.some(n => !(n >= 0 && n <= 1))) throw steps.some(n => !isFinite(n)) ? new TypeError('this is no number') : new RangeError('a threshold is from 0 to 1');
      this.#steps = steps.length ? steps.sort((a, b) => a - b) : [0];
      this.#own = time => this.#look(time);
    }
    #look(time) {
      const top = this.#root && this.#root.nodeType === 1 ? this.#root : null;
      let root;
      if (top) {
        const b = boxOf(top), c = clipOf(top);
        root = c ?? [b[0], b[1], b[0] + b[2], b[1] + b[3]];
      } else root = [0, 0, global.document.documentElement?.clientWidth || global.innerWidth, global.innerHeight];
      root = wider(root, this.#margin);
      for (const [n, last] of this.#all) {
        const b = n.isConnected ? $.box(n) : null;
        let area = b ? [b[0], b[1], b[0] + b[2], b[1] + b[3]] : [0, 0, 0, 0], seen = area, on = !!b && (!top || top !== n && top.contains(n));
        if (on) {
          for (let p = n.assignedSlot ?? n.parentNode; p && p !== top; p = p.assignedSlot ?? p.parentNode ?? p.host) {
            if (p.nodeType !== 1 || p === document.documentElement || p === document.body) continue;
            const c = clipOf(p);
            if (c) seen = meet(seen, wider(c, this.#scroll));
          }
          seen = meet(seen, root);
          on = seen[2] >= seen[0] && seen[3] >= seen[1];
        }
        if (!on) seen = [0, 0, 0, 0];
        const size = r => Math.max(0, r[2] - r[0]) * Math.max(0, r[3] - r[1]), whole = size(area);
        const ratio = on ? whole ? Math.min(1, size(seen) / whole) : 1 : 0;
        let at = on ? this.#steps.findIndex(t => t > ratio) : 0;
        if (at < 0) at = this.#steps.length;
        if (at === last.at && on === last.on) continue;
        last.at = at;
        last.on = on;
        this.#queue.push(new IntersectionObserverEntry({
          time, target: n, rootBounds: rectOf(root), boundingClientRect: rectOf(area), intersectionRect: rectOf(seen), isIntersecting: on, intersectionRatio: ratio,
        }));
      }
      if (this.#queue.length && !this.#waits) {
        this.#waits = true;
        $.task(() => {
          this.#waits = false;
          const all = this.takeRecords();
          if (all.length) this.#f.call(this, all, this);
        });
      }
    }
    get root() { return this.#root; }
    get rootMargin() { return this.#margin.map(m => m.join('')).join(' '); }
    get scrollMargin() { return this.#scroll.map(m => m.join('')).join(' '); }
    get thresholds() { return Object.freeze([...this.#steps]); }
    observe(n) {
      need(arguments, 1, 'observe');
      if (this.#all.has(isElement(n))) return;
      this.#all.set(n, { at: -1, on: false });
      crossing.add(this.#own);
      soon();
    }
    unobserve(n) { need(arguments, 1, 'unobserve'); this.#all.delete(isElement(n)); if (!this.#all.size) crossing.delete(this.#own); }
    disconnect() { this.#all.clear(); crossing.delete(this.#own); }
    takeRecords() { const all = this.#queue; this.#queue = []; return all; }
  }
  face(IntersectionObserver);
  let depth = 0;
  $.store('sizes', round => {
    let told = false;
    if (round === 0) {
      depth = 0;
      for (const m of medias) told = lookAgain(KEY, m) || told;
    }
    const all = [];
    let least = Infinity, left = false;
    for (const o of sizing) {
      const active = o.active(), now = active.filter(a => a.deep > depth);
      left ||= now.length < active.length;
      if (now.length) all.push([o, now]);
    }
    for (const [o, list] of all) {
      for (const a of list) least = Math.min(least, a.deep);
      o.tell(list);
    }
    if (all.length) {
      depth = least;
      return true;
    }
    if (left && round > 0) {
      $.tell(global, 'error', global.ErrorEvent, { message: 'ResizeObserver loop completed with undelivered notifications.' });
      soon();
    }
    if (crossing.size && !told) {
      const time = $.now();
      clips.clear();
      for (const look of crossing) look(time);
      clips.clear();
    }
    return told;
  });

  // Fonts that scripts ask for (CSS Font Loading). Those of the sheets come by themselves.
  class FontFace {
    #family; #source; #all; #done = Promise.withResolvers(); #state = 'unloaded';
    constructor(family, source, all = {}) { need(arguments, 2, 'FontFace'); this.#family = `${family}`; this.#source = source; this.#all = { ...all }; this.#done.promise.catch(nothing); }
    get family() { return this.#family; }
    set family(v) { this.#family = `${v}`; }
    get status() { return this.#state; }
    get loaded() { return this.#done.promise; }
    load() {
      if (this.#state === 'unloaded') {
        this.#state = 'loaded';
        this.#done.resolve(this);
      }
      return this.#done.promise;
    }
    static text(key, f) {
      $.illegal(key);
      let src = f.#source;
      if (typeof src !== 'string') src = `url(data:font/otf;base64,${$.base64(src)})`;
      const names = { style: 'font-style', weight: 'font-weight', stretch: 'font-stretch', unicodeRange: 'unicode-range', display: 'font-display' };
      return `@font-face { font-family: ${JSON.stringify(f.#family.replace(/^["']|["']$/g, ''))}; src: ${src}; ${Object.keys(names).filter(k => k in f.#all).map(k => `${names[k]}: ${f.#all[k]};`).join(' ')} }`;
    }
  }
  for (const key of ['style', 'weight', 'stretch', 'unicodeRange', 'display']) {
    const values = new WeakMap(), usual = { unicodeRange: 'U+0-10FFFF', display: 'auto' }[key] ?? 'normal';
    defineProperty(FontFace.prototype, key, { get() { return values.get(this) ?? usual; }, set(v) { values.set(this, `${v}`); }, configurable: true });
  }
  const textOfFont = FontFace.text;
  delete FontFace.text;
  face(FontFace);
  let fontSheet = null;
  const ready = new Promise(done => document.readyState === 'complete' ? done() : global.addEventListener('load', () => done(), { once: true })).then(() => fonts);
  class FontFaceSet extends Target {
    #all = new Set();
    constructor(key) { $.illegal(key); super(); }
    get ready() { return ready; }
    get status() { return document.readyState === 'complete' ? 'loaded' : 'loading'; }
    get size() { return this.#all.size; }
    check() { return true; }
    async load() { return []; }
    add(f) { this.#all.add(f); this.#show(); return this; }
    delete(f) { const had = this.#all.delete(f); this.#show(); return had; }
    clear() { this.#all.clear(); this.#show(); }
    has(f) { return this.#all.has(f); }
    forEach(f, me) { for (const one of this.#all) f.call(me, one, one, this); }
    values() { return this.#all.values(); }
    keys() { return this.#all.values(); }
    entries() { return this.#all.entries(); }
    [Symbol.iterator]() { return this.#all.values(); }
    #show() {
      if (!fontSheet) fontSheet = $.ownSheet();
      fontSheet([...this.#all].map(f => textOfFont(KEY, f)).join('\n'));
    }
  }
  face(FontFaceSet);
  handlers(FontFaceSet, ['loading', 'loadingdone', 'loadingerror']);
  const fonts = new FontFaceSet(KEY);

  // Sound and pictures that move: nothing can play them yet, and they say so (HTML, section 4.8.11).
  const medium = new WeakMap(), playing = n => { if (!medium.has(n)) medium.set(n, { volume: 1, muted: null, rate: 1, usual: 1, at: 0, pitch: true, src: null }); return medium.get(n); };
  const NO_TIMES = { length: 0, start() { fail('IndexSizeError', 'there is none'); }, end() { fail('IndexSizeError', 'there is none'); } };
  const list = () => Object.assign(new Target(), { length: 0, getTrackById: () => null, [Symbol.iterator]: function* () {} });
  add('HTMLMediaElement', {
    get error() { return null; },
    get srcObject() { return playing(this).src; },
    set srcObject(v) { playing(this).src = v; },
    get currentSrc() { return ''; },
    get networkState() { return this.hasAttribute('src') ? 3 : 0; },
    get readyState() { return 0; },
    get buffered() { return NO_TIMES; },
    get played() { return NO_TIMES; },
    get seekable() { return NO_TIMES; },
    get seeking() { return false; },
    get ended() { return false; },
    get paused() { return true; },
    get duration() { return NaN; },
    get currentTime() { return playing(this).at; },
    set currentTime(v) { playing(this).at = +v; },
    get volume() { return playing(this).volume; },
    set volume(v) { v = +v; if (!(v >= 0 && v <= 1)) fail('IndexSizeError', 'the volume is from 0 to 1'); playing(this).volume = v; },
    get muted() { return playing(this).muted ?? this.hasAttribute('muted'); },
    set muted(v) { playing(this).muted = !!v; },
    get playbackRate() { return playing(this).rate; },
    set playbackRate(v) { playing(this).rate = +v; },
    get defaultPlaybackRate() { return playing(this).usual; },
    set defaultPlaybackRate(v) { playing(this).usual = +v; },
    get preservesPitch() { return playing(this).pitch; },
    set preservesPitch(v) { playing(this).pitch = !!v; },
    get audioTracks() { return playing(this).audio ??= list(); },
    get videoTracks() { return playing(this).video ??= list(); },
    get textTracks() { return playing(this).text ??= list(); },
    addTextTrack(kind, label = '', language = '') { return Object.assign(new Target(), { kind, label, language, mode: 'hidden', cues: [], addCue() {}, removeCue() {} }); },
    load() {},
    canPlayType() { return ''; },
    fastSeek(v) { playing(this).at = +v; },
    pause() {},
    play() { return Promise.reject(new DOMException('this cannot be played yet', 'NotSupportedError')); },
  });
  add('HTMLVideoElement', { get videoWidth() { return 0; }, get videoHeight() { return 0; } });
  const side = (name, usual) => ({
    get [name]() { const n = parseInt(this.getAttribute(name), 10); return n >= 0 ? n : usual; },
    set [name](v) { v >>>= 0; this.setAttribute(name, v > 0x7FFFFFFF ? usual : v); },
  });
  add('HTMLCanvasElement', side('width', 300));
  add('HTMLCanvasElement', side('height', 150));
  add('HTMLCanvasElement', {
    getContext() { need(arguments, 1, 'getContext'); return null; },
    toDataURL() { return 'data:,'; },
    toBlob(f) { need(arguments, 1, 'toBlob'); $.task(() => f(null)); },
  });
  add('HTMLImageElement', {
    decode() {
      return new Promise((done, bad) => {
        const end = () => this.naturalWidth ? done() : bad(new DOMException('the picture cannot be read', 'EncodingError'));
        if (this.complete) return end();
        this.addEventListener('load', end, { once: true });
        this.addEventListener('error', end, { once: true });
      });
    },
  });
  for (const name of ['HTMLFrameElement', 'HTMLIFrameElement', 'HTMLObjectElement']) add(name, { get contentDocument() { return null; }, get contentWindow() { return null; } });
  const level = (name, usual) => ({
    get [name]() { const n = parseFloat(this.getAttribute(name)), min = this.min, max = this.max; return Math.min(max, Math.max(min, isNaN(n) ? usual(this) : n)); },
    set [name](v) { this.setAttribute(name, +v); },
  });
  add('HTMLMeterElement', level('low', m => m.min));
  add('HTMLMeterElement', level('high', m => m.max));
  add('HTMLMeterElement', level('optimum', m => (m.min + m.max) / 2));
  add('HTMLInputElement', {
    get valueAsDate() { const n = this.valueAsNumber; return ['date', 'month', 'week', 'time'].includes(this.type) && !isNaN(n) ? new Date(n) : null; },
    set valueAsDate(v) { if (!['date', 'month', 'week', 'time'].includes(this.type)) fail('InvalidStateError', 'this field has no date'); if (v === null) this.value = ''; else this.valueAsNumber = v.getTime(); },
    get type() { return typeOf.call(this); },
    set type(v) { this.setAttribute('type', v); },
    showPicker() {},
    get autocomplete() { return this.getAttribute('autocomplete') ?? ''; },
    set autocomplete(v) { this.setAttribute('autocomplete', v); },
  });
  function typeOf() { const t = (this.getAttribute('type') ?? '').toLowerCase(); return TYPES.includes(t) ? t : 'text'; }
  const TYPES = 'hidden text search tel url email password date month week time datetime-local number range color checkbox radio file submit image reset button'.split(' ');
  for (const name of ['Select', 'TextArea']) {
    add(`HTML${name}Element`, { get autocomplete() { return this.getAttribute('autocomplete') ?? ''; }, set autocomplete(v) { this.setAttribute('autocomplete', v); } });
  }
  add('HTMLSelectElement', { showPicker() {} });
  add('HTMLElement', {
    get dir() { const v = (this.getAttribute('dir') ?? '').toLowerCase(); return ['ltr', 'rtl', 'auto'].includes(v) ? v : ''; },
    set dir(v) { this.setAttribute('dir', v); },
    get writingSuggestions() { return 'true'; },
    get autocorrect() { return true; },
  });
  add('HTMLScriptElement', { get innerText() { return this.textContent; }, set innerText(v) { this.textContent = v; } });

  // Parts of an address on a link.
  for (const face of ['HTMLAnchorElement', 'HTMLAreaElement']) {
    for (const key of ['protocol', 'username', 'password', 'host', 'hostname', 'port', 'pathname', 'search', 'hash']) {
      const p = getOwnPropertyDescriptor(global[face].prototype, key);
      if (!p || p.set) continue;
      p.set = { set [key](v) { const u = $.setUrl(this.href, key, scalar(v)); if (u) this.setAttribute('href', u[0]); } }.__lookupSetter__(key);
      defineProperty(global[face].prototype, key, p);
    }
  }

  // Movement that scripts begin (Web Animations). Nothing is drawn in between: the end is there at once.
  class AnimationTimeline { constructor(key) { $.illegal(key); } get currentTime() { return $.now(); } }
  face(AnimationTimeline);
  class DocumentTimeline extends AnimationTimeline {}
  face(DocumentTimeline);
  const timeline = new DocumentTimeline(KEY);
  class KeyframeEffect {
    #target; #frames; #times;
    constructor(target, frames, options) { this.#target = target; this.#frames = framesOf(frames); this.#times = typeof options === 'number' ? { duration: options } : { ...options }; }
    get target() { return this.#target; }
    getKeyframes() { return this.#frames.map(f => ({ ...f })); }
    getTiming() { return { delay: 0, endDelay: 0, fill: 'auto', iterationStart: 0, iterations: 1, duration: 'auto', direction: 'normal', easing: 'linear', ...this.#times }; }
    getComputedTiming() { const t = this.getTiming(), d = +t.duration || 0; return { ...t, duration: d, activeDuration: d * t.iterations, endTime: t.delay + d * t.iterations + t.endDelay }; }
    updateTiming(t) { Object.assign(this.#times, t); }
  }
  const framesOf = all => {
    if (all == null) return [];
    if (Symbol.iterator in Object(all)) return [...all].map(f => ({ ...f }));
    const out = [];
    for (const key in all) [].concat(all[key]).forEach((v, n, l) => { (out[l.length === 1 ? 1 : n] ??= {})[key] = v; });
    return Array.from(out, f => f ?? {});
  };
  face(KeyframeEffect);
  class Animation extends Target {
    #effect; #state = 'idle'; #start = null; #at = null; #done; #timer = 0;
    id = ''; playbackRate = 1;
    constructor(effect = null) { super(); this.#effect = effect; this.#fresh(); }
    #fresh() { this.#done = Promise.withResolvers(); this.#done.promise.catch(nothing); }
    get effect() { return this.#effect; }
    get timeline() { return timeline; }
    get playState() { return this.#state; }
    get pending() { return false; }
    get ready() { return Promise.resolve(this); }
    get finished() { return this.#done.promise; }
    get startTime() { return this.#start; }
    get replaceState() { return 'active'; }
    get currentTime() { return this.#state === 'running' ? ($.now() - this.#start) * this.playbackRate : this.#at; }
    set currentTime(v) { this.#at = v; if (this.#state === 'running') this.#start = $.now() - v / (this.playbackRate || 1); }
    play() {
      if (this.#state === 'running') return;
      if (this.#state === 'finished') this.#fresh();
      const length = this.#effect?.getComputedTiming().endTime ?? 0, from = this.#state === 'paused' ? this.#at ?? 0 : 0;
      this.#state = 'running';
      this.#start = $.now() - from;
      if (isFinite(length)) this.#timer = later(() => this.finish(), Math.max(0, length - from) / (Math.abs(this.playbackRate) || 1));
    }
    pause() { global.clearTimeout(this.#timer); this.#at = this.currentTime ?? 0; this.#state = 'paused'; }
    reverse() { this.#state = 'idle'; this.play(); }
    updatePlaybackRate(v) { this.playbackRate = v; }
    finish() {
      global.clearTimeout(this.#timer);
      this.#at = this.#effect?.getComputedTiming().endTime ?? 0;
      this.#state = 'finished';
      if (['forwards', 'both'].includes(this.#effect?.getTiming().fill)) this.commitStyles();
      this.#done.resolve(this);
      $.tell(this, 'finish', global.Event);
    }
    commitStyles() {
      const last = this.#effect?.getKeyframes().at(-1) ?? {}, n = this.#effect?.target;
      if (n?.style) for (const key in last) if (!['offset', 'easing', 'composite', 'computedOffset'].includes(key)) key.startsWith('--') ? n.style.setProperty(key, last[key]) : n.style[key] = last[key];
    }
    persist() {}
    cancel() {
      global.clearTimeout(this.#timer);
      const was = this.#state;
      this.#state = 'idle';
      this.#at = this.#start = null;
      if (was === 'idle') return;
      this.#done.reject(new DOMException('the movement was ended', 'AbortError'));
      this.#fresh();
      $.tell(this, 'cancel', global.Event);
    }
  }
  face(Animation);
  handlers(Animation, ['finish', 'cancel', 'remove']);
  add('Element', {
    animate(frames, options) {
      need(arguments, 1, 'animate');
      const a = new Animation(new KeyframeEffect(this, frames, options));
      if (typeof options === 'object' && options?.id) a.id = `${options.id}`;
      a.play();
      return a;
    },
    getAnimations() { return []; },
  });
})
