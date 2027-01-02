(function ($) {
  'use strict';
  // What the other parts share. The functions of the language are taken before a page can change them.
  const { defineProperty, getOwnPropertyDescriptor, getOwnPropertyNames, setPrototypeOf, getPrototypeOf, create, freeze } = Object;
  const global = globalThis;
  $.global = global;

  // A class as an interface: its members can be seen, it has a tag, and it is a name of the window.
  $.face = (make, name = make.name, hidden = false) => {
    for (const o of [make.prototype, make]) {
      for (const key of getOwnPropertyNames(o)) {
        if (key === 'constructor' || o === make && ['length', 'name', 'prototype'].includes(key)) continue;
        const p = getOwnPropertyDescriptor(o, key);
        p.enumerable = true;
        defineProperty(o, key, p);
      }
    }
    defineProperty(make.prototype, Symbol.toStringTag, { value: name, configurable: true });
    if (!hidden) defineProperty(global, name, { value: make, writable: true, configurable: true });
    return make;
  };
  // More members for an interface that is there already.
  $.add = (name, all) => {
    const proto = global[name].prototype;
    for (const key of Object.keys(all)) defineProperty(proto, key, getOwnPropertyDescriptor(all, key));
  };
  $.constants = (make, all) => {
    for (const key in all) {
      const p = { value: all[key], enumerable: true };
      defineProperty(make, key, p);
      defineProperty(make.prototype, key, p);
    }
  };
  // `onname` of a class whose objects hear events.
  $.handlers = (make, names) => {
    for (const name of names) {
      defineProperty(make.prototype, 'on' + name, {
        get() { return $.handler(this, name); },
        set(f) { $.setHandler(this, name, f); },
        enumerable: true, configurable: true,
      });
    }
  };
  const need = $.need = (args, n, what) => {
    if (args.length < n) throw new TypeError(`${what} needs ${n} argument${n === 1 ? '' : 's'}, and ${args.length} came`);
  };
  const scalar = $.scalar = text => `${text}`.toWellFormed();
  const KEY = $.KEY = Symbol('own');
  $.illegal = key => { if (key !== KEY) throw new TypeError('Illegal constructor'); };

  // Exceptions of the DOM (Web IDL, section 2.8.1).
  const CODES = {
    IndexSizeError: 1, HierarchyRequestError: 3, WrongDocumentError: 4, InvalidCharacterError: 5, NoModificationAllowedError: 7, NotFoundError: 8,
    NotSupportedError: 9, InUseAttributeError: 10, InvalidStateError: 11, SyntaxError: 12, InvalidModificationError: 13, NamespaceError: 14,
    InvalidAccessError: 15, TypeMismatchError: 17, SecurityError: 18, NetworkError: 19, AbortError: 20, URLMismatchError: 21, QuotaExceededError: 22,
    TimeoutError: 23, InvalidNodeTypeError: 24, DataCloneError: 25,
  };
  class DOMException {
    #name;
    #message;
    constructor(message = '', name = 'Error') {
      this.#message = scalar(message);
      this.#name = scalar(typeof name === 'object' && name ? name.name ?? 'Error' : name);
      $.trace(this, this.#name, this.#message);
      if (typeof name === 'object' && name && 'cause' in name) defineProperty(this, 'cause', { value: name.cause, writable: true, configurable: true });
    }
    get name() { return this.#name; }
    get message() { return this.#message; }
    get code() { return CODES[this.#name] ?? 0; }
  }
  setPrototypeOf(DOMException.prototype, Error.prototype);
  $.face(DOMException);
  $.constants(DOMException, {
    INDEX_SIZE_ERR: 1, DOMSTRING_SIZE_ERR: 2, HIERARCHY_REQUEST_ERR: 3, WRONG_DOCUMENT_ERR: 4, INVALID_CHARACTER_ERR: 5, NO_DATA_ALLOWED_ERR: 6,
    NO_MODIFICATION_ALLOWED_ERR: 7, NOT_FOUND_ERR: 8, NOT_SUPPORTED_ERR: 9, INUSE_ATTRIBUTE_ERR: 10, INVALID_STATE_ERR: 11, SYNTAX_ERR: 12,
    INVALID_MODIFICATION_ERR: 13, NAMESPACE_ERR: 14, INVALID_ACCESS_ERR: 15, VALIDATION_ERR: 16, TYPE_MISMATCH_ERR: 17, SECURITY_ERR: 18,
    NETWORK_ERR: 19, ABORT_ERR: 20, URL_MISMATCH_ERR: 21, QUOTA_EXCEEDED_ERR: 22, TIMEOUT_ERR: 23, INVALID_NODE_TYPE_ERR: 24, DATA_CLONE_ERR: 25,
  });
  $.DOMException = DOMException;
  $.store('DOMException', DOMException);

  // The function of a handler that the markup has as a text (HTML, section 8.1.8.1).
  $.store('handler', (kind, text, node, form, isWindow) => {
    const args = isWindow && kind === 'error' ? 'event, source, lineno, colno, error' : 'event';
    const name = 'on' + kind;
    // The text has to be a body by itself, and not end it.
    new Function(args, text + '\n');
    const around = isWindow ? '' : 'with (this.d) with (this.f || {}) with (this.n) ';
    return new Function(`${around}return function ${name}(${args}) {\n${text}\n}`).call(isWindow ? undefined : { d: node.ownerDocument, f: form, n: node });
  });

  // A map of imports as a flat list: the scope, the name, and the address.
  $.store('importMap', text => {
    const map = JSON.parse(text), out = [];
    const add = (scope, all) => {
      for (const key in all) if (typeof all[key] === 'string') out.push(scope, key, all[key]);
    };
    add('', map.imports);
    for (const scope in map.scopes) add(scope, map.scopes[scope]);
    return out;
  });

  // Objects that hear events and are written here.
  const Target = global.EventTarget;
  $.reTarget = make => { setPrototypeOf(make.prototype, Target.prototype); setPrototypeOf(make, Target); return make; };
  const make = (type, face = Event, init = {}) => new face(type, init);
  $.tell = (target, type, face, init) => $.fire(target, make(type, face, init));

  // AbortController and AbortSignal (DOM, section 3).
  const signals = new WeakMap();
  class AbortSignal extends Target {
    constructor(key) {
      $.illegal(key);
      super();
      signals.set(this, { aborted: false, reason: undefined, ends: new Set(), follow: new Set() });
    }
    static abort(reason) {
      const s = new AbortSignal(KEY), own = signals.get(s);
      own.aborted = true;
      own.reason = reason === undefined ? new DOMException('the operation was aborted', 'AbortError') : reason;
      return s;
    }
    static timeout(ms) {
      need(arguments, 1, 'timeout');
      const s = new AbortSignal(KEY);
      setTimeout(() => stop(s, new DOMException('the time is over', 'TimeoutError')), ms);
      return s;
    }
    static any(all) {
      const s = new AbortSignal(KEY), own = signals.get(s);
      const list = [...all];
      for (const one of list) if (!signals.has(one)) throw new TypeError('this is no AbortSignal');
      const first = list.find(one => one.aborted);
      if (first) {
        own.aborted = true;
        own.reason = first.reason;
        return s;
      }
      for (const one of list) signals.get(one).follow.add(s);
      return s;
    }
    get aborted() { return signals.get(this).aborted; }
    get reason() { return signals.get(this).reason; }
    throwIfAborted() { if (this.aborted) throw this.reason; }
  }
  const stop = (signal, reason) => {
    const own = signals.get(signal);
    if (own.aborted) return;
    own.aborted = true;
    own.reason = reason === undefined ? new DOMException('the operation was aborted', 'AbortError') : reason;
    const follow = [...own.follow].filter(s => !s.aborted);
    for (const s of follow) {
      const o = signals.get(s);
      o.aborted = true;
      o.reason = own.reason;
    }
    for (const s of [signal, ...follow]) {
      const ends = signals.get(s).ends;
      for (const f of [...ends]) f();
      ends.clear();
      $.tell(s, 'abort');
    }
  };
  $.face(AbortSignal);
  $.handlers(AbortSignal, ['abort']);
  class AbortController {
    #signal = new AbortSignal(KEY);
    get signal() { return this.#signal; }
    abort(reason) { stop(this.#signal, reason); }
  }
  $.face(AbortController);
  $.onAbort = (signal, f) => {
    const own = signals.get(signal);
    if (!own) throw new TypeError('this is no AbortSignal');
    own.ends.add(f);
    return () => own.ends.delete(f);
  };
  $.isSignal = s => signals.has(s);
  $.store('onAbort', $.onAbort);

  // Rectangles (Geometry Interfaces).
  const num = v => v === undefined ? 0 : +v;
  class DOMRectReadOnly {
    _x; _y; _w; _h;
    constructor(x, y, width, height) {
      for (const [key, v] of [['_x', x], ['_y', y], ['_w', width], ['_h', height]]) defineProperty(this, key, { value: num(v), writable: true, enumerable: false });
    }
    static fromRect(r = {}) { return new this(r.x, r.y, r.width, r.height); }
    get x() { return this._x; }
    get y() { return this._y; }
    get width() { return this._w; }
    get height() { return this._h; }
    get top() { return Math.min(this._y, this._y + this._h); }
    get bottom() { return Math.max(this._y, this._y + this._h); }
    get left() { return Math.min(this._x, this._x + this._w); }
    get right() { return Math.max(this._x, this._x + this._w); }
    toJSON() {
      const { x, y, width, height, top, right, bottom, left } = this;
      return { x, y, width, height, top, right, bottom, left };
    }
  }
  $.face(DOMRectReadOnly);
  class DOMRect extends DOMRectReadOnly {
    get x() { return this._x; }
    set x(v) { this._x = +v; }
    get y() { return this._y; }
    set y(v) { this._y = +v; }
    get width() { return this._w; }
    set width(v) { this._w = +v; }
    get height() { return this._h; }
    set height(v) { this._h = +v; }
  }
  $.face(DOMRect);
  class DOMRectList {
    constructor(key, all) {
      $.illegal(key);
      all.forEach((r, n) => { this[n] = r; });
      defineProperty(this, '_n', { value: all.length });
    }
    get length() { return this._n; }
    item(n) { return this[n >>> 0] ?? null; }
    [Symbol.iterator]() { return Array.prototype.values.call(this); }
  }
  $.face(DOMRectList);
  $.store('rect', (x, y, w, h) => new DOMRect(x, y, w, h));
  $.store('rectList', all => new DOMRectList(KEY, all));
  class DOMPointReadOnly {
    constructor(x, y, z, w) { this._p = [num(x), num(y), num(z), w === undefined ? 1 : +w]; defineProperty(this, '_p', { enumerable: false }); }
    static fromPoint(p = {}) { return new this(p.x, p.y, p.z, p.w); }
    get x() { return this._p[0]; }
    get y() { return this._p[1]; }
    get z() { return this._p[2]; }
    get w() { return this._p[3]; }
    toJSON() { return { x: this.x, y: this.y, z: this.z, w: this.w }; }
  }
  $.face(DOMPointReadOnly);
  class DOMPoint extends DOMPointReadOnly {
    get x() { return this._p[0]; }
    set x(v) { this._p[0] = +v; }
    get y() { return this._p[1]; }
    set y(v) { this._p[1] = +v; }
    get z() { return this._p[2]; }
    set z(v) { this._p[2] = +v; }
    get w() { return this._p[3]; }
    set w(v) { this._p[3] = +v; }
  }
  $.face(DOMPoint);

  // The console, into a file for us (Console, section 2).
  const counts = new Map(), timers = new Map();
  let indent = '';
  const show = (v, deep = 0, seen = []) => {
    if (typeof v === 'string') return deep ? JSON.stringify(v) : v;
    if (typeof v === 'symbol') return v.toString();
    if (typeof v === 'bigint') return v + 'n';
    if (typeof v === 'function') return `function ${v.name || '(without a name)'}`;
    if (v === null || typeof v !== 'object') return String(v);
    try {
      if (v instanceof Error || v instanceof DOMException) return $.describe(v);
      if ($.isNode(v)) return v.nodeType === 1 ? `<${v.localName}${v.id ? '#' + v.id : ''}>` : v.nodeName;
      if (seen.includes(v)) return '[again]';
      if (deep > 2) return Array.isArray(v) ? '[...]' : '{...}';
      const inner = [...seen, v];
      if (Array.isArray(v)) return '[' + v.slice(0, 50).map(x => show(x, deep + 1, inner)).join(', ') + (v.length > 50 ? ', ...' : '') + ']';
      const name = v.constructor?.name;
      const keys = Object.keys(v);
      return (name && name !== 'Object' ? name + ' ' : '') + '{' + keys.slice(0, 50).map(k => {
        const p = getOwnPropertyDescriptor(v, k);
        return k + ': ' + (p && 'value' in p ? show(p.value, deep + 1, inner) : '(...)');
      }).join(', ') + '}';
    } catch {
      return '[object]';
    }
  };
  const format = args => {
    let [first, ...rest] = args;
    if (typeof first === 'string' && rest.length) {
      first = first.replace(/%([sdifoOc%])/g, (all, c) => {
        if (c === '%') return '%';
        if (!rest.length) return all;
        const v = rest.shift();
        return c === 'c' ? '' : c === 'd' || c === 'i' ? (typeof v === 'symbol' ? 'NaN' : String(parseInt(v, 10))) : c === 'f' ? String(parseFloat(v)) : show(v);
      });
      return [first, ...rest.map(v => show(v))].join(' ');
    }
    return args.map(v => show(v)).join(' ');
  };
  const say = (level, args) => $.say(`${level}: ${indent}${format(args)}`);
  const console = create({});
  const log = {
    log(...args) { say('log', args); },
    info(...args) { say('info', args); },
    debug(...args) { say('debug', args); },
    warn(...args) { say('warn', args); },
    error(...args) { say('error', args); },
    dir(v) { say('log', [v]); },
    dirxml(...args) { say('log', args); },
    table(v) { say('log', [v]); },
    trace(...args) { say('log', ['Trace', ...args]); },
    assert(ok, ...args) { if (!ok) say('error', ['Assertion failed', ...args]); },
    clear() {},
    count(label = 'default') { counts.set(label, (counts.get(label) ?? 0) + 1); say('log', [`${label}: ${counts.get(label)}`]); },
    countReset(label = 'default') { counts.delete(label); },
    group(...args) { if (args.length) say('log', args); indent += '  '; },
    groupCollapsed(...args) { this?.group ? log.group(...args) : 0; },
    groupEnd() { indent = indent.slice(2); },
    time(label = 'default') { timers.set(label, $.now()); },
    timeLog(label = 'default', ...args) { say('log', [`${label}: ${($.now() - timers.get(label)).toFixed(1)} ms`, ...args]); },
    timeEnd(label = 'default') { log.timeLog(label); timers.delete(label); },
  };
  for (const key in log) console[key] = log[key];
  defineProperty(console, Symbol.toStringTag, { value: 'console', configurable: true });
  defineProperty(global, 'console', { value: console, writable: true, configurable: true });
  $.show = show;
  freeze(CODES);
  void getPrototypeOf;
})
