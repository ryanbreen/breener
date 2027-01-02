(function ($) {
  'use strict';
  // Workers (HTML, section 10). A worker has an engine of its own, and takes turns with the page. What one sends to the
  // other is a text that names every object once, and a list of buffers.
  const { global, KEY, need, scalar, face, DOMException, reTarget, handlers } = $;
  const { defineProperty, getOwnPropertyDescriptor, getOwnPropertyNames, setPrototypeOf, hasOwn } = Object;
  const { parse, stringify } = JSON;
  const Target = global.EventTarget, Message = global.MessageEvent, Wrong = global.ErrorEvent, Port = global.MessagePort;
  const fail = (name, text) => { throw new DOMException(text, name); };
  const tag = getOwnPropertyDescriptor(Object.getPrototypeOf(Uint8Array).prototype, Symbol.toStringTag).get;
  const kindOf = v => {
    for (const name of ['File', 'Blob', 'Map', 'Set', 'Date', 'RegExp', 'ArrayBuffer', 'DataView', 'Number', 'String', 'Boolean', 'BigInt', 'DOMException', 'DOMPoint', 'DOMRect', 'ImageData']) if (v instanceof makers[name]) return name;
    return Array.isArray(v) ? 'Array' : tag.call(v) ?? (Error.isError(v) ? 'Error' : 'Object');
  };
  const makers = {};
  for (const name of getOwnPropertyNames(global)) {
    const p = getOwnPropertyDescriptor(global, name);
    if (typeof p.value === 'function' && /^[A-Z]/.test(name)) makers[name] = p.value;
  }

  const pack = (value, list) => {
    for (const one of list) if (one instanceof Port) fail('DataCloneError', 'a port cannot go to a worker yet');
    const nodes = [], buffers = [], seen = new Map(), left = [];
    // A number is the place of an object, and a list is a value that JSON has no word for.
    const slot = v => {
      if (v === undefined) return [0];
      if (typeof v === 'number') return Number.isFinite(v) && !Object.is(v, -0) ? [1, v] : [1, Object.is(v, -0) ? '-0' : `${v}`];
      if (typeof v === 'bigint') return [2, `${v}`];
      if (v === null || typeof v !== 'object') return v;
      let at = seen.get(v);
      if (at === undefined) {
        at = nodes.push(null) - 1;
        seen.set(v, at);
        left.push(v);
      }
      return at;
    };
    const fields = v => { const out = []; for (const key of Object.keys(v)) out.push(key, slot(v[key])); return out; };
    const buffer = b => buffers.push(b) - 1;
    const top = slot($.clone(value, list).value);
    while (left.length) {
      const v = left.pop(), kind = kindOf(v), put = (...all) => { nodes[seen.get(v)] = [kind, ...all]; };
      switch (kind) {
        case 'Object': put(fields(v)); break;
        case 'Array': put(fields(v), v.length); break;
        case 'Map': put([...v].map(([a, b]) => [slot(a), slot(b)])); break;
        case 'Set': put([...v].map(slot)); break;
        case 'Date': put(slot(v.getTime())); break;
        case 'RegExp': put(v.source, v.flags); break;
        case 'Number': case 'String': case 'Boolean': case 'BigInt': put(slot(v.valueOf())); break;
        case 'ArrayBuffer': put(buffer(v)); break;
        case 'File': put(buffer($.bytesOf(v)), v.type, v.name, v.lastModified); break;
        case 'Blob': put(buffer($.bytesOf(v)), v.type); break;
        case 'DOMException': put(v.message, v.name); break;
        case 'ImageData': put(slot(v.data), v.width, v.height); break;
        case 'DOMPoint': put(slot(v.x), slot(v.y), slot(v.z), slot(v.w)); break;
        case 'DOMRect': put(slot(v.x), slot(v.y), slot(v.width), slot(v.height)); break;
        case 'Error': put(v.name, `${v.message}`, `${v.stack ?? ''}`, slot(v.cause)); break;
        default: put(slot(v.buffer), v.byteOffset, kind === 'DataView' ? v.byteLength : v.length);
      }
    }
    return [stringify([top, nodes]), buffers];
  };
  const unpack = (text, buffers) => {
    const [top, nodes] = parse(text), done = [];
    const value = s => typeof s === 'number' ? make(s) : !Array.isArray(s) ? s : s[0] === 0 ? undefined : s[0] === 1 ? +s[1] : BigInt(s[1]);
    const later = [];
    const make = at => {
      if (at in done) return done[at];
      const [kind, a, b, c, d] = nodes[at], M = makers[kind];
      let out;
      switch (kind) {
        case 'Object': out = {}; later.push([out, a]); break;
        case 'Array': out = new Array(b); later.push([out, a]); break;
        case 'Map': out = new M(); later.push(() => { for (const [k, v] of a) out.set(value(k), value(v)); }); break;
        case 'Set': out = new M(); later.push(() => { for (const v of a) out.add(value(v)); }); break;
        case 'Number': case 'String': case 'Boolean': case 'Date': out = new M(value(a)); break;
        case 'BigInt': out = Object(value(a)); break;
        case 'RegExp': case 'DOMException': out = new M(a, b); break;
        case 'ArrayBuffer': out = buffers[a]; break;
        case 'File': out = new M([buffers[a]], c, { type: b, lastModified: d }); break;
        case 'Blob': out = new M([buffers[a]], { type: b }); break;
        case 'ImageData': out = new M(make(a), b, c); break;
        case 'DOMPoint': case 'DOMRect': out = new M(value(a), value(b), value(c), value(d)); break;
        case 'Error':
          out = new (makers[a] ?? Error)(b);
          defineProperty(out, 'stack', { value: c, writable: true, configurable: true });
          later.push(() => { const cause = value(d); if (cause !== undefined) defineProperty(out, 'cause', { value: cause, writable: true, configurable: true }); });
          break;
        default: out = new M(make(a), b, c);
      }
      return done[at] = out;
    };
    const out = value(top);
    while (later.length) {
      const next = later.pop();
      if (typeof next === 'function') next();
      else for (let i = 0; i < next[1].length; i += 2) defineProperty(next[0], next[1][i], { value: value(next[1][i + 1]), writable: true, enumerable: true, configurable: true });
    }
    return out;
  };
  const listOf = options => Array.isArray(options) || options && Symbol.iterator in options ? [...options] : [...options?.transfer ?? []];
  const isScript = type => /^(text|application)\/(x-)?(javascript|ecmascript|jscript|livescript)\b/i.test(type);
  const problem = (a, url) => {
    if (a.error || !(a.status >= 200 && a.status < 300)) return `${url} did not come: ${a.error ?? a.status}`;
    const type = a.headers.find(h => h[0].toLowerCase() === 'content-type')?.[1] ?? '';
    return /^https?:/i.test(url) && !isScript(type) ? `${url} is no script, but ${type || 'of no kind'}` : null;
  };
  const textOf = a => $.decode(a.bytes, 'utf-8').replace(/^\uFEFF/, '');

  if ($.workerName() === null) {
    const all = new WeakMap(), byId = new Map();
    class Worker extends Target {
      constructor(address, options = {}) {
        need(arguments, 1, 'Worker');
        super();
        const type = options?.type === undefined ? 'classic' : `${options.type}`, name = options?.name === undefined ? '' : scalar(options.name);
        if (type !== 'classic' && type !== 'module') throw new TypeError(`${type} is no kind of a worker`);
        const u = $.url(scalar(address), document.baseURI);
        if (!u) fail('SyntaxError', `${address} is no address`);
        if (/^https?:/.test(u[1]) && u[10] !== global.origin || !/^(https?|blob|data|file):/.test(u[1])) fail('SecurityError', 'a worker has to come from the same origin');
        const own = { id: 0, gone: false, queue: [] };
        all.set(this, own);
        const wrong = () => { if (!own.gone) $.tell(this, 'error', Event, { cancelable: true }); };
        if ($.refuses(u[0], 'worker')) {
          $.say(`error: the page's policy does not allow the worker ${u[0]}`);
          $.task(wrong);
          return;
        }
        $.ask('GET', u[0], [], null, 'same-origin', 'same-origin', 'follow', ['', ''], a => {
          if (own.gone) return;
          const bad = problem(a, u[0]);
          if (bad) { $.say(`error: the worker ${bad}`); return wrong(); }
          own.id = $.startWorker(a.url || u[0], textOf(a), name, type === 'module');
          if (!own.id) { $.say('error: the page has too many workers'); return wrong(); }
          byId.set(own.id, this);
          for (const m of own.queue) $.send(own.id, ...m);
          own.queue = [];
        });
      }
      postMessage(message, options) {
        need(arguments, 1, 'postMessage');
        const own = all.get(this), m = pack(message, listOf(options));
        if (own.gone) return;
        if (own.id) $.send(own.id, ...m); else own.queue.push(m);
      }
      terminate() {
        const own = all.get(this);
        own.gone = true;
        if (own.id) { $.endWorker(own.id); byId.delete(own.id); }
      }
    }
    face(Worker);
    handlers(Worker, ['message', 'messageerror', 'error']);
    $.store('mail', (from, text, buffers) => {
      const w = byId.get(from);
      if (w) $.tell(w, 'message', Message, { data: unpack(text, buffers) });
    });
    $.store('workerFailed', (from, message, filename, lineno, colno) => {
      const w = byId.get(from);
      if (w && $.tell(w, 'error', Wrong, { message, filename, lineno, colno, cancelable: true })) $.say(`error: in a worker: ${message} at ${filename}:${lineno}:${colno}`);
    });
    $.store('workerOver', from => byId.delete(from));
    return;
  }

  // From here on this is the library of a worker. What belongs to a document goes, and the rest keeps its place.
  const keep = new Set([...$.language, ...`EventTarget Event CustomEvent MessageEvent ErrorEvent CloseEvent ProgressEvent PromiseRejectionEvent AbortController AbortSignal
    DOMException URL URLSearchParams TextEncoder TextDecoder TextEncoderStream TextDecoderStream Blob File FileReader FileList FormData Headers Request Response fetch
    XMLHttpRequest XMLHttpRequestEventTarget XMLHttpRequestUpload ReadableStream ReadableStreamDefaultReader ReadableStreamBYOBReader ReadableStreamDefaultController
    ReadableByteStreamController ReadableStreamBYOBRequest WritableStream WritableStreamDefaultWriter WritableStreamDefaultController TransformStream
    TransformStreamDefaultController ByteLengthQueuingStrategy CountQueuingStrategy MessageChannel MessagePort BroadcastChannel EventSource Crypto CryptoKey SubtleCrypto
    crypto performance Performance PerformanceEntry PerformanceMark PerformanceMeasure PerformanceObserver PerformanceObserverEntryList DOMPoint DOMPointReadOnly DOMRect
    DOMRectReadOnly DOMMatrix DOMMatrixReadOnly DOMQuad ImageData structuredClone atob btoa setTimeout clearTimeout setInterval clearInterval queueMicrotask reportError console self
    origin isSecureContext crossOriginIsolated navigator Intl onerror onlanguagechange onoffline ononline onrejectionhandled onunhandledrejection`.split(/\s+/)]);
  for (const name of getOwnPropertyNames(global)) if (!keep.has(name)) $.forget(name);
  const url = $.url($.workerUrl());
  const PARTS = { origin: 10, protocol: 1, host: 4, hostname: 5, port: 6, pathname: 7 };
  class WorkerLocation {
    constructor(key) { $.illegal(key); }
    get href() { return url[0]; }
    get search() { return url[8] ? '?' + url[8] : ''; }
    get hash() { return url[9] ? '#' + url[9] : ''; }
    toString() { return url[0]; }
  }
  for (const name in PARTS) defineProperty(WorkerLocation.prototype, name, { get: () => url[PARTS[name]], configurable: true });
  face(WorkerLocation);
  const location = new WorkerLocation(KEY);
  class WorkerGlobalScope extends Target {
    constructor(key) { $.illegal(key); super(); }
    get location() { return location; }
    importScripts(...all) {
      if ($.workerModule()) throw new TypeError('a module imports what it needs');
      const list = all.map(one => $.url(scalar(one), url[0]) ?? fail('SyntaxError', `${one} is no address`));
      for (const [to] of list) {
        if ($.refuses(to, 'script')) fail('NetworkError', `the page's policy does not allow ${to}`);
        const a = $.near(to) ?? $.made(...$.loadNow('GET', to, [], null, 'no-cors', 'same-origin', 'follow', '', '', 30000)), bad = problem(a, to);
        if (bad) fail('NetworkError', bad);
        $.runText(to, textOf(a));
      }
    }
  }
  face(WorkerGlobalScope);
  class DedicatedWorkerGlobalScope extends WorkerGlobalScope {
    get name() { return $.workerName(); }
    postMessage(message, options) {
      need(arguments, 1, 'postMessage');
      $.send(0, ...pack(message, listOf(options)));
    }
    close() { $.endWorker(0); }
  }
  face(DedicatedWorkerGlobalScope);
  handlers(DedicatedWorkerGlobalScope, ['message', 'messageerror']);
  setPrototypeOf(global, DedicatedWorkerGlobalScope.prototype);
  defineProperty(global, 'WorkerNavigator', { value: global.navigator.constructor, writable: true, configurable: true });
  $.store('mail', (from, text, buffers) => $.tell(global, 'message', Message, { data: unpack(text, buffers) }));
})
