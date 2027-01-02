(function ($) {
  'use strict';
  // Addresses, texts as bytes, files, streams, and requests.
  const { global, KEY, need, scalar, face, DOMException, reTarget, handlers } = $;
  const { defineProperty } = Object;
  const Target = global.EventTarget, document = global.document;
  const fail = (name, text) => { throw new DOMException(text, name); };
  const nothing = () => {};
  const isBuffer = v => v instanceof ArrayBuffer || ArrayBuffer.isView(v);
  // The members of something that can be walked through, or that is a record.
  const pairs = (init, what, name = scalar) => {
    const out = [];
    if (init !== null && typeof init === 'object' || typeof init === 'function') {
      const walk = init[Symbol.iterator];
      if (walk != null) {
        for (const p of { [Symbol.iterator]: () => walk.call(init) }) {
          if (p === null || typeof p !== 'object') throw new TypeError(`${what} needs pairs`);
          const two = [...p];
          if (two.length !== 2) throw new TypeError(`${what} needs pairs, and one has ${two.length} parts`);
          out.push([name(two[0]), name(two[1])]);
        }
      } else {
        for (const key of Reflect.ownKeys(init)) {
          const p = Reflect.getOwnPropertyDescriptor(init, key);
          if (p?.enumerable) {
            if (typeof key === 'symbol') throw new TypeError('a symbol is no name');
            out.push([name(key), name(init[key])]);
          }
        }
      }
      return out;
    }
    throw new TypeError(`${what} cannot be made of this`);
  };
  // `entries`, `keys`, `values`, `forEach`, and the walk over pairs, whose list is asked for again at each step.
  const walks = (make, name, list) => {
    const proto = Object.create(Object.getPrototypeOf(Object.getPrototypeOf([][Symbol.iterator]())));
    const at = new WeakMap();
    defineProperty(proto, 'next', {
      value: function next() {
        const s = at.get(this);
        if (!s) throw new TypeError('Illegal invocation');
        const p = list(s.of)[s.n];
        if (!p) return { value: undefined, done: true };
        s.n++;
        return { value: s.give(p), done: false };
      }, writable: true, enumerable: true, configurable: true,
    });
    defineProperty(proto, Symbol.toStringTag, { value: `${name} Iterator`, configurable: true });
    const walk = give => function () { list(this); const o = Object.create(proto); at.set(o, { of: this, n: 0, give }); return o; };
    const put = (key, f) => { defineProperty(f, 'name', { value: key }); defineProperty(make.prototype, key, { value: f, writable: true, enumerable: true, configurable: true }); };
    put('entries', walk(p => [p[0], p[1]]));
    put('keys', walk(p => p[0]));
    put('values', walk(p => p[1]));
    put('forEach', function (f, me) {
      need(arguments, 1, 'forEach');
      if (typeof f !== 'function') throw new TypeError('this is no function');
      for (let n = 0, p; p = list(this)[n]; n++) f.call(me, p[1], p[0], this);
    });
    defineProperty(make.prototype, Symbol.iterator, { value: make.prototype.entries, writable: true, configurable: true });
  };

  // Addresses (URL).
  const plus = t => encodeURIComponent(t).replace(/%20/g, '+').replace(/[!'()~]/g, c => '%' + c.charCodeAt(0).toString(16).toUpperCase());
  const unplus = t => {
    t = t.replace(/\+/g, ' ');
    if (!t.includes('%')) return t;
    return t.replace(/(?:%[0-9a-f]{2})+/gi, run => $.decode(Uint8Array.from(run.slice(1).split('%'), h => parseInt(h, 16)), 'utf-8'));
  };
  const parseQuery = t => t.split('&').filter(Boolean).map(p => { const n = p.indexOf('='); return n < 0 ? [unplus(p), ''] : [unplus(p.slice(0, n)), unplus(p.slice(n + 1))]; });
  const P = o => params.get(o) ?? (() => { throw new TypeError('Illegal invocation'); })();
  const params = new WeakMap();
  class URLSearchParams {
    constructor(init = '') {
      let all;
      if (init !== null && (typeof init === 'object' || typeof init === 'function')) all = pairs(init, 'URLSearchParams');
      else { init = scalar(init); all = parseQuery(init[0] === '?' ? init.slice(1) : init); }
      params.set(this, { all, url: null });
    }
    get size() { return P(this).all.length; }
    append(k, v) { need(arguments, 2, 'append'); P(this).all.push([scalar(k), scalar(v)]); told(this); }
    delete(k, v) {
      need(arguments, 1, 'delete');
      const own = P(this);
      k = scalar(k);
      if (v !== undefined) v = scalar(v);
      own.all = own.all.filter(p => p[0] !== k || v !== undefined && p[1] !== v);
      told(this);
    }
    get(k) { need(arguments, 1, 'get'); k = scalar(k); return P(this).all.find(p => p[0] === k)?.[1] ?? null; }
    getAll(k) { need(arguments, 1, 'getAll'); k = scalar(k); return P(this).all.filter(p => p[0] === k).map(p => p[1]); }
    has(k, v) { need(arguments, 1, 'has'); k = scalar(k); if (v !== undefined) v = scalar(v); return P(this).all.some(p => p[0] === k && (v === undefined || p[1] === v)); }
    set(k, v) {
      need(arguments, 2, 'set');
      const own = P(this);
      k = scalar(k);
      v = scalar(v);
      const at = own.all.findIndex(p => p[0] === k);
      if (at < 0) own.all.push([k, v]);
      else own.all = own.all.filter((p, n) => n <= at || p[0] !== k).map((p, n) => n === at ? [k, v] : p);
      told(this);
    }
    sort() { const own = P(this); own.all.sort((a, b) => a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0); told(this); }
    toString() { return P(this).all.map(p => `${plus(p[0])}=${plus(p[1])}`).join('&'); }
  }
  walks(URLSearchParams, 'URLSearchParams', o => P(o).all);
  face(URLSearchParams);
  const told = o => { const { url } = P(o); if (url) { const u = U(url); u.p = $.setUrl(u.p[0], 'search', o.toString()) ?? u.p; } };
  const urls = new WeakMap(), U = o => urls.get(o) ?? (() => { throw new TypeError('Illegal invocation'); })();
  const change = (o, name, v) => {
    const own = U(o);
    own.p = $.setUrl(own.p[0], name, scalar(v)) ?? own.p;
    if (name === 'search' && own.q) P(own.q).all = parseQuery(own.p[8] ?? '');
  };
  class URL {
    constructor(text, base) {
      need(arguments, 1, 'URL');
      const p = base === undefined ? $.url(scalar(text)) : $.url(scalar(text), scalar(base));
      if (!p) throw new TypeError(`${text} is no address`);
      urls.set(this, { p, q: null });
    }
    static parse(text, base) { need(arguments, 1, 'parse'); try { return new URL(text, base); } catch { return null; } }
    static canParse(text, base) { need(arguments, 1, 'canParse'); return !!(base === undefined ? $.url(scalar(text)) : $.url(scalar(text), scalar(base))); }
    static createObjectURL(blob) {
      need(arguments, 1, 'createObjectURL');
      if (!(blob instanceof Blob)) throw new TypeError('this is no Blob');
      const url = `blob:${global.origin}/${global.crypto.randomUUID()}`;
      blobs.set(url, blob);
      return url;
    }
    static revokeObjectURL(url) { need(arguments, 1, 'revokeObjectURL'); blobs.delete(`${url}`); }
    get href() { return U(this).p[0]; }
    set href(v) {
      const own = U(this), p = $.url(scalar(v));
      if (!p) throw new TypeError(`${v} is no address`);
      own.p = p;
      if (own.q) P(own.q).all = parseQuery(p[8] ?? '');
    }
    get origin() { return U(this).p[10]; }
    get protocol() { return U(this).p[1]; }
    set protocol(v) { change(this, 'protocol', v); }
    get username() { return U(this).p[2]; }
    set username(v) { change(this, 'username', v); }
    get password() { return U(this).p[3]; }
    set password(v) { change(this, 'password', v); }
    get host() { return U(this).p[4]; }
    set host(v) { change(this, 'host', v); }
    get hostname() { return U(this).p[5]; }
    set hostname(v) { change(this, 'hostname', v); }
    get port() { return U(this).p[6]; }
    set port(v) { change(this, 'port', v); }
    get pathname() { return U(this).p[7]; }
    set pathname(v) { change(this, 'pathname', v); }
    get search() { const q = U(this).p[8]; return q ? '?' + q : ''; }
    set search(v) { change(this, 'search', v); }
    get searchParams() {
      const own = U(this);
      if (!own.q) {
        own.q = new URLSearchParams();
        Object.assign(P(own.q), { all: parseQuery(own.p[8] ?? ''), url: this });
      }
      return own.q;
    }
    get hash() { const f = U(this).p[9]; return f ? '#' + f : ''; }
    set hash(v) { change(this, 'hash', v); }
    toString() { return U(this).p[0]; }
    toJSON() { return U(this).p[0]; }
  }
  face(URL);
  defineProperty(global, 'webkitURL', { value: URL, writable: true, configurable: true });
  const blobs = new Map();

  // Encoding.
  class TextEncoder {
    get encoding() { return 'utf-8'; }
    encode(text = '') { return new Uint8Array($.encode(scalar(text))); }
    encodeInto(text, into) {
      need(arguments, 2, 'encodeInto');
      if (!(into instanceof Uint8Array)) throw new TypeError('this is no Uint8Array');
      let read = 0, written = 0;
      for (const c of scalar(text)) {
        const code = c.codePointAt(0), size = code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
        if (written + size > into.length) break;
        if (size === 1) into[written] = code;
        else {
          into[written] = [0, 0, 0xC0, 0xE0, 0xF0][size] | code >> 6 * (size - 1);
          for (let n = 1; n < size; n++) into[written + n] = 0x80 | code >> 6 * (size - 1 - n) & 0x3F;
        }
        written += size;
        read += c.length;
      }
      return { read, written };
    }
  }
  face(TextEncoder);
  // How many bytes at the end are the beginning of a letter in UTF-8.
  const open = b => {
    for (let n = 1; n <= Math.min(3, b.length); n++) {
      const c = b[b.length - n];
      if (c >= 0xC2 && c < 0xF5) {
        const size = c < 0xE0 ? 2 : c < 0xF0 ? 3 : 4;
        if (size <= n) return 0;
        const second = b[b.length - n + 1];
        if (n > 1 && (c === 0xE0 && second < 0xA0 || c === 0xED && second > 0x9F || c === 0xF0 && second < 0x90 || c === 0xF4 && second > 0x8F)) return 0;
        return n;
      }
      if (c < 0x80 || c > 0xBF) return 0;
    }
    return 0;
  };
  const isGood = b => {
    for (let n = 0; n < b.length;) {
      const c = b[n];
      if (c < 0x80) { n++; continue; }
      const size = c >= 0xC2 && c < 0xE0 ? 2 : c >= 0xE0 && c < 0xF0 ? 3 : c >= 0xF0 && c < 0xF5 ? 4 : 0;
      if (!size) return false;
      const s = b[n + 1];
      if (c === 0xE0 && s < 0xA0 || c === 0xED && s > 0x9F || c === 0xF0 && s < 0x90 || c === 0xF4 && s > 0x8F) return false;
      for (let k = 1; k < size; k++) if ((b[n + k] & 0xC0) !== 0x80) return false;
      n += size;
    }
    return true;
  };
  const join = all => {
    const out = new Uint8Array(all.reduce((n, b) => n + b.length, 0));
    let at = 0;
    for (const b of all) { out.set(b, at); at += b.length; }
    return out;
  };
  class TextDecoder {
    #name; #fatal; #keep; #rest = new Uint8Array(0); #begun = false; #flowing = false;
    constructor(label = 'utf-8', options = {}) {
      const name = $.encoding(`${label}`);
      if (!name || name === 'replacement') throw new RangeError(`${label} is no encoding`);
      this.#name = name;
      this.#fatal = !!options?.fatal;
      this.#keep = !!options?.ignoreBOM;
    }
    get encoding() { return this.#name; }
    get fatal() { return this.#fatal; }
    get ignoreBOM() { return this.#keep; }
    decode(data = new Uint8Array(0), options = {}) {
      const own = $.bytes(data);
      if (!own) throw new TypeError('these are no bytes');
      const more = !!options?.stream;
      if (!this.#flowing) { this.#rest = new Uint8Array(0); this.#begun = false; }
      this.#flowing = more;
      let b = new Uint8Array(own);
      if (this.#rest.length) b = join([this.#rest, b]);
      this.#rest = new Uint8Array(0);
      const wide = this.#name.startsWith('utf-16');
      if (more) {
        let left = this.#name === 'utf-8' ? open(b) : wide ? b.length % 2 : 0;
        if (wide && b.length - left >= 2) {
          const high = b[b.length - left - (this.#name === 'utf-16le' ? 1 : 2)];
          if (high >= 0xD8 && high < 0xDC) left += 2;
        } else if (!left && !wide && this.#name !== 'utf-8' && b.length && b[b.length - 1] >= 0x81 && /^(gb|big5|euc|shift)/.test(this.#name)) {
          // A letter of two bytes may be cut: an odd count of high bytes at the end.
          let n = b.length;
          while (n && b[n - 1] >= 0x81) n--;
          left = (b.length - n) % 2;
        }
        this.#rest = b.slice(b.length - left);
        b = b.subarray(0, b.length - left);
      }
      if (this.#fatal && this.#name === 'utf-8' && !isGood(b)) throw new TypeError('these bytes are no text');
      let text = $.decode(b, this.#name);
      if (this.#fatal && this.#name !== 'utf-8' && text.includes('\uFFFD')) throw new TypeError('these bytes are no text');
      if (!this.#begun && text) {
        if (!this.#keep && text[0] === '\uFEFF' && (this.#name === 'utf-8' || wide)) text = text.slice(1);
        this.#begun = true;
      }
      return text;
    }
  }
  face(TextDecoder);

  // Streams (Streams), as far as bodies and what pages build of them need it.
  const S = new WeakMap(), inside = o => S.get(o) ?? (() => { throw new TypeError('Illegal invocation'); })();
  const settled = p => { p.promise.catch(nothing); return p; };
  const defer = () => settled(Promise.withResolvers());
  const call = async (f, me, ...args) => f === undefined ? undefined : f.call(me, ...args);
  const sizeOf = (strategy, usual) => {
    const { highWaterMark = usual, size } = strategy ?? {};
    const high = +highWaterMark;
    if (isNaN(high) || high < 0) throw new RangeError('this is no size');
    if (size !== undefined && typeof size !== 'function') throw new TypeError('size is no function');
    return { high, size: size ?? (() => 1) };
  };
  class ReadableStreamDefaultController {
    constructor(key, s) { $.illegal(key); S.set(this, s); }
    get desiredSize() { const s = inside(this); return s.state === 'errored' ? null : s.state === 'closed' ? 0 : s.high - s.size; }
    enqueue(chunk) { const s = inside(this); if (s.ending || s.state !== 'readable') throw new TypeError('the stream takes nothing more'); push(s, chunk); }
    close() { const s = inside(this); if (s.ending || s.state !== 'readable') throw new TypeError('the stream is closed'); end(s); }
    error(e) { breakUp(inside(this), e); }
  }
  face(ReadableStreamDefaultController);
  class ReadableByteStreamController extends ReadableStreamDefaultController {
    get byobRequest() { return null; }
    enqueue(chunk) { if (!ArrayBuffer.isView(chunk)) throw new TypeError('these are no bytes'); super.enqueue(new Uint8Array($.bytes(chunk))); }
  }
  face(ReadableByteStreamController);
  const push = (s, chunk) => {
    if (s.wants.length) s.wants.shift().resolve({ value: chunk, done: false });
    else {
      let size;
      try { size = +s.measure(chunk); if (!(size >= 0) || size === Infinity) throw new RangeError('this is no size'); } catch (e) { breakUp(s, e); throw e; }
      s.queue.push([chunk, size]);
      s.size += size;
    }
    pull(s);
  };
  const end = s => { s.ending = true; if (!s.queue.length) finish(s); };
  const finish = s => {
    if (s.state !== 'readable') return;
    s.state = 'closed';
    for (const w of s.wants.splice(0)) w.resolve({ value: undefined, done: true });
    s.reader?.closed.resolve();
  };
  const breakUp = (s, e) => {
    if (s.state !== 'readable') return;
    s.state = 'errored';
    s.error = e;
    s.queue = [];
    for (const w of s.wants.splice(0)) w.reject(e);
    s.reader?.closed.reject(e);
  };
  const pull = s => {
    if (!s.begun || s.ending || s.state !== 'readable' || !(s.wants.length || s.high - s.size > 0)) return;
    if (s.pulling) { s.again = true; return; }
    s.pulling = true;
    call(s.source.pull, s.source, s.controller).then(() => { s.pulling = false; if (s.again) { s.again = false; pull(s); } }, e => breakUp(s, e));
  };
  const cancel = (s, why) => {
    s.disturbed = true;
    if (s.state === 'closed') return Promise.resolve();
    if (s.state === 'errored') return Promise.reject(s.error);
    s.queue = [];
    s.size = 0;
    finish(s);
    return call(s.source.cancel, s.source, why).then(nothing);
  };
  const next = s => {
    s.disturbed = true;
    if (s.queue.length) {
      const [value, size] = s.queue.shift();
      s.size = Math.max(0, s.size - size);
      if (s.ending && !s.queue.length) finish(s); else pull(s);
      return Promise.resolve({ value, done: false });
    }
    if (s.state === 'closed') return Promise.resolve({ value: undefined, done: true });
    if (s.state === 'errored') return Promise.reject(s.error);
    const w = defer();
    s.wants.push(w);
    pull(s);
    return w.promise;
  };
  class ReadableStream {
    constructor(source = {}, strategy = {}) {
      if (source === null || typeof source !== 'object' && typeof source !== 'function') throw new TypeError('the source is no object');
      const { type } = source;
      if (type !== undefined && `${type}` !== 'bytes') throw new TypeError(`${type} is no kind of stream`);
      for (const k of ['start', 'pull', 'cancel']) if (source[k] !== undefined && typeof source[k] !== 'function') throw new TypeError(`${k} is no function`);
      const { high, size } = sizeOf(strategy, type ? 0 : 1);
      const s = { state: 'readable', queue: [], size: 0, high, measure: size, wants: [], reader: null, source, ending: false, begun: false, pulling: false, again: false, disturbed: false, error: undefined };
      S.set(this, s);
      s.controller = type ? new ReadableByteStreamController(KEY, s) : new ReadableStreamDefaultController(KEY, s);
      const begun = source.start?.call(source, s.controller);
      Promise.resolve(begun).then(() => { s.begun = true; pull(s); }, e => breakUp(s, e));
    }
    static from(all) {
      const walk = all?.[Symbol.asyncIterator]?.call(all) ?? all?.[Symbol.iterator]?.call(all);
      if (!walk) throw new TypeError('this cannot be walked through');
      return new ReadableStream({
        async pull(c) { const r = await walk.next(); if (r.done) c.close(); else c.enqueue(await r.value); },
        async cancel(why) { await walk.return?.(why); },
      }, { highWaterMark: 0 });
    }
    get locked() { return !!inside(this).reader; }
    cancel(why) { const s = inside(this); return s.reader ? Promise.reject(new TypeError('the stream has a reader')) : cancel(s, why); }
    getReader(options = {}) {
      const { mode } = options ?? {};
      if (mode !== undefined) throw new TypeError(`there is no reader ${mode}`);
      return new ReadableStreamDefaultReader(this);
    }
    tee() {
      const reader = this.getReader(), ends = [defer(), defer()], why = [];
      let reading = false, over = false;
      const controllers = [];
      const both = f => controllers.forEach((c, n) => { if (!(n in why)) try { f(c); } catch { /* it is closed */ } });
      const step = async () => {
        if (reading || over) return;
        reading = true;
        try {
          const { value, done } = await reader.read();
          if (done) { over = true; both(c => c.close()); ends.forEach(e => e.resolve()); } else both(c => c.enqueue(value));
        } catch (e) { over = true; both(c => c.error(e)); ends.forEach(x => x.resolve()); }
        reading = false;
      };
      const branch = n => new ReadableStream({
        start(c) { controllers[n] = c; }, pull: step,
        cancel(e) { why[n] = e; if (0 in why && 1 in why) reader.cancel(why).then(() => ends.forEach(x => x.resolve()), x => ends.forEach(y => y.reject(x))); return 0 in why && 1 in why ? ends[n].promise : undefined; },
      });
      return [branch(0), branch(1)];
    }
    pipeTo(to, options = {}) {
      if (!(to instanceof WritableStream)) return Promise.reject(new TypeError('this is no WritableStream'));
      if (this.locked || to.locked) return Promise.reject(new TypeError('the stream is in use'));
      const { preventClose, preventAbort, preventCancel, signal } = options ?? {};
      const reader = this.getReader(), writer = to.getWriter();
      return (async () => {
        let stop;
        const stopped = signal && new Promise((_, no) => { const f = () => no(signal.reason); if (signal.aborted) f(); else stop = $.onAbort(signal, f); });
        stopped?.catch(nothing);
        const race = p => stopped ? Promise.race([p, stopped]) : p;
        try {
          for (;;) {
            await race(writer.ready);
            let got;
            try { got = await race(reader.read()); } catch (e) { if (!preventAbort) await writer.abort(e).catch(nothing); throw e; }
            if (got.done) break;
            try { writer.write(got.value).catch(nothing); } catch (e) { if (!preventCancel) await reader.cancel(e).catch(nothing); throw e; }
          }
          if (!preventClose) await writer.close();
        } catch (e) {
          if (!preventCancel) reader.cancel(e).catch(nothing);
          throw e;
        } finally {
          stop?.();
          reader.releaseLock();
          writer.releaseLock();
        }
      })();
    }
    pipeThrough(pair, options) {
      const { writable, readable } = pair ?? {};
      if (!(writable instanceof WritableStream) || !(readable instanceof ReadableStream)) throw new TypeError('these are no streams');
      if (this.locked || writable.locked) throw new TypeError('the stream is in use');
      this.pipeTo(writable, options).catch(nothing);
      return readable;
    }
    values({ preventCancel = false } = {}) {
      const reader = this.getReader();
      return {
        async next() { const r = await reader.read(); if (r.done) reader.releaseLock(); return r; },
        async return(value) { if (!preventCancel) await reader.cancel(value); reader.releaseLock(); return { value, done: true }; },
        [Symbol.asyncIterator]() { return this; },
      };
    }
  }
  defineProperty(ReadableStream.prototype, Symbol.asyncIterator, { value: ReadableStream.prototype.values, writable: true, configurable: true });
  face(ReadableStream);
  class ReadableStreamDefaultReader {
    #s; #closed;
    constructor(stream) {
      const s = inside(stream);
      if (s.reader) throw new TypeError('the stream has a reader');
      this.#s = s;
      this.#closed = defer();
      s.reader = { closed: this.#closed };
      if (s.state === 'closed') this.#closed.resolve();
      else if (s.state === 'errored') this.#closed.reject(s.error);
    }
    get closed() { return this.#closed.promise; }
    read() { return this.#s ? next(this.#s) : Promise.reject(new TypeError('the reader let the stream go')); }
    cancel(why) { return this.#s ? cancel(this.#s, why) : Promise.reject(new TypeError('the reader let the stream go')); }
    releaseLock() {
      const s = this.#s;
      if (!s) return;
      const e = new TypeError('the reader let the stream go');
      for (const w of s.wants.splice(0)) w.reject(e);
      if (s.state === 'readable') this.#closed.reject(e); else { this.#closed = defer(); this.#closed.reject(e); }
      s.reader = null;
      this.#s = null;
    }
  }
  face(ReadableStreamDefaultReader);
  class WritableStreamDefaultController {
    #stop = new global.AbortController();
    constructor(key, w) { $.illegal(key); S.set(this, w); w.stop = this.#stop; }
    get signal() { return this.#stop.signal; }
    error(e) { const w = inside(this); if (w.state === 'writable') spoil(w, e); }
  }
  face(WritableStreamDefaultController);
  const spoil = (w, e) => {
    if (w.state === 'errored' || w.state === 'closed') return;
    w.state = 'errored';
    w.error = e;
    for (const q of w.queue.splice(0)) q.done.reject(e);
    w.ready.reject(e);
    w.closed.reject(e);
  };
  const room = w => w.high - w.size;
  const turn = async w => {
    if (w.busy || !w.begun) return;
    w.busy = true;
    while (w.queue.length && w.state !== 'errored') {
      const q = w.queue[0];
      try {
        if (q.close) { await call(w.sink.close, w.sink); w.queue.shift(); w.state = 'closed'; q.done.resolve(); w.closed.resolve(); break; }
        await call(w.sink.write, w.sink, q.chunk, w.controller);
        if (w.queue[0] === q) w.queue.shift();
        w.size -= q.size;
        q.done.resolve();
        if (room(w) > 0) w.ready.resolve();
      } catch (e) { q.done.reject(e); w.queue.shift(); spoil(w, e); }
    }
    w.busy = false;
  };
  const abort = (w, why) => {
    if (w.state === 'closed' || w.state === 'errored') return Promise.resolve();
    w.stop.abort(why);
    spoil(w, why);
    return call(w.sink.abort, w.sink, why).then(nothing);
  };
  const close = w => {
    if (w.state !== 'writable' || w.ending) return Promise.reject(new TypeError('the stream is closed'));
    w.ending = true;
    const done = defer();
    w.queue.push({ close: true, done });
    w.ready.resolve();
    turn(w);
    return done.promise;
  };
  class WritableStream {
    constructor(sink = {}, strategy = {}) {
      const { high, size } = sizeOf(strategy, 1);
      if (sink?.type !== undefined) throw new RangeError('a sink has no type');
      const w = { state: 'writable', queue: [], size: 0, high, measure: size, sink: sink ?? {}, ready: defer(), closed: defer(), begun: false, busy: false, ending: false, locked: false, error: undefined };
      S.set(this, w);
      w.controller = new WritableStreamDefaultController(KEY, w);
      if (room(w) > 0) w.ready.resolve();
      Promise.resolve(w.sink.start?.call(w.sink, w.controller)).then(() => { w.begun = true; turn(w); }, e => spoil(w, e));
    }
    get locked() { return inside(this).locked; }
    abort(why) { const w = inside(this); return w.locked ? Promise.reject(new TypeError('the stream has a writer')) : abort(w, why); }
    close() { const w = inside(this); return w.locked ? Promise.reject(new TypeError('the stream has a writer')) : close(w); }
    getWriter() { return new WritableStreamDefaultWriter(this); }
  }
  face(WritableStream);
  class WritableStreamDefaultWriter {
    #w;
    constructor(stream) { const w = inside(stream); if (w.locked) throw new TypeError('the stream has a writer'); w.locked = true; this.#w = w; }
    get closed() { return this.#w ? this.#w.closed.promise : Promise.reject(new TypeError('the writer let the stream go')); }
    get ready() { return this.#w ? this.#w.ready.promise : Promise.reject(new TypeError('the writer let the stream go')); }
    get desiredSize() { const w = this.#w; if (!w) throw new TypeError('the writer let the stream go'); return w.state === 'errored' ? null : w.state === 'closed' ? 0 : room(w); }
    abort(why) { return this.#w ? abort(this.#w, why) : Promise.reject(new TypeError('the writer let the stream go')); }
    close() { return this.#w ? close(this.#w) : Promise.reject(new TypeError('the writer let the stream go')); }
    write(chunk) {
      const w = this.#w;
      if (!w) return Promise.reject(new TypeError('the writer let the stream go'));
      if (w.state === 'errored') return Promise.reject(w.error);
      if (w.state !== 'writable' || w.ending) return Promise.reject(new TypeError('the stream is closed'));
      let size;
      try { size = +w.measure(chunk); } catch (e) { spoil(w, e); return Promise.reject(e); }
      const done = defer();
      w.queue.push({ chunk, size, done });
      const had = room(w);
      w.size += size;
      if (had > 0 && room(w) <= 0) w.ready = defer();
      turn(w);
      return done.promise;
    }
    releaseLock() { if (this.#w) this.#w.locked = false; this.#w = null; }
  }
  face(WritableStreamDefaultWriter);
  class TransformStreamDefaultController {
    #c; #error;
    constructor(key, c, error) { $.illegal(key); this.#c = c; this.#error = error; }
    get desiredSize() { return this.#c.desiredSize; }
    enqueue(chunk) { this.#c.enqueue(chunk); }
    error(e) { this.#c.error(e); this.#error(e); }
    terminate() { this.#c.close(); this.#error(new TypeError('the stream came to its end')); }
  }
  face(TransformStreamDefaultController);
  class TransformStream {
    #in; #out;
    constructor(by = {}, to = {}, from = {}) {
      by ??= {};
      let c, own, wake = defer(), sink;
      const begun = defer();
      this.#out = new ReadableStream({
        start(x) { c = x; }, pull() { wake.resolve(); wake = defer(); }, async cancel(why) { await by.cancel?.(why); spoil(S.get(sink), why); },
      }, { highWaterMark: from?.highWaterMark ?? 0, size: from?.size });
      this.#in = sink = new WritableStream({
        start: () => begun.promise,
        async write(chunk) {
          while (c.desiredSize <= 0 && !S.get(c).wants.length && S.get(c).state === 'readable') await wake.promise;
          try { if (by.transform) await by.transform(chunk, own); else own.enqueue(chunk); } catch (e) { c.error(e); throw e; }
        },
        async close() { try { await by.flush?.(own); } catch (e) { c.error(e); throw e; } if (S.get(c).state === 'readable' && !S.get(c).ending) c.close(); },
        async abort(why) { await by.cancel?.(why); c.error(why); },
      }, to);
      own = new TransformStreamDefaultController(KEY, c, e => spoil(S.get(sink), e));
      Promise.resolve(by.start?.(own)).then(begun.resolve, e => { c.error(e); begun.reject(e); });
    }
    get readable() { return this.#out; }
    get writable() { return this.#in; }
  }
  face(TransformStream);
  class CountQueuingStrategy { #h; constructor({ highWaterMark }) { this.#h = +highWaterMark; } get highWaterMark() { return this.#h; } get size() { return () => 1; } }
  face(CountQueuingStrategy);
  class ByteLengthQueuingStrategy { #h; constructor({ highWaterMark }) { this.#h = +highWaterMark; } get highWaterMark() { return this.#h; } get size() { return c => c.byteLength; } }
  face(ByteLengthQueuingStrategy);
  const through = (name, make, more) => {
    const C = { [name]: class {
      #t; #own;
      constructor(...args) { this.#own = make(...args); this.#t = new TransformStream(this.#own.by); }
      get readable() { return this.#t.readable; }
      get writable() { return this.#t.writable; }
      static of(key, o) { $.illegal(key); return o.#own.of; }
    } }[name], of = C.of;
    delete C.of;
    for (const key of more) defineProperty(C.prototype, key, { get() { return of(KEY, this)[key]; }, enumerable: true, configurable: true });
    face(C);
  };
  through('TextDecoderStream', (label, options) => {
    const d = new TextDecoder(label, options);
    return { of: d, by: { transform(b, c) { const t = d.decode(b, { stream: true }); if (t) c.enqueue(t); }, flush(c) { const t = d.decode(); if (t) c.enqueue(t); } } };
  }, ['encoding', 'fatal', 'ignoreBOM']);
  through('TextEncoderStream', () => {
    const e = new TextEncoder();
    let high = '';
    return { of: e, by: {
      transform(t, c) {
        t = high + `${t}`;
        high = '';
        if (/[\uD800-\uDBFF]$/.test(t)) { high = t.at(-1); t = t.slice(0, -1); }
        if (t) c.enqueue(e.encode(t));
      },
      flush(c) { if (high) c.enqueue(e.encode(high)); },
    } };
  }, ['encoding']);

  // Blobs and files (File API).
  const datas = new WeakMap(), D = o => datas.get(o) ?? (() => { throw new TypeError('Illegal invocation'); })();
  const typeText = t => /[^\x20-\x7E]/.test(t) ? '' : t.toLowerCase();
  const gather = (list, options) => {
    if (list === undefined) return new Uint8Array(0);
    if (list === null || typeof list !== 'object' || !(Symbol.iterator in list)) throw new TypeError('the parts are no list');
    const { endings = 'transparent' } = options ?? {};
    if (endings !== 'transparent' && endings !== 'native') throw new TypeError(`${endings} is no way to end lines`);
    return join([...list].map(p => p instanceof Blob ? D(p).bytes : isBuffer(p) ? new Uint8Array($.bytes(p)) : new Uint8Array($.encode(endings === 'native' ? scalar(p).replace(/\r\n?/g, '\n') : scalar(p)))));
  };
  class Blob {
    constructor(list, options = {}) { const bytes = gather(list, options), { type = '' } = options ?? {}; datas.set(this, { bytes, type: typeText(`${type}`) }); }
    get size() { return D(this).bytes.length; }
    get type() { return D(this).type; }
    slice(from = 0, to = this.size, type = '') {
      const all = D(this).bytes, out = new Blob();
      const at = n => (n = Math.trunc(+n) || 0, n < 0 ? Math.max(0, all.length + n) : Math.min(n, all.length));
      datas.set(out, { bytes: all.subarray(at(from), Math.max(at(from), at(to))), type: typeText(`${type}`) });
      return out;
    }
    async text() { return $.decode(D(this).bytes, 'utf-8').replace(/^\uFEFF/, ''); }
    async arrayBuffer() { return $.bytes(D(this).bytes); }
    async bytes() { return new Uint8Array($.bytes(D(this).bytes)); }
    stream() { return streamOf(D(this).bytes); }
  }
  const streamOf = b => {
    let at = 0;
    return new ReadableStream({
      type: 'bytes',
      pull(c) {
        if (at >= b.length) return c.close();
        c.enqueue(b.subarray(at, at += 65536));
        if (at >= b.length) c.close();
      },
    });
  };
  face(Blob);
  class File extends Blob {
    #name; #at;
    constructor(list, name, options = {}) { need(arguments, 2, 'File'); super(list, options); this.#name = scalar(name); this.#at = options?.lastModified === undefined ? Date.now() : Math.trunc(+options.lastModified) || 0; }
    get name() { return this.#name; }
    get lastModified() { return this.#at; }
    get webkitRelativePath() { return ''; }
  }
  face(File);
  class FileList { constructor(key) { $.illegal(key); } get length() { return 0; } item() { return null; } *[Symbol.iterator]() {} }
  face(FileList);
  const noFiles = new FileList(KEY);
  $.add('HTMLInputElement', { get files() { return this.type === 'file' ? noFiles : null; }, set files(v) {} });
  const Progress = global.ProgressEvent;
  class FileReader extends Target {
    #state = 0; #result = null; #error = null; #turn = 0;
    get readyState() { return this.#state; }
    get result() { return this.#result; }
    get error() { return this.#error; }
    #read(blob, give) {
      if (!(blob instanceof Blob)) throw new TypeError('this is no Blob');
      if (this.#state === 1) fail('InvalidStateError', 'the reader is at work');
      this.#state = 1;
      this.#result = this.#error = null;
      const turn = ++this.#turn, total = blob.size;
      const tell = type => $.tell(this, type, Progress, { lengthComputable: true, loaded: type === 'loadstart' ? 0 : total, total });
      $.task(() => { if (turn === this.#turn) tell('loadstart'); });
      $.task(() => {
        if (turn !== this.#turn) return;
        if (total) tell('progress');
        if (turn !== this.#turn) return;
        this.#state = 2;
        this.#result = give(D(blob).bytes, blob.type);
        tell('load');
        if (this.#state !== 1) tell('loadend');
      });
    }
    readAsText(blob, label) { need(arguments, 1, 'readAsText'); this.#read(blob, (b, type) => $.decodeBody(b, label && $.encoding(`${label}`) || /charset=["']?([^;"'\s]+)/i.exec(type)?.[1])); }
    readAsArrayBuffer(blob) { need(arguments, 1, 'readAsArrayBuffer'); this.#read(blob, b => $.bytes(b)); }
    readAsDataURL(blob) { need(arguments, 1, 'readAsDataURL'); this.#read(blob, (b, type) => `data:${type || 'application/octet-stream'};base64,${$.base64(b)}`); }
    readAsBinaryString(blob) { need(arguments, 1, 'readAsBinaryString'); this.#read(blob, b => $.latin(b)); }
    abort() {
      if (this.#state !== 1) { this.#result = null; return; }
      this.#turn++;
      this.#state = 2;
      this.#result = null;
      this.#error = new DOMException('the reading was ended', 'AbortError');
      $.tell(this, 'abort', Progress);
      if (this.#state !== 1) $.tell(this, 'loadend', Progress);
    }
  }
  face(FileReader);
  $.constants(FileReader, { EMPTY: 0, LOADING: 1, DONE: 2 });
  handlers(FileReader, ['loadstart', 'progress', 'load', 'abort', 'error', 'loadend']);

  // What a form holds (XMLHttpRequest, section 4).
  const forms = new WeakMap(), F = o => forms.get(o) ?? (() => { throw new TypeError('Illegal invocation'); })();
  const entry = (v, name) => v instanceof Blob ? name !== undefined || !(v instanceof File) ? new File([v], name === undefined ? 'blob' : scalar(name), { type: v.type }) : v : scalar(v);
  class FormData {
    constructor(form, button) {
      const all = [];
      forms.set(this, all);
      if (form === undefined) return;
      if (!$.isNode(form) || form.localName !== 'form') throw new TypeError('this is no form');
      if (button != null) {
        if (!$.isNode(button) || !['submit', 'image'].includes(button.type)) throw new TypeError('this button sends nothing');
        if (button.form !== form) fail('NotFoundError', 'the button is not of this form');
      }
      const list = $.entries(form, button ?? undefined);
      for (let n = 0; n < list.length; n += 2) all.push([list[n], list[n + 1]]);
      $.fire(form, new global.FormDataEvent('formdata', { bubbles: true, formData: this }));
    }
    append(k, v, name) { need(arguments, 2, 'append'); if (arguments.length > 2 && !(v instanceof Blob)) throw new TypeError('only a Blob has a name'); F(this).push([scalar(k), entry(v, name)]); }
    delete(k) { need(arguments, 1, 'delete'); const all = F(this); k = scalar(k); for (let n = all.length; n--;) if (all[n][0] === k) all.splice(n, 1); }
    get(k) { need(arguments, 1, 'get'); k = scalar(k); return F(this).find(p => p[0] === k)?.[1] ?? null; }
    getAll(k) { need(arguments, 1, 'getAll'); k = scalar(k); return F(this).filter(p => p[0] === k).map(p => p[1]); }
    has(k) { need(arguments, 1, 'has'); k = scalar(k); return F(this).some(p => p[0] === k); }
    set(k, v, name) {
      need(arguments, 2, 'set');
      if (arguments.length > 2 && !(v instanceof Blob)) throw new TypeError('only a Blob has a name');
      const all = F(this), at = all.findIndex(p => p[0] === scalar(k)), p = [scalar(k), entry(v, name)];
      if (at < 0) return void all.push(p);
      for (let n = all.length; --n > at;) if (all[n][0] === p[0]) all.splice(n, 1);
      all[at] = p;
    }
  }
  walks(FormData, 'FormData', F);
  face(FormData);

  // Headers, requests, and answers (Fetch).
  const TOKEN = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/;
  const byteText = v => { v = `${v}`; for (let n = 0; n < v.length; n++) if (v.charCodeAt(n) > 255) throw new TypeError('a header has only letters below 256'); return v; };
  const clean = v => v.replace(/^[\t\n\r ]+|[\t\n\r ]+$/g, '');
  const check = (k, v) => { if (!TOKEN.test(k)) throw new TypeError(`${k} is no name of a header`); if (/[\0\r\n]/.test(v)) throw new TypeError('this is no value of a header'); };
  const FORBIDDEN = /^(accept-charset|accept-encoding|access-control-request-headers|access-control-request-method|access-control-request-private-network|connection|content-length|cookie2?|date|dnt|expect|host|keep-alive|origin|referer|set-cookie|te|trailer|transfer-encoding|upgrade|via|proxy-.*|sec-.*)$/i;
  const refused = (k, v) => FORBIDDEN.test(k) || /^x-(http-method|http-method-override|method-override)$/i.test(k) && v.split(',').some(m => /^(connect|trace|track)$/i.test(m.trim()));
  const simple = (k, v) => {
    if (v.length > 128 || !/^(accept|accept-language|content-language|content-type|range)$/i.test(k)) return false;
    if (/^content-type$/i.test(k)) return /^(application\/x-www-form-urlencoded|multipart\/form-data|text\/plain)\s*(;|$)/i.test(v);
    return true;
  };
  const heads = new WeakMap(), H = o => heads.get(o) ?? (() => { throw new TypeError('Illegal invocation'); })();
  const shownHeads = o => {
    const own = H(o);
    if (own.shown) return own.shown;
    const names = [...new Set(own.all.map(p => p[0].toLowerCase()))].sort();
    own.shown = names.flatMap(k => k === 'set-cookie' ? own.all.filter(p => p[0].toLowerCase() === k).map(p => [k, p[1]]) : [[k, own.all.filter(p => p[0].toLowerCase() === k).map(p => p[1]).join(', ')]]);
    return own.shown;
  };
  // Whether a change goes through: it throws, or says no.
  const may = (own, k, v) => {
    check(k, v);
    if (own.guard === 'immutable') throw new TypeError('these headers cannot be changed');
    if (own.guard.startsWith('request') && refused(k, v)) return false;
    if (own.guard === 'request-no-cors') return simple(k, own.all.filter(p => p[0].toLowerCase() === k.toLowerCase()).map(p => p[1]).concat(v).join(', '));
    return !(own.guard === 'response' && /^set-cookie2?$/i.test(k));
  };
  class Headers {
    constructor(init) {
      heads.set(this, { all: [], guard: 'none', shown: null });
      if (init !== undefined) fillHeads(this, init);
    }
    append(k, v) { need(arguments, 2, 'append'); k = byteText(k); v = clean(byteText(v)); const own = H(this); if (may(own, k, v)) { own.all.push([k, v]); own.shown = null; } }
    delete(k) {
      need(arguments, 1, 'delete');
      k = byteText(k);
      const own = H(this);
      if (!may(own, k, '') && own.guard !== 'request-no-cors') return;
      if (own.guard === 'request-no-cors' && !/^(accept|accept-language|content-language|content-type|range)$/i.test(k)) return;
      own.all = own.all.filter(p => p[0].toLowerCase() !== k.toLowerCase());
      own.shown = null;
    }
    get(k) { need(arguments, 1, 'get'); k = byteText(k); check(k, ''); const all = H(this).all.filter(p => p[0].toLowerCase() === k.toLowerCase()); return all.length ? all.map(p => p[1]).join(', ') : null; }
    getSetCookie() { return H(this).all.filter(p => p[0].toLowerCase() === 'set-cookie').map(p => p[1]); }
    has(k) { need(arguments, 1, 'has'); k = byteText(k); check(k, ''); return H(this).all.some(p => p[0].toLowerCase() === k.toLowerCase()); }
    set(k, v) {
      need(arguments, 2, 'set');
      k = byteText(k);
      v = clean(byteText(v));
      const own = H(this);
      if (own.guard === 'request-no-cors' ? !simple(k, v) : !may(own, k, v)) return;
      const at = own.all.findIndex(p => p[0].toLowerCase() === k.toLowerCase());
      if (at < 0) own.all.push([k, v]);
      else { own.all[at] = [own.all[at][0], v]; own.all = own.all.filter((p, n) => n <= at || p[0].toLowerCase() !== k.toLowerCase()); }
      own.shown = null;
    }
  }
  walks(Headers, 'Headers', shownHeads);
  face(Headers);
  const fillHeads = (h, init) => { for (const [k, v] of pairs(init, 'Headers', byteText)) h.append(k, v); };
  const headsOf = (guard, list = []) => { const h = new Headers(), own = H(h); own.all = list.map(p => [p[0], p[1]]); own.guard = guard; return h; };

  // A body as its bytes, or as a stream, with its type: `{bytes, stream, type}`.
  const bodyOf = v => {
    if (v instanceof ReadableStream) {
      if (v.locked || S.get(v).disturbed) throw new TypeError('the stream is in use');
      return { bytes: null, stream: v, type: null };
    }
    if (v instanceof Blob) return { bytes: D(v).bytes, type: v.type || null };
    if (isBuffer(v)) return { bytes: new Uint8Array($.bytes(v)), type: null };
    if (v instanceof FormData) {
      const mark = '----BreenerForm' + global.btoa($.latin(new Uint8Array($.random(12)))).replace(/[+/]/g, 'x');
      const quote = t => t.replace(/\r\n?|\n/g, '%0D%0A').replace(/"/g, '%22'), out = [];
      for (const [k, x] of F(v)) {
        let head = `--${mark}\r\nContent-Disposition: form-data; name="${quote(k)}"`;
        if (typeof x === 'string') out.push(`${head}\r\n\r\n${x.replace(/\r\n?|\n/g, '\r\n')}\r\n`);
        else out.push(`${head}; filename="${quote(x.name)}"\r\nContent-Type: ${x.type || 'application/octet-stream'}\r\n\r\n`, x, '\r\n');
      }
      return { bytes: gather([...out, `--${mark}--\r\n`]), type: `multipart/form-data; boundary=${mark}` };
    }
    if (v instanceof URLSearchParams) return { bytes: new Uint8Array($.encode(v.toString())), type: 'application/x-www-form-urlencoded;charset=UTF-8' };
    return { bytes: new Uint8Array($.encode(scalar(v))), type: 'text/plain;charset=UTF-8' };
  };
  const bodies = new WeakMap(), B = o => bodies.get(o) ?? (() => { throw new TypeError('Illegal invocation'); })();
  const isUsed = own => own.used || !!own.stream && S.get(own.stream).disturbed;
  const take = async o => {
    const own = B(o);
    if (isUsed(own) || own.stream?.locked) throw new TypeError('the body was read already');
    if (own.signal?.aborted) throw own.signal.reason;
    if (!own.stream) { if (own.bytes) own.used = true; return own.bytes ?? new Uint8Array(0); }
    const reader = own.stream.getReader(), all = [];
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      if (!(value instanceof Uint8Array)) throw new TypeError('the stream gave no bytes');
      all.push(value);
    }
    return join(all);
  };
  const split = (b, type) => {
    const mark = /boundary=(?:"([^"]+)"|([^;\s]+))/i.exec(type)?.slice(1).find(Boolean);
    if (!mark) throw new TypeError('the body is no form');
    const t = $.latin(b), out = new FormData();
    let at = t.indexOf(`--${mark}`);
    if (at < 0) throw new TypeError('the body is no form');
    for (;;) {
      at += mark.length + 2;
      if (t.startsWith('--', at)) return out;
      const head = t.indexOf('\r\n\r\n', at), end = t.indexOf(`\r\n--${mark}`, head + 2);
      if (head < 0 || end < 0) throw new TypeError('the form is cut off');
      const lines = $.decode(b.subarray(at, head), 'utf-8'), from = head + 4;
      const un = s => s?.replace(/%0D/gi, '\r').replace(/%0A/gi, '\n').replace(/%22/g, '"');
      const name = un(/;\s*name="([^"]*)"/i.exec(lines)?.[1]), file = un(/;\s*filename="([^"]*)"/i.exec(lines)?.[1]);
      if (name === undefined) throw new TypeError('a part of the form has no name');
      const data = b.subarray(Math.min(from, end), end);
      if (file === undefined) out.append(name, $.decode(data, 'utf-8'));
      else out.append(name, new File([data], file, { type: /content-type:\s*([^\r\n]*)/i.exec(lines)?.[1] ?? 'text/plain' }));
      at = end + 2;
    }
  };
  const Body = {
    get body() { const own = B(this); if (!own.stream && own.bytes) { own.stream = streamOf(own.bytes); if (own.used) S.get(own.stream).disturbed = true; } return own.stream ?? null; },
    get bodyUsed() { return isUsed(B(this)); },
    async text() { return $.decode(await take(this), 'utf-8').replace(/^\uFEFF/, ''); },
    async json() { return JSON.parse($.decode(await take(this), 'utf-8').replace(/^\uFEFF/, '')); },
    async arrayBuffer() { return $.bytes(await take(this)); },
    async bytes() { return new Uint8Array($.bytes(await take(this))); },
    async blob() { const type = this.headers.get('content-type') ?? ''; return new Blob([await take(this)], { type }); },
    async formData() {
      const type = this.headers.get('content-type') ?? '', b = await take(this);
      if (/^\s*multipart\/form-data/i.test(type)) return split(b, type);
      if (!/^\s*application\/x-www-form-urlencoded/i.test(type)) throw new TypeError('the body is no form');
      const out = new FormData();
      for (const [k, v] of parseQuery($.decode(b, 'utf-8'))) out.append(k, v);
      return out;
    },
  };
  const withBody = make => { for (const key of Object.keys(Body)) defineProperty(make.prototype, key, Object.getOwnPropertyDescriptor(Body, key)); };
  const twice = own => {
    if (isUsed(own) || own.stream?.locked) throw new TypeError('the body was read already');
    if (!own.stream) return { ...own };
    const [a, b] = own.stream.tee();
    own.stream = a;
    return { ...own, stream: b };
  };

  const requests = new WeakMap(), R = o => requests.get(o) ?? (() => { throw new TypeError('Illegal invocation'); })();
  const oneOf = (v, all, what) => { v = `${v}`; if (!all.includes(v)) throw new TypeError(`${v} is no ${what}`); return v; };
  const method = m => { m = byteText(m); if (!TOKEN.test(m) || /^(connect|trace|track)$/i.test(m)) throw new TypeError(`${m} is no method`); return /^(get|head|post|put|delete|options)$/i.test(m) ? m.toUpperCase() : m; };
  class Request {
    constructor(input, init = {}) {
      need(arguments, 1, 'Request');
      init ??= {};
      let own, from = null;
      if (input instanceof Request) { from = R(input); own = { ...from }; } else {
        const p = $.url(scalar(input), document.baseURI);
        if (!p) throw new TypeError(`${input} is no address`);
        if (p[2] || p[3]) throw new TypeError('an address with a password cannot be asked for');
        own = { url: p[0], method: 'GET', mode: 'cors', credentials: 'same-origin', cache: 'default', redirect: 'follow', referrer: 'about:client', policy: '', integrity: '', keepalive: false, duplex: 'half', signal: null };
      }
      if ('window' in init && init.window != null) throw new TypeError('window can only be null');
      if (init.referrer !== undefined) {
        const r = `${init.referrer}`;
        if (r === '') own.referrer = 'no-referrer';
        else { const p = $.url(r, document.baseURI); if (!p) throw new TypeError(`${r} is no address`); own.referrer = p[1] === 'about:' || p[10] !== global.origin ? 'about:client' : p[0]; }
      }
      if (init.referrerPolicy !== undefined) own.policy = oneOf(init.referrerPolicy, ['', 'no-referrer', 'no-referrer-when-downgrade', 'same-origin', 'origin', 'strict-origin', 'origin-when-cross-origin', 'strict-origin-when-cross-origin', 'unsafe-url'], 'policy');
      if (init.mode !== undefined) { own.mode = oneOf(init.mode, ['navigate', 'same-origin', 'no-cors', 'cors'], 'mode'); if (own.mode === 'navigate') throw new TypeError('a script cannot go to a page with this'); } else if (own.mode === 'navigate') own.mode = 'same-origin';
      if (init.credentials !== undefined) own.credentials = oneOf(init.credentials, ['omit', 'same-origin', 'include'], 'word for credentials');
      if (init.cache !== undefined) own.cache = oneOf(init.cache, ['default', 'no-store', 'reload', 'no-cache', 'force-cache', 'only-if-cached'], 'word for the store');
      if (own.cache === 'only-if-cached' && own.mode !== 'same-origin') throw new TypeError('only-if-cached is for the same origin');
      if (init.redirect !== undefined) own.redirect = oneOf(init.redirect, ['follow', 'error', 'manual'], 'way to follow');
      if (init.integrity !== undefined) own.integrity = `${init.integrity}`;
      if (init.keepalive !== undefined) own.keepalive = !!init.keepalive;
      if (init.method !== undefined) own.method = method(init.method);
      let signal = from?.signal ?? null;
      if (init.signal !== undefined) { signal = init.signal; if (signal !== null && !$.isSignal(signal)) throw new TypeError('this is no AbortSignal'); }
      own.signal = global.AbortSignal.any(signal ? [signal] : []);
      if (own.mode === 'no-cors' && !['GET', 'HEAD', 'POST'].includes(own.method)) throw new TypeError(`${own.method} needs more than no-cors`);
      own.headers = headsOf(own.mode === 'no-cors' ? 'request-no-cors' : 'request');
      if (init.headers !== undefined) fillHeads(own.headers, init.headers);
      else if (from) for (const [k, v] of H(from.headers).all) own.headers.append(k, v);
      const given = init.body ?? null;
      if ((given !== null || from && B(input).bytes) && ['GET', 'HEAD'].includes(own.method)) throw new TypeError(`${own.method} has no body`);
      let body = { bytes: null, stream: null, used: false };
      if (given !== null) {
        const made = bodyOf(given);
        if (made.stream && init.duplex === undefined) throw new TypeError('a stream needs duplex');
        body = { bytes: made.bytes, stream: made.stream, used: false };
        if (made.type && !own.headers.has('content-type')) own.headers.append('Content-Type', made.type);
      } else if (from) {
        const old = B(input);
        if (isUsed(old)) throw new TypeError('the body was read already');
        body = { ...old };
        if (old.bytes || old.stream) old.used = true;
      }
      requests.set(this, own);
      bodies.set(this, body);
    }
    get method() { return R(this).method; }
    get url() { return R(this).url; }
    get headers() { return R(this).headers; }
    get destination() { return ''; }
    get referrer() { const r = R(this).referrer; return r === 'no-referrer' ? '' : r; }
    get referrerPolicy() { return R(this).policy; }
    get mode() { return R(this).mode; }
    get credentials() { return R(this).credentials; }
    get cache() { return R(this).cache; }
    get redirect() { return R(this).redirect; }
    get integrity() { return R(this).integrity; }
    get keepalive() { return R(this).keepalive; }
    get isReloadNavigation() { return false; }
    get isHistoryNavigation() { return false; }
    get signal() { return R(this).signal; }
    get duplex() { return 'half'; }
    clone() {
      const own = R(this), body = twice(B(this)), out = Object.create(Request.prototype);
      requests.set(out, { ...own, headers: headsOf(H(own.headers).guard, H(own.headers).all), signal: global.AbortSignal.any([own.signal]) });
      bodies.set(out, body);
      return out;
    }
  }
  withBody(Request);
  face(Request);

  const answers = new WeakMap(), A = o => answers.get(o) ?? (() => { throw new TypeError('Illegal invocation'); })();
  const answer = (own, body) => { const r = Object.create(Response.prototype); answers.set(r, { type: 'default', url: '', redirected: false, status: 200, text: '', ...own }); bodies.set(r, { bytes: null, stream: null, used: false, ...body }); return r; };
  class Response {
    constructor(body = null, init = {}) {
      const { status = 200, statusText = '', headers } = init ?? {};
      const code = Math.trunc(+status) & 0xFFFF;
      if (code < 200 || code > 599) throw new RangeError(`${status} is no status`);
      const text = byteText(statusText);
      if (/[^\t\x20-\x7E\x80-\xFF]/.test(text)) throw new TypeError('this is no text for a status');
      const own = { type: 'default', url: '', redirected: false, status: code, text, headers: headsOf('response') };
      if (headers !== undefined) fillHeads(own.headers, headers);
      const made = body === null ? { bytes: null } : bodyOf(body);
      if (body !== null && [204, 205, 304].includes(code)) throw new TypeError(`${code} has no body`);
      if (made.type && !own.headers.has('content-type')) own.headers.append('Content-Type', made.type);
      answers.set(this, own);
      bodies.set(this, { bytes: made.bytes, stream: made.stream ?? null, used: false });
    }
    static error() { return answer({ type: 'error', status: 0, headers: headsOf('immutable') }); }
    static redirect(url, status = 302) {
      need(arguments, 1, 'redirect');
      const p = $.url(scalar(url), document.baseURI);
      if (!p) throw new TypeError(`${url} is no address`);
      if (![301, 302, 303, 307, 308].includes(+status)) throw new RangeError(`${status} leads nowhere`);
      return answer({ status: +status, headers: headsOf('immutable', [['location', p[0]]]) });
    }
    static json(data, init = {}) {
      need(arguments, 1, 'json');
      const text = JSON.stringify(data);
      if (text === undefined) throw new TypeError('this is no JSON');
      const r = new Response(text, init);
      if (!init?.headers || !new Headers(init.headers).has('content-type')) r.headers.set('Content-Type', 'application/json');
      return r;
    }
    get type() { return A(this).type; }
    get url() { return A(this).url; }
    get redirected() { return A(this).redirected; }
    get status() { return A(this).status; }
    get ok() { const s = A(this).status; return s >= 200 && s < 300; }
    get statusText() { return A(this).text; }
    get headers() { return A(this).headers; }
    clone() { const own = A(this); return answer({ ...own, headers: headsOf(H(own.headers).guard, H(own.headers).all) }, twice(B(this))); }
  }
  withBody(Response);
  face(Response);

  // An answer of an address that is here already: `data:`, `blob:`, and `about:`.
  const near = (url, m = 'GET') => {
    const bare = url.split('#')[0];
    if (/^blob:/i.test(url)) {
      const b = blobs.get(bare);
      if (!b || m !== 'GET') return { error: 'there is no such Blob' };
      return { status: 200, text: 'OK', headers: [['Content-Length', `${b.size}`], ...b.type ? [['Content-Type', b.type]] : []], bytes: D(b).bytes, url, kind: 'basic' };
    }
    if (/^data:/i.test(url)) {
      const m = /^data:([^,]*),([^]*)$/i.exec(bare);
      if (!m) return { error: 'this is no data' };
      let type = m[1].trim(), bytes = Uint8Array.from($.latin(new Uint8Array($.encode(m[2]))).replace(/%([0-9a-f]{2})/gi, (_, h) => String.fromCharCode(parseInt(h, 16))), c => c.charCodeAt(0));
      if (/;\s*base64$/i.test(type)) {
        type = type.replace(/;\s*base64$/i, '');
        const b = $.unbase64($.latin(bytes));
        if (!b) return { error: 'this is no Base64' };
        bytes = new Uint8Array(b);
      }
      if (type[0] === ';') type = 'text/plain' + type;
      return { status: 200, text: 'OK', headers: [['Content-Type', type.includes('/') ? type : 'text/plain;charset=US-ASCII']], bytes, url, kind: 'basic' };
    }
    return null;
  };
  // Ask for an address, and call DONE with an answer or an error once it is there. What comes back ends it.
  const made = (error, status, text, heads, bytes, at, kind) => error ? { error } : { status, text, headers: heads, bytes: new Uint8Array(bytes), url: at, kind };
  const ask = (m, url, headers, body, mode, credentials, redirect, [referrer, policy], done) => {
    const here = near(url, m);
    if (here) {
      let live = true;
      $.task(() => { if (live) done(here); });
      return () => { live = false; };
    }
    const id = $.load(m, url, headers.flat(), body, mode, credentials, redirect, referrer, policy, (...a) => done(made(...a)));
    return () => $.stop(id);
  };
  const hashOf = (bytes, integrity) => {
    const all = integrity.trim().split(/\s+/).map(t => /^sha(256|384|512)-([^?]+)/.exec(t)).filter(Boolean);
    if (!all.length) return true;
    const best = Math.max(...all.map(h => +h[1]));
    return all.filter(h => +h[1] === best).some(h => $.base64($.digest(`SHA-${best}`, bytes)) === h[2].replace(/-/g, '+').replace(/_/g, '/'));
  };
  defineProperty(global, 'fetch', { value: function fetch(input, init) {
    return new Promise((yes, no) => {
      need(arguments, 1, 'fetch');
      const r = new Request(input, init), own = R(r), body = B(r);
      const signal = own.signal;
      if (signal.aborted) return no(signal.reason);
      let stop = nothing, over = false;
      const off = $.onAbort(signal, () => { over = true; stop(); no(signal.reason); });
      const bad = text => { off(); no(new TypeError(text)); };
      const send = bytes => {
        if (over) return;
        let mode = own.mode;
        const headers = H(own.headers).all.map(p => [...p]);
        if (own.cache === 'no-store' || own.cache === 'reload') headers.push(['Cache-Control', 'no-cache'], ['Pragma', 'no-cache']);
        else if (own.cache === 'no-cache') headers.push(['Cache-Control', 'max-age=0']);
        stop = ask(own.method, own.url, headers, bytes, mode, own.credentials, own.redirect, [/^(no-referrer|about:client)$/.test(own.referrer) ? '' : own.referrer, own.referrer === 'no-referrer' ? own.referrer : own.policy], a => {
          if (over) return;
          if (a.error) return bad(a.error);
          if (own.integrity && !hashOf(a.bytes, own.integrity)) return bad('the sum of the answer is another one');
          off();
          const closed = a.kind === 'opaque' || a.kind === 'opaqueredirect';
          const empty = closed || own.method === 'HEAD' || [101, 103, 204, 205, 304].includes(a.status);
          yes(answer({
            type: a.kind, status: closed ? 0 : a.status, text: closed ? '' : a.text, url: closed && a.kind === 'opaque' ? '' : a.url.split('#')[0],
            redirected: !closed && a.url.split('#')[0] !== own.url.split('#')[0], headers: headsOf('immutable', closed ? [] : a.headers),
          }, { bytes: empty ? null : a.bytes, signal }));
        });
      };
      if (body.stream) take(r).then(send, e => bad(`${e.message}`)); else send(body.bytes);
    });
  }, writable: true, enumerable: true, configurable: true });

  // XMLHttpRequest.
  class XMLHttpRequestEventTarget extends Target { constructor(key) { $.illegal(key); super(); } }
  face(XMLHttpRequestEventTarget);
  handlers(XMLHttpRequestEventTarget, ['loadstart', 'progress', 'abort', 'error', 'load', 'timeout', 'loadend']);
  class XMLHttpRequestUpload extends XMLHttpRequestEventTarget {}
  face(XMLHttpRequestUpload);
  const KINDS = ['', 'arraybuffer', 'blob', 'document', 'json', 'text'];
  class XMLHttpRequest extends XMLHttpRequestEventTarget {
    #state = 0; #sent = false; #method = 'GET'; #url = ''; #headers = []; #answer = null; #kind = ''; #with = false; #wait = 0; #over = null; #stop = nothing; #upload = new XMLHttpRequestUpload(KEY);
    #given; #timer = 0; #turn = 0; #heard = false; #total = 0;
    constructor() { super(KEY); }
    get readyState() { return this.#state; }
    get upload() { return this.#upload; }
    get status() { return this.#answer?.status ?? 0; }
    get statusText() { return this.#answer?.text ?? ''; }
    get responseURL() { return this.#answer?.url?.split('#')[0] ?? ''; }
    get withCredentials() { return this.#with; }
    set withCredentials(v) { if (this.#state > 1 || this.#sent) fail('InvalidStateError', 'the request is on its way'); this.#with = !!v; }
    get timeout() { return this.#wait; }
    set timeout(v) { this.#wait = v >>> 0; }
    get responseType() { return this.#kind; }
    set responseType(v) { if (this.#state > 2) fail('InvalidStateError', 'the answer is there already'); if (KINDS.includes(`${v}`)) this.#kind = `${v}`; }
    get responseText() { if (this.#kind && this.#kind !== 'text') fail('InvalidStateError', 'the answer is no text'); return this.#state < 3 || !this.#answer ? '' : this.#text(); }
    get responseXML() { if (this.#kind && this.#kind !== 'document') fail('InvalidStateError', 'the answer is no document'); return this.#state === 4 && this.#answer ? this.#document() : null; }
    get response() {
      if (!this.#kind || this.#kind === 'text') return this.#state < 3 || !this.#answer ? '' : this.#text();
      if (this.#state !== 4 || !this.#answer) return null;
      if (this.#given === undefined) {
        const b = this.#answer.bytes;
        if (this.#kind === 'arraybuffer') this.#given = $.bytes(b);
        else if (this.#kind === 'blob') this.#given = new Blob([b], { type: this.#type() });
        else if (this.#kind === 'document') return this.#document();
        else try { this.#given = JSON.parse($.decode(b, 'utf-8').replace(/^\uFEFF/, '')); } catch { this.#given = null; }
      }
      return this.#given;
    }
    #type() { return this.#over ?? this.#answer.headers.findLast(p => p[0].toLowerCase() === 'content-type')?.[1] ?? 'text/xml'; }
    #text() { return this.#answer.cached ??= $.decodeBody(this.#answer.bytes, /charset\s*=\s*["']?([^;"'\s]+)/i.exec(this.#type())?.[1] ?? null); }
    #page = null;
    #document() {
      if (this.#page || !this.#answer.bytes.length) return this.#page;
      const type = this.#type().split(';')[0].trim().toLowerCase();
      if (type === 'text/html') { if (this.#kind !== 'document') return null; } else if (!/^(text|application)\/xml$|\+xml$/.test(type)) return null;
      const d = $.readDocument(this.#text(), type === 'text/html' ? type : ['image/svg+xml', 'application/xhtml+xml', 'text/xml'].includes(type) ? type : 'application/xml');
      if (type !== 'text/html' && d.getElementsByTagName('parsererror').length) return null;
      return this.#page = d;
    }
    #go(state) { this.#state = state; $.tell(this, 'readystatechange'); }
    open(m, url, later = true, user, password) {
      need(arguments, 2, 'open');
      try { m = method(m); } catch (e) { fail(/is no method/.test(e.message) && /^(connect|trace|track)$/i.test(m) ? 'SecurityError' : 'SyntaxError', e.message); }
      const p = $.url(scalar(url), document.baseURI);
      if (!p) fail('SyntaxError', `${url} is no address`);
      if (!later && arguments.length > 2 && (this.#wait || this.#kind)) fail('InvalidAccessError', 'a request that waits has no limit and no kind');
      this.#stop();
      global.clearTimeout(this.#timer);
      this.#turn++;
      this.#sent = false;
      this.#method = m;
      this.#url = p[0];
      this.#headers = [];
      this.#answer = null;
      this.#given = undefined;
      this.#page = null;
      this.#later = arguments.length < 3 || !!later;
      if (this.#state !== 1) this.#go(1);
    }
    #later = true;
    setRequestHeader(k, v) {
      need(arguments, 2, 'setRequestHeader');
      if (this.#state !== 1 || this.#sent) fail('InvalidStateError', 'the request is not open');
      k = byteText(k);
      v = clean(byteText(v));
      if (!TOKEN.test(k) || /[\0\r\n]/.test(v)) fail('SyntaxError', 'this is no header');
      if (refused(k, v)) return;
      const old = this.#headers.find(p => p[0].toLowerCase() === k.toLowerCase());
      if (old) old[1] += `, ${v}`; else this.#headers.push([k, v]);
    }
    send(body = null) {
      if (this.#state !== 1 || this.#sent) fail('InvalidStateError', 'the request is not open');
      let bytes = null;
      if (body !== null && this.#method !== 'GET' && this.#method !== 'HEAD') {
        const made = $.isNode(body) ? { ...bodyOf($.write(body)), type: body.contentType === 'text/html' ? 'text/html;charset=UTF-8' : 'application/xml;charset=UTF-8' } : bodyOf(body);
        bytes = made.bytes;
        const old = this.#headers.find(p => p[0].toLowerCase() === 'content-type');
        if (!old && made.type) this.#headers.push(['Content-Type', made.type]);
        else if (old && (typeof body === 'string' || $.isNode(body))) old[1] = old[1].replace(/(charset\s*=\s*)("?)[^;"\s]+\2/i, (all, a, q) => /utf-8/i.test(all) ? all : `${a}UTF-8`);
      }
      if (!this.#later) return this.#wait4(bytes);
      this.#sent = true;
      this.#heard = false;
      this.#total = bytes?.length ?? 0;
      const turn = ++this.#turn;
      const tell = (o, type, loaded, total) => $.tell(o, type, Progress, { lengthComputable: total > 0, loaded, total });
      this.#stop = ask(this.#method, this.#url, this.#headers, bytes, 'cors', this.#with ? 'include' : 'same-origin', 'follow', ['', ''], a => {
        if (turn !== this.#turn) return;
        global.clearTimeout(this.#timer);
        if (a.error) return this.#end('error');
        if (bytes && !this.#heard) {
          this.#heard = true;
          for (const type of ['progress', 'load', 'loadend']) tell(this.#upload, type, bytes.length, bytes.length);
          if (turn !== this.#turn) return;
        }
        this.#answer = a;
        this.#go(2);
        if (turn !== this.#turn) return;
        const size = a.bytes.length, total = a.headers.some(p => p[0].toLowerCase() === 'content-encoding') ? 0 : size;
        if (size) this.#go(3);
        if (turn !== this.#turn) return;
        if (size) tell(this, 'progress', size, total);
        if (turn !== this.#turn) return;
        this.#sent = false;
        this.#go(4);
        if (turn !== this.#turn) return;
        tell(this, 'load', size, total);
        if (turn === this.#turn) tell(this, 'loadend', size, total);
      });
      if (this.#wait) this.#timer = global.setTimeout(() => { if (turn === this.#turn) { this.#stop(); this.#end('timeout'); } }, this.#wait);
      tell(this, 'loadstart', 0, 0);
      if (bytes && turn === this.#turn) tell(this.#upload, 'loadstart', 0, bytes.length);
    }
    #wait4(bytes) {
      const a = near(this.#url, this.#method) ?? made(...$.loadNow(this.#method, this.#url, this.#headers.flat(), bytes, 'cors', this.#with ? 'include' : 'same-origin', 'follow', '', '', this.#wait || 30000));
      if (!a || a.error) {
        this.#state = 4;
        this.#answer = null;
        fail(a?.error === 'timeout' ? 'TimeoutError' : 'NetworkError', `there is no answer: ${a?.error}`);
      }
      this.#answer = a;
      this.#go(4);
      $.tell(this, 'load', Progress);
      $.tell(this, 'loadend', Progress);
    }
    #end(type) {
      const turn = ++this.#turn;
      this.#sent = false;
      this.#answer = null;
      this.#go(4);
      if (turn !== this.#turn) return;
      if (this.#total && !this.#heard) {
        this.#heard = true;
        $.tell(this.#upload, type, Progress);
        $.tell(this.#upload, 'loadend', Progress);
      }
      $.tell(this, type, Progress);
      if (turn === this.#turn) $.tell(this, 'loadend', Progress);
    }
    abort() {
      this.#stop();
      global.clearTimeout(this.#timer);
      if (this.#state === 1 && this.#sent || this.#state === 2 || this.#state === 3) this.#end('abort');
      if (this.#state === 4) { this.#state = 0; this.#answer = null; }
    }
    getResponseHeader(k) {
      need(arguments, 1, 'getResponseHeader');
      k = `${k}`.toLowerCase();
      if (!this.#answer || /^set-cookie2?$/.test(k)) return null;
      const all = this.#answer.headers.filter(p => p[0].toLowerCase() === k);
      return all.length ? all.map(p => p[1]).join(', ') : null;
    }
    getAllResponseHeaders() {
      if (!this.#answer) return '';
      const all = shownHeads(headsOf('none', this.#answer.headers)).filter(p => !/^set-cookie2?$/.test(p[0]));
      return all.map(p => `${p[0]}: ${p[1]}\r\n`).join('');
    }
    overrideMimeType(type) { need(arguments, 1, 'overrideMimeType'); if (this.#state > 2) fail('InvalidStateError', 'the answer is there already'); this.#over = /^\s*[^\s/;]+\/[^\s/;]+\s*(;|$)/.test(`${type}`) ? `${type}` : 'application/octet-stream'; }
  }
  face(XMLHttpRequest);
  $.constants(XMLHttpRequest, { UNSENT: 0, OPENED: 1, HEADERS_RECEIVED: 2, LOADING: 3, DONE: 4 });
  handlers(XMLHttpRequest, ['readystatechange']);

  // Connections that stay open. Nobody answers them yet, and they say so as they would of a server that is away.
  class CloseEvent extends global.Event {
    #v;
    constructor(type, init = {}) { super(type, init); this.#v = { wasClean: !!init?.wasClean, code: (init?.code ?? 0) & 0xFFFF, reason: `${init?.reason ?? ''}` }; }
    get wasClean() { return this.#v.wasClean; }
    get code() { return this.#v.code; }
    get reason() { return this.#v.reason; }
  }
  face(CloseEvent);
  class WebSocket extends Target {
    #url; #state = 0; binaryType = 'blob';
    constructor(url, protocols = []) {
      need(arguments, 1, 'WebSocket');
      super();
      const p = $.url(scalar(url).replace(/^http/i, 'ws'), document.baseURI.replace(/^http/, 'ws'));
      if (!p || !/^wss?:$/.test(p[1]) || p[9] !== null) fail('SyntaxError', `${url} is no address for this`);
      const all = [].concat(protocols).map(String);
      if (new Set(all.map(t => t.toLowerCase())).size !== all.length || !all.every(t => TOKEN.test(t))) fail('SyntaxError', 'these are no protocols');
      this.#url = p[0];
      $.task(() => { this.#state = 3; $.tell(this, 'error'); $.tell(this, 'close', CloseEvent, { code: 1006 }); });
    }
    get url() { return this.#url; }
    get readyState() { return this.#state; }
    get bufferedAmount() { return 0; }
    get extensions() { return ''; }
    get protocol() { return ''; }
    close() {}
    send() { need(arguments, 1, 'send'); if (this.#state === 0) fail('InvalidStateError', 'the connection is not open'); }
  }
  face(WebSocket);
  $.constants(WebSocket, { CONNECTING: 0, OPEN: 1, CLOSING: 2, CLOSED: 3 });
  handlers(WebSocket, ['open', 'error', 'close', 'message']);
  class EventSource extends Target {
    #url; #state = 0; #with;
    constructor(url, init = {}) {
      need(arguments, 1, 'EventSource');
      super();
      const p = $.url(scalar(url), document.baseURI);
      if (!p) fail('SyntaxError', `${url} is no address`);
      this.#url = p[0];
      this.#with = !!init?.withCredentials;
      $.task(() => { if (this.#state === 2) return; this.#state = 2; $.tell(this, 'error'); });
    }
    get url() { return this.#url; }
    get withCredentials() { return this.#with; }
    get readyState() { return this.#state; }
    close() { this.#state = 2; }
  }
  face(EventSource);
  $.constants(EventSource, { CONNECTING: 0, OPEN: 1, CLOSED: 2 });
  handlers(EventSource, ['open', 'message', 'error']);

  // Points of a picture (HTML, section 8.11). Nothing draws them yet.
  class ImageData {
    #width; #height; #data; #space; #format;
    constructor(first, width, height, settings) {
      need(arguments, 2, 'ImageData');
      const given = ArrayBuffer.isView(first), data = given ? first : null;
      if (!given) [settings, height, width] = [height, width, first];
      const [w, h] = [width >>> 0, height === undefined ? undefined : height >>> 0];
      if (w === 0 || h === 0 || !given && h === undefined) fail('IndexSizeError', 'a picture has a width and a height');
      if (given && (data.length === 0 || data.length % 4)) fail('InvalidStateError', 'a point has four numbers');
      if (given && (data.length / 4 % w || h !== undefined && data.length !== 4 * w * h)) fail('IndexSizeError', 'the numbers do not fill the picture');
      const high = h ?? data.length / 4 / w;
      if (!given && 4 * w * high > 1 << 28) throw new RangeError('the picture is too large');
      this.#width = w; this.#height = high;
      this.#space = settings?.colorSpace ?? 'srgb'; this.#format = settings?.pixelFormat ?? 'rgba-unorm8';
      this.#data = data ?? new Uint8ClampedArray(4 * w * high);
    }
    get width() { return this.#width; }
    get height() { return this.#height; }
    get data() { return this.#data; }
    get colorSpace() { return this.#space; }
    get pixelFormat() { return this.#format; }
  }
  face(ImageData);

  // For workers.
  $.near = near;
  $.made = made;
  $.ask = ask;
  $.bytesOf = b => $.bytes(D(b).bytes);
  // What a copy of these is.
  $.early = v => {
    if (v instanceof File) return new File([v], v.name, { type: v.type, lastModified: v.lastModified });
    if (v instanceof Blob) return new Blob([v], { type: v.type });
    if (v instanceof ImageData) return new ImageData(v.data.slice(), v.width, v.height);
    for (const name of ['DOMPoint', 'DOMPointReadOnly', 'DOMRect', 'DOMRectReadOnly']) {
      const C = global[name];
      if (Object.getPrototypeOf(v) === C.prototype) return name.startsWith('DOMPoint') ? new C(v.x, v.y, v.z, v.w) : new C(v.x, v.y, v.width, v.height);
    }
    return null;
  };
})
