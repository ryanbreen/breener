(function ($) {
  'use strict';
  // Drawing on a canvas (HTML, section 4.12.5.1). The state is here, and paths are kept in the pixels of the canvas. What
  // is drawn goes to the page's own side at once, as a list of numbers. There are no shadows and no filters yet, and a
  // way of mixing colors that is not known is not taken.
  const { global, need, add, DOMException } = $;
  const fail = (name, text) => { throw new DOMException(text, name); };
  const document = global.document, Canvas = global.HTMLCanvasElement;
  // Workers have none.
  if (!Canvas) return;
  const order = (node, name, numbers, text, bytes, from) => $.canvas(node, name, Float64Array.from(numbers), text, bytes, from);
  const states = new WeakMap(), contexts = new WeakMap(), paths = new WeakMap(), inks = new WeakMap();
  const fine = (...all) => all.every(Number.isFinite);

  const probe = document.createElement('i').style;
  const colors = new Map();
  const colorOf = text => {
    let c = colors.get(text);
    if (c === undefined) {
      const m = /^#(?:([\da-f])([\da-f])([\da-f])|([\da-f]{2})([\da-f]{2})([\da-f]{2}))$/i.exec(text);
      if (m) c = m[1] ? [m[1] + m[1], m[2] + m[2], m[3] + m[3]].map(h => parseInt(h, 16)).concat(255) : [m[4], m[5], m[6]].map(h => parseInt(h, 16)).concat(255);
      else {
        const read = $.color(text);
        c = read ? [...read] : null;
      }
      if (colors.size > 1000) colors.clear();
      colors.set(text, c);
    }
    return c;
  };
  const spell = ([r, g, b, a]) => a === 255 ? '#' + [r, g, b].map(n => n.toString(16).padStart(2, '0')).join('') : `rgba(${r}, ${g}, ${b}, ${+(a / 255).toFixed(3)})`;

  const both = ([a, b, c, d, e, f], [g, h, i, j, k, l]) => [a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f];
  const back = ([a, b, c, d, e, f]) => {
    const n = a * d - b * c;
    return n ? [d / n, -b / n, -c / n, a / n, (c * f - d * e) / n, (b * e - a * f) / n] : null;
  };
  const ONE = [1, 0, 0, 1, 0, 0];
  const matrixOf = m => m ? [m.a ?? m.m11 ?? 1, m.b ?? m.m12 ?? 0, m.c ?? m.m21 ?? 0, m.d ?? m.m22 ?? 1, m.e ?? m.m41 ?? 0, m.f ?? m.m42 ?? 0].map(Number) : ONE;

  // A path: LIST in pixels, AT and FROM in the units that hold now, and M from those to pixels.
  class Trail {
    constructor() { this.list = []; this.at = null; this.from = null; }
    put(kind, m, ...all) {
      this.list.push(kind);
      for (let n = 0; n < all.length; n += 2) this.list.push(m[0] * all[n] + m[2] * all[n + 1] + m[4], m[1] * all[n] + m[3] * all[n + 1] + m[5]);
    }
    move(m, x, y) { this.put(0, m, x, y); this.at = this.from = [x, y]; }
    line(m, x, y) { if (!this.at) return this.move(m, x, y); this.put(1, m, x, y); this.at = [x, y]; }
    close() { if (this.at) { this.list.push(4); this.at = this.from; } }
  }
  const own = (that, face) => paths.get(that) ?? (() => { throw new TypeError(`this is no ${face}`); })();
  const pathOf = {
    closePath() { own(this).trail.close(); },
    moveTo(x, y) { need(arguments, 2, 'moveTo'); x = +x; y = +y; if (fine(x, y)) { const p = own(this); p.trail.move(p.m, x, y); } },
    lineTo(x, y) { need(arguments, 2, 'lineTo'); x = +x; y = +y; if (fine(x, y)) { const p = own(this); p.trail.line(p.m, x, y); } },
    quadraticCurveTo(a, b, x, y) {
      need(arguments, 4, 'quadraticCurveTo');
      [a, b, x, y] = [+a, +b, +x, +y];
      const { trail, m } = own(this);
      if (!fine(a, b, x, y)) return;
      if (!trail.at) trail.move(m, a, b);
      trail.put(2, m, a, b, x, y);
      trail.at = [x, y];
    },
    bezierCurveTo(a, b, c, d, x, y) {
      need(arguments, 6, 'bezierCurveTo');
      [a, b, c, d, x, y] = [+a, +b, +c, +d, +x, +y];
      const { trail, m } = own(this);
      if (!fine(a, b, c, d, x, y)) return;
      if (!trail.at) trail.move(m, a, b);
      trail.put(3, m, a, b, c, d, x, y);
      trail.at = [x, y];
    },
    rect(x, y, w, h) {
      need(arguments, 4, 'rect');
      [x, y, w, h] = [+x, +y, +w, +h];
      const { trail, m } = own(this);
      if (!fine(x, y, w, h)) return;
      trail.move(m, x, y); trail.line(m, x + w, y); trail.line(m, x + w, y + h); trail.line(m, x, y + h); trail.close();
      trail.move(m, x, y);
    },
    roundRect(x, y, w, h, radii = 0) {
      need(arguments, 4, 'roundRect');
      [x, y, w, h] = [+x, +y, +w, +h];
      const { trail, m } = own(this);
      let list = (typeof radii === 'object' && radii !== null && Symbol.iterator in radii ? [...radii] : [radii]).map(r => typeof r === 'object' && r ? [+(r.x ?? 0), +(r.y ?? 0)] : [+r, +r]);
      if (!list.length || list.length > 4) throw new RangeError('there are one to four radii');
      if (!fine(x, y, w, h, ...list.flat())) return;
      if (list.flat().some(r => r < 0)) throw new RangeError('a radius is less than nothing');
      let [a, b = a, c = a, d = b] = list;
      if (w < 0) { x += w; w = -w; [a, b, c, d] = [b, a, d, c]; }
      if (h < 0) { y += h; h = -h; [a, b, c, d] = [d, c, b, a]; }
      const k = Math.min(1, w / (a[0] + b[0]) || 1, h / (b[1] + c[1]) || 1, w / (c[0] + d[0]) || 1, h / (d[1] + a[1]) || 1);
      [a, b, c, d] = [a, b, c, d].map(r => [r[0] * k, r[1] * k]);
      const q = 0.44771525;
      trail.move(m, x + a[0], y);
      trail.line(m, x + w - b[0], y);
      trail.put(3, m, x + w - b[0] * q, y, x + w, y + b[1] * q, x + w, y + b[1]);
      trail.line(m, x + w, y + h - c[1]);
      trail.put(3, m, x + w, y + h - c[1] * q, x + w - c[0] * q, y + h, x + w - c[0], y + h);
      trail.line(m, x + d[0], y + h);
      trail.put(3, m, x + d[0] * q, y + h, x, y + h - d[1] * q, x, y + h - d[1]);
      trail.line(m, x, y + a[1]);
      trail.put(3, m, x, y + a[1] * q, x + a[0] * q, y, x + a[0], y);
      trail.close();
      trail.move(m, x, y);
    },
    arc(x, y, r, from, to, left = false) {
      need(arguments, 5, 'arc');
      if (!fine(+x, +y, +r, +from, +to)) return;
      if (r < 0) fail('IndexSizeError', 'the radius is less than nothing');
      bow(own(this), +x, +y, +r, +r, 0, +from, +to, !!left);
    },
    ellipse(x, y, rx, ry, turn, from, to, left = false) {
      need(arguments, 7, 'ellipse');
      if (!fine(+x, +y, +rx, +ry, +turn, +from, +to)) return;
      if (rx < 0 || ry < 0) fail('IndexSizeError', 'a radius is less than nothing');
      bow(own(this), +x, +y, +rx, +ry, +turn, +from, +to, !!left);
    },
    arcTo(x1, y1, x2, y2, r) {
      need(arguments, 5, 'arcTo');
      [x1, y1, x2, y2, r] = [+x1, +y1, +x2, +y2, +r];
      const p = own(this), { trail, m } = p;
      if (!fine(x1, y1, x2, y2, r)) return;
      if (r < 0) fail('IndexSizeError', 'the radius is less than nothing');
      if (!trail.at) return trail.move(m, x1, y1);
      const [x0, y0] = trail.at;
      const [ax, ay, bx, by] = [x0 - x1, y0 - y1, x2 - x1, y2 - y1], la = Math.hypot(ax, ay), lb = Math.hypot(bx, by), cross = ax * by - ay * bx;
      if (!la || !lb || !r || Math.abs(cross) < 1e-9 * la * lb) return trail.line(m, x1, y1);
      const half = Math.acos(Math.max(-1, Math.min(1, (ax * bx + ay * by) / la / lb))) / 2, long = r / Math.tan(half);
      const [sx, sy, ex, ey] = [x1 + ax / la * long, y1 + ay / la * long, x1 + bx / lb * long, y1 + by / lb * long];
      const far = r / Math.sin(half), dx = ax / la + bx / lb, dy = ay / la + by / lb, d = Math.hypot(dx, dy);
      const [cx, cy] = [x1 + dx / d * far, y1 + dy / d * far];
      bow(p, cx, cy, r, r, 0, Math.atan2(sy - cy, sx - cx), Math.atan2(ey - cy, ex - cx), cross > 0);
    },
  };
  const bow = ({ trail, m }, x, y, rx, ry, turn, from, to, left) => {
    const round = 2 * Math.PI;
    let sweep = to - from;
    if (left ? sweep <= -round : sweep >= round) sweep = left ? -round : round;
    else {
      sweep %= round;
      if (!left && sweep < 0) sweep += round;
      if (left && sweep > 0) sweep -= round;
    }
    const [cos, sin] = [Math.cos(turn), Math.sin(turn)];
    const place = (u, v) => [x + rx * u * cos - ry * v * sin, y + rx * u * sin + ry * v * cos];
    const first = place(Math.cos(from), Math.sin(from));
    if (trail.at) trail.line(m, ...first); else trail.move(m, ...first);
    const count = Math.max(1, Math.ceil(Math.abs(sweep) / (Math.PI / 4) - 1e-9)), step = sweep / count, k = 4 / 3 * Math.tan(step / 4);
    for (let n = 0, a = from; n < count && sweep; n++, a += step) {
      const b = a + step, [ca, sa, cb, sb] = [Math.cos(a), Math.sin(a), Math.cos(b), Math.sin(b)];
      trail.put(3, m, ...place(ca - k * sa, sa + k * ca), ...place(cb + k * sb, sb - k * cb), ...place(cb, sb));
    }
    trail.at = place(Math.cos(from + sweep), Math.sin(from + sweep));
  };

  // The path of a text after SVG.
  const readPath = (trail, text) => {
    const words = /([a-z])|(-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?)|[\s,+]+/giy;
    const all = [];
    for (let m; (m = words.exec(text)) && m[0];) if (m[1]) all.push([m[1]]); else if (m[2]) { if (!all.length) return; all.at(-1).push(+m[2]); }
    const COUNT = { m: 2, l: 2, h: 1, v: 1, c: 6, s: 4, q: 4, t: 2, a: 7, z: 0 };
    let [x, y] = [0, 0], start = [0, 0], last = '', hand = [0, 0];
    const p = { trail, m: ONE };
    for (const [word, ...given] of all) {
      let kind = word.toLowerCase();
      const count = COUNT[kind], near = kind === word;
      if (count === undefined) return;
      if (kind === 'z') { trail.close(); [x, y] = start; last = 'z'; continue; }
      if (kind === 'a') {
        // Two flags can stand together without a space; that is read as it comes only when there are seven numbers for each.
        if (given.length % 7) return;
      }
      for (let n = 0; n + count <= given.length; n += count) {
        const v = given.slice(n, n + count), dx = near ? x : 0, dy = near ? y : 0;
        if (kind === 'h') { x = v[0] + dx; trail.line(ONE, x, y); }
        else if (kind === 'v') { y = v[0] + dy; trail.line(ONE, x, y); }
        else if (kind === 'a') {
          const [rx, ry, turn, large, sweep, ex, ey] = [...v.slice(0, 5), v[5] + dx, v[6] + dy];
          svgArc(p, x, y, Math.abs(rx), Math.abs(ry), turn * Math.PI / 180, !!large, !!sweep, ex, ey);
          [x, y] = [ex, ey];
        } else {
          const q = v.map((n, k) => n + (k % 2 ? dy : dx));
          const [ex, ey] = q.slice(-2);
          if (kind === 'm') { trail.move(ONE, ex, ey); start = [ex, ey]; kind = 'l'; }
          else if (kind === 'l') trail.line(ONE, ex, ey);
          else {
            if (!trail.at) trail.move(ONE, x, y);
            const mirror = (...of) => of.includes(last) ? [2 * x - hand[0], 2 * y - hand[1]] : [x, y];
            if (kind === 'c' || kind === 's') {
              const full = kind === 'c' ? q : [...mirror('c', 's'), ...q];
              trail.put(3, ONE, ...full);
              hand = full.slice(2, 4);
            } else {
              const full = kind === 'q' ? q : [...mirror('q', 't'), ...q];
              trail.put(2, ONE, ...full);
              hand = full.slice(0, 2);
            }
            trail.at = [ex, ey];
          }
          [x, y] = [ex, ey];
        }
        last = kind;
      }
    }
  };
  // SVG 2, appendix B.2.4.
  const svgArc = (p, x1, y1, rx, ry, turn, large, sweep, x2, y2) => {
    if (!rx || !ry) return p.trail.line(ONE, x2, y2);
    const [cos, sin] = [Math.cos(turn), Math.sin(turn)], dx = (x1 - x2) / 2, dy = (y1 - y2) / 2, u = cos * dx + sin * dy, v = -sin * dx + cos * dy;
    const over = Math.sqrt(u * u / rx / rx + v * v / ry / ry);
    if (!over) return;
    if (over > 1) { rx *= over; ry *= over; }
    const k = (large === sweep ? -1 : 1) * Math.sqrt(Math.max(0, (rx * rx * ry * ry - rx * rx * v * v - ry * ry * u * u) / (rx * rx * v * v + ry * ry * u * u)));
    const cu = k * rx * v / ry, cv = -k * ry * u / rx;
    bow(p, cos * cu - sin * cv + (x1 + x2) / 2, sin * cu + cos * cv + (y1 + y2) / 2, rx, ry, turn, Math.atan2((v - cv) / ry, (u - cu) / rx), Math.atan2((-v - cv) / ry, (-u - cu) / rx), !sweep);
    p.trail.at = [x2, y2];
  };

  class Path2D {
    constructor(from) {
      const trail = new Trail();
      paths.set(this, { trail, m: ONE });
      if (from instanceof Path2D) { const t = paths.get(from).trail; trail.list = t.list.slice(); trail.at = t.at; trail.from = t.from; } else if (from !== undefined) readPath(trail, `${from}`);
    }
    addPath(path, m) {
      need(arguments, 1, 'addPath');
      const from = own(path, 'Path2D').trail, to = own(this).trail;
      moved(from.list, matrixOf(m), to.list);
      to.at ??= from.at; to.from ??= from.from;
    }
  }
  // A list of numbers of a path, with its points moved, at the end of another one.
  const moved = (list, m, out = []) => {
    for (let n = 0; n < list.length;) {
      const kind = list[n++];
      out.push(kind);
      for (let k = kind === 4 ? 0 : Math.max(1, kind); k > 0; k--, n += 2) out.push(m[0] * list[n] + m[2] * list[n + 1] + m[4], m[1] * list[n] + m[3] * list[n + 1] + m[5]);
    }
    return out;
  };

  class CanvasGradient {
    constructor(key, kind, numbers) { if (key !== inks) throw new TypeError('Illegal constructor'); inks.set(this, { kind, numbers, stops: [] }); }
    addColorStop(at, color) {
      need(arguments, 2, 'addColorStop');
      if (!Number.isFinite(at = +at)) throw new TypeError('a number is not finite');
      if (at < 0 || at > 1) fail('IndexSizeError', 'a stop is between 0 and 1');
      const c = colorOf(`${color}`) ?? fail('SyntaxError', `${color} is no color`), { stops } = inks.get(this);
      const n = stops.findIndex(s => s[0] > at);
      stops.splice(n < 0 ? stops.length : n, 0, [at, ...c]);
    }
  }
  class CanvasPattern {
    constructor(key, source, x, y) { if (key !== inks) throw new TypeError('Illegal constructor'); inks.set(this, { kind: 3, source, again: [x, y], m: ONE }); }
    setTransform(m) { inks.get(this).m = matrixOf(m); }
  }
  class TextMetrics {
    #v;
    constructor(key, v) { if (key !== inks) throw new TypeError('Illegal constructor'); this.#v = v; }
    get width() { return this.#v.width; }
    get actualBoundingBoxLeft() { return this.#v.left; }
    get actualBoundingBoxRight() { return this.#v.right; }
    get actualBoundingBoxAscent() { return this.#v.up; }
    get actualBoundingBoxDescent() { return this.#v.down; }
    get fontBoundingBoxAscent() { return this.#v.ascent; }
    get fontBoundingBoxDescent() { return this.#v.descent; }
    get emHeightAscent() { return this.#v.ascent; }
    get emHeightDescent() { return this.#v.descent; }
    get hangingBaseline() { return this.#v.ascent * 0.8; }
    get alphabeticBaseline() { return this.#v.zero; }
    get ideographicBaseline() { return -this.#v.descent; }
  }

  const fresh = () => ({
    m: ONE, alpha: 1, mode: 'source-over', fill: [0, 0, 0, 255], stroke: [0, 0, 0, 255], smooth: true, quality: 'low', shadowX: 0, shadowY: 0, blur: 0, shadow: 'rgba(0, 0, 0, 0)',
    width: 1, cap: 'butt', join: 'miter', miter: 10, dashes: [], start: 0, font: '10px sans-serif', fontParts: 'sans-serif\n400\nnormal\n10px', size: 10, align: 'start', base: 'alphabetic', direction: 'inherit',
    letter: '0px', word: '0px', kerning: 'auto', stretch: 'normal', caps: 'normal', rendering: 'auto', lang: 'inherit',
  });
  const MODES = ['source-over', 'destination-out', 'destination-over', 'source-atop', 'lighter', 'copy', 'source-in', 'source-out', 'destination-in', 'destination-atop', 'xor', 'multiply', 'screen'];
  const begin = (node, c) => {
    c.now = fresh(); c.stack = []; c.path.trail = new Trail(); c.path.m = ONE;
    order(node, 'size', [node.width, node.height]);
  };
  const of = that => contexts.get(that) ?? (() => { throw new TypeError('this is no CanvasRenderingContext2D'); })();

  // What a picture is: its size, and how the page's own side finds it. Null for one that shows nothing.
  const sourceOf = s => {
    if (s instanceof Canvas) {
      if (!s.width || !s.height) fail('InvalidStateError', 'the canvas has no size');
      if (!states.has(s)) s.getContext('2d');
      return { w: s.width, h: s.height, from: s };
    }
    if (s instanceof global.HTMLImageElement) {
      if (!s.complete) return null;
      if (!s.naturalWidth) { if (s.currentSrc || s.src) fail('InvalidStateError', 'the picture is broken'); return null; }
      return { w: s.naturalWidth, h: s.naturalHeight, url: s.currentSrc || s.src };
    }
    if (s instanceof global.HTMLVideoElement || s instanceof global.SVGElement) return null;
    throw new TypeError('this is nothing that can be drawn');
  };
  // The ink of a style, as numbers. ALPHA counts for all of it.
  const inkOf = (c, ink, alpha) => {
    const weak = a => a * alpha;
    if (Array.isArray(ink)) return { numbers: [0, ink[0], ink[1], ink[2], weak(ink[3])] };
    const i = inks.get(ink);
    const inverse = m => back(m) ?? [0, 0, 0, 0, 0, 0];
    if (i.kind === 3) return { numbers: [3, ...inverse(both(c.now.m, i.m)), 0, 0, i.source.w, i.source.h, +i.again[0], +i.again[1], +c.now.smooth, alpha], url: i.source.url, from: i.source.from };
    if (!i.stops.length) return { numbers: [0, 0, 0, 0, 0] };
    return { numbers: [i.kind, ...inverse(c.now.m), ...i.numbers, i.stops.length, ...i.stops.flatMap(s => [s[0], s[1], s[2], s[3], weak(s[4])])] };
  };
  const paint = (c, name, head, ink, tail) => order(c.node, name, [...head, ...ink.numbers, ...tail], ink.url ?? '', undefined, ink.from);
  const mode = c => MODES.indexOf(c.now.mode);
  const fillList = (c, list, rule, ink = inkOf(c, c.now.fill, c.now.alpha), way = mode(c)) => { if (list.length) paint(c, 'fill', [rule === 'evenodd' ? 1 : 0, way], ink, list); };
  const strokeList = (c, list) => {
    const s = c.now;
    if (list.length) paint(c, 'stroke', [mode(c)], inkOf(c, s.stroke, s.alpha), [...s.m, s.width, ['butt', 'round', 'square'].indexOf(s.cap), ['miter', 'round', 'bevel'].indexOf(s.join), s.miter, s.start, s.dashes.length, ...s.dashes, ...list]);
  };
  const box = (m, x, y, w, h) => { const t = new Trail(); t.move(m, x, y); t.line(m, x + w, y); t.line(m, x + w, y + h); t.line(m, x, y + h); t.close(); return t.list; };
  const given = (c, all) => all[0] instanceof Path2D ? [moved(paths.get(all[0]).trail.list, c.now.m), ...all.slice(1)] : [c.path.trail.list, ...all];
  const ruleOf = r => { if (r !== undefined && r !== 'nonzero' && r !== 'evenodd') throw new TypeError(`${r} is no rule`); return r; };
  const write = (c, text, x, y, most, stroked) => {
    const s = c.now;
    text = `${text}`.replace(/[\t\n\f\r]/g, ' ');
    if (!fine(x, y) || most !== undefined && !(most > 0)) return;
    const out = new Float64Array(order(c.node, 'text', [1], s.fontParts + '\n' + text)), width = out[0], k = most !== undefined && width > most ? most / width : 1;
    const m = both(s.m, [k, 0, 0, 1, x - across(s, width * k), y + down(s, out[1], out[2])]);
    const list = moved(out.subarray(7), m);
    if (stroked) strokeList(c, list); else fillList(c, list);
  };
  const across = (s, width) => s.align === 'center' ? width / 2 : s.align === 'right' || s.align === (s.direction === 'rtl' ? 'start' : 'end') ? width : 0;
  const down = (s, up, low) => ({ top: up, hanging: up * 0.8, middle: (up - low) / 2, alphabetic: 0, ideographic: -low, bottom: -low })[s.base];

  class CanvasRenderingContext2D {
    constructor(key, node) {
      if (key !== inks) throw new TypeError('Illegal constructor');
      const c = { node, path: { trail: null, m: ONE }, now: null, stack: [] };
      contexts.set(this, c);
      paths.set(this, c.path);
    }
    get canvas() { return of(this).node; }
    getContextAttributes() { of(this); return { alpha: true, colorSpace: 'srgb', desynchronized: false, willReadFrequently: false }; }
    isContextLost() { return of(this), false; }
    save() { const c = of(this); c.stack.push({ ...c.now }); order(c.node, 'save', []); }
    restore() { const c = of(this), s = c.stack.pop(); if (s) { c.now = s; c.path.m = s.m; order(c.node, 'restore', []); } }
    reset() { const c = of(this); begin(c.node, c); }
    scale(x, y) { need(arguments, 2, 'scale'); turn(this, [+x, 0, 0, +y, 0, 0]); }
    rotate(a) { need(arguments, 1, 'rotate'); turn(this, [Math.cos(a), Math.sin(a), -Math.sin(a), Math.cos(a), 0, 0]); }
    translate(x, y) { need(arguments, 2, 'translate'); turn(this, [1, 0, 0, 1, +x, +y]); }
    transform(...m) { need(m, 6, 'transform'); turn(this, m.slice(0, 6).map(Number)); }
    setTransform(...m) {
      const now = m.length > 1 ? (need(m, 6, 'setTransform'), m.slice(0, 6).map(Number)) : matrixOf(m[0]), c = of(this);
      if (fine(...now)) c.now.m = c.path.m = now;
    }
    resetTransform() { const c = of(this); c.now.m = c.path.m = ONE; }
    getTransform() { return new global.DOMMatrix(of(this).now.m); }

    get globalAlpha() { return of(this).now.alpha; }
    set globalAlpha(v) { v = +v; if (v >= 0 && v <= 1) of(this).now.alpha = v; }
    get globalCompositeOperation() { return of(this).now.mode; }
    set globalCompositeOperation(v) { if (MODES.includes(`${v}`)) of(this).now.mode = `${v}`; }
    get fillStyle() { return said(of(this).now.fill); }
    set fillStyle(v) { const s = of(this).now; s.fill = inkFrom(v) ?? s.fill; }
    get strokeStyle() { return said(of(this).now.stroke); }
    set strokeStyle(v) { const s = of(this).now; s.stroke = inkFrom(v) ?? s.stroke; }
    createLinearGradient(a, b, c, d) { need(arguments, 4, 'createLinearGradient'); return new CanvasGradient(inks, 1, real(a, b, c, d)); }
    createRadialGradient(a, b, r, c, d, s) {
      need(arguments, 6, 'createRadialGradient');
      const all = real(a, b, r, c, d, s);
      if (all[2] < 0 || all[5] < 0) fail('IndexSizeError', 'a radius is less than nothing');
      return new CanvasGradient(inks, 2, all);
    }
    createPattern(source, how) {
      need(arguments, 2, 'createPattern');
      how = how === null ? '' : `${how}`;
      if (!['', 'repeat', 'repeat-x', 'repeat-y', 'no-repeat'].includes(how)) fail('SyntaxError', `${how} is no way to repeat`);
      const s = sourceOf(source);
      return s && new CanvasPattern(inks, s, how === '' || how === 'repeat' || how === 'repeat-x', how === '' || how === 'repeat' || how === 'repeat-y');
    }

    beginPath() { of(this).path.trail = new Trail(); }
    fill(...all) { const c = of(this), [list, rule] = given(c, all); fillList(c, list, ruleOf(rule)); }
    stroke(...all) { const c = of(this); strokeList(c, given(c, all)[0]); }
    clip(...all) { const c = of(this), [list, rule] = given(c, all); order(c.node, 'clip', [ruleOf(rule) === 'evenodd' ? 1 : 0, ...list]); }
    isPointInPath(...all) { const c = of(this), [list, x, y, rule] = given(c, all); return isInside(list, +x, +y, ruleOf(rule) === 'evenodd'); }
    clearRect(x, y, w, h) { need(arguments, 4, 'clearRect'); const c = of(this); if (fine(+x, +y, +w, +h)) fillList(c, box(c.now.m, +x, +y, +w, +h), '', { numbers: [0, 0, 0, 0, 255] }, 1); }
    fillRect(x, y, w, h) { need(arguments, 4, 'fillRect'); const c = of(this); if (fine(+x, +y, +w, +h)) fillList(c, box(c.now.m, +x, +y, +w, +h)); }
    strokeRect(x, y, w, h) { need(arguments, 4, 'strokeRect'); const c = of(this); if (fine(+x, +y, +w, +h)) strokeList(c, box(c.now.m, +x, +y, +w, +h)); }
    fillText(text, x, y, most) { need(arguments, 3, 'fillText'); write(of(this), text, +x, +y, most === undefined ? undefined : +most, false); }
    strokeText(text, x, y, most) { need(arguments, 3, 'strokeText'); write(of(this), text, +x, +y, most === undefined ? undefined : +most, true); }
    measureText(text) {
      need(arguments, 1, 'measureText');
      const c = of(this), s = c.now, [width, up, low, left, top, right, bottom] = new Float64Array(order(c.node, 'text', [0], s.fontParts + '\n' + `${text}`.replace(/[\t\n\f\r]/g, ' ')));
      const from = across(s, width), zero = down(s, up, low);
      return new TextMetrics(inks, { width, left: from - left, right: right - from, up: -top - zero, down: bottom + zero, ascent: up - zero, descent: low + zero, zero: -zero });
    }
    drawImage(source, ...v) {
      need(arguments, 3, 'drawImage');
      const c = of(this), s = sourceOf(source);
      v = v.map(Number);
      if (![2, 4, 8].includes(v.length)) throw new TypeError('a picture is drawn with two, four, or eight numbers');
      if (!s || !fine(...v)) return;
      let [sx, sy, sw, sh, dx, dy, dw, dh] = v.length === 8 ? v : [0, 0, s.w, s.h, v[0], v[1], v[2] ?? s.w, v[3] ?? s.h];
      if (sw < 0) { sx += sw; sw = -sw; }
      if (sh < 0) { sy += sh; sh = -sh; }
      if (dw < 0) { dx += dw; dw = -dw; }
      if (dh < 0) { dy += dh; dh = -dh; }
      if (!sw || !sh || !dw || !dh) return;
      const m = back(both(c.now.m, [dw / sw, 0, 0, dh / sh, dx - sx * dw / sw, dy - sy * dh / sh]));
      if (!m) return;
      fillList(c, box(c.now.m, dx, dy, dw, dh), '', { numbers: [3, ...m, sx, sy, sw, sh, 0, 0, +c.now.smooth, c.now.alpha], url: s.url, from: s.from });
    }
    createImageData(w, h) {
      need(arguments, 1, 'createImageData');
      if (w instanceof global.ImageData) return new global.ImageData(w.width, w.height);
      need(arguments, 2, 'createImageData');
      return new global.ImageData(Math.abs(Math.trunc(w)), Math.abs(Math.trunc(h)));
    }
    getImageData(x, y, w, h) {
      need(arguments, 4, 'getImageData');
      [x, y, w, h] = real(x, y, w, h).map(Math.trunc);
      if (!w || !h) fail('IndexSizeError', 'there is nothing to read');
      if (w < 0) { x += w; w = -w; }
      if (h < 0) { y += h; h = -h; }
      if (w > 16384 || h > 16384 || w * h > 1 << 24) throw new RangeError('the part is too large');
      const c = of(this), out = order(c.node, 'read', [x, y, w, h]);
      if (!out) fail('SecurityError', 'the canvas has a picture from elsewhere');
      return new global.ImageData(new Uint8ClampedArray(out), w, h);
    }
    putImageData(image, x, y, px = 0, py = 0, pw = image.width, ph = image.height) {
      need(arguments, 3, 'putImageData');
      if (!(image instanceof global.ImageData)) throw new TypeError('this is no ImageData');
      [x, y, px, py, pw, ph] = real(x, y, px, py, pw, ph).map(Math.trunc);
      if (pw < 0) { px += pw; pw = -pw; }
      if (ph < 0) { py += ph; ph = -ph; }
      order(of(this).node, 'write', [image.width, x, y, px, py, pw, ph], '', image.data);
    }

    get lineWidth() { return of(this).now.width; }
    set lineWidth(v) { v = +v; if (v > 0 && v < Infinity) of(this).now.width = v; }
    get miterLimit() { return of(this).now.miter; }
    set miterLimit(v) { v = +v; if (v > 0 && v < Infinity) of(this).now.miter = v; }
    get lineDashOffset() { return of(this).now.start; }
    set lineDashOffset(v) { v = +v; if (Number.isFinite(v)) of(this).now.start = v; }
    setLineDash(list) {
      need(arguments, 1, 'setLineDash');
      list = [...list].map(Number);
      if (list.every(n => n >= 0 && n < Infinity)) of(this).now.dashes = list.length % 2 ? [...list, ...list] : list;
    }
    getLineDash() { return [...of(this).now.dashes]; }
    get font() { return of(this).now.font; }
    set font(v) {
      const s = of(this).now;
      probe.font = '';
      probe.font = `${v}`;
      if (!probe.fontSize) return;
      const size = parseFloat(probe.fontSize), unit = probe.fontSize.replace(/^[\d.]+/, '').toLowerCase();
      const px = size * ({ px: 1, pt: 4 / 3, em: s.size, rem: 16, '%': s.size / 100, pc: 16, in: 96, cm: 96 / 2.54, mm: 9.6 / 2.54 }[unit] ?? 1);
      if (!Number.isFinite(px)) return;
      s.size = px;
      const style = probe.fontStyle || 'normal', weight = probe.fontWeight || '400';
      s.fontParts = `${probe.fontFamily}\n${weight}\n${style}\n${px}px`;
      s.font = `${style === 'normal' ? '' : style + ' '}${weight === 'normal' || weight === '400' ? '' : (weight === '700' ? 'bold' : weight) + ' '}${px}px ${probe.fontFamily}`;
    }
  }
  const turn = (that, m) => { const c = of(that); if (fine(...m)) c.now.m = c.path.m = both(c.now.m, m); };
  const real = (...all) => all.map(n => { n = +n; if (!Number.isFinite(n)) throw new TypeError('a number is not finite'); return n; });
  const said = ink => Array.isArray(ink) ? spell(ink) : ink;
  const inkFrom = v => v instanceof CanvasGradient || v instanceof CanvasPattern ? v : colorOf(`${v}`);
  // How often the lines of a path go round a point. Curves count as some short lines.
  const isInside = (list, x, y, even) => {
    let count = 0, [ax, ay, sx, sy] = [0, 0, 0, 0];
    const line = (bx, by) => {
      if (ay <= y !== by <= y && (bx - ax) * (y - ay) / (by - ay) + ax > x) count += by > ay ? 1 : -1;
      [ax, ay] = [bx, by];
    };
    for (let n = 0; n < list.length;) {
      const kind = list[n++];
      if (kind === 4) { line(sx, sy); continue; }
      const p = list.slice(n, n += 2 * Math.max(1, kind));
      if (kind === 0) { line(sx, sy); [ax, ay] = [sx, sy] = p; } else if (kind === 1) line(...p);
      else {
        const q = [ax, ay, ...p];
        for (let k = 1; k <= 16; k++) {
          const t = k / 16, u = 1 - t, w = kind === 2 ? [u * u, 2 * u * t, t * t] : [u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t];
          line(w.reduce((a, f, i) => a + f * q[2 * i], 0), w.reduce((a, f, i) => a + f * q[2 * i + 1], 0));
        }
      }
    }
    line(sx, sy);
    return even ? count % 2 !== 0 : count !== 0;
  };
  for (const [name, key, words] of [
    ['lineCap', 'cap', ['butt', 'round', 'square']], ['lineJoin', 'join', ['round', 'bevel', 'miter']], ['textAlign', 'align', ['start', 'end', 'left', 'right', 'center']],
    ['textBaseline', 'base', ['top', 'hanging', 'middle', 'alphabetic', 'ideographic', 'bottom']], ['direction', 'direction', ['ltr', 'rtl', 'inherit']], ['imageSmoothingQuality', 'quality', ['low', 'medium', 'high']],
  ]) Object.defineProperty(CanvasRenderingContext2D.prototype, name, { get() { return of(this).now[key]; }, set(v) { if (words.includes(`${v}`)) of(this).now[key] = `${v}`; }, enumerable: true, configurable: true });
  Object.defineProperty(CanvasRenderingContext2D.prototype, 'imageSmoothingEnabled', { get() { return of(this).now.smooth; }, set(v) { of(this).now.smooth = !!v; }, enumerable: true, configurable: true });
  for (const make of [CanvasRenderingContext2D, Path2D]) for (const name of Object.keys(pathOf)) Object.defineProperty(make.prototype, name, { value: pathOf[name], writable: true, enumerable: true, configurable: true });
  for (const make of [CanvasRenderingContext2D, Path2D, CanvasGradient, CanvasPattern, TextMetrics]) $.face(make);

  add('HTMLCanvasElement', {
    getContext(kind) {
      need(arguments, 1, 'getContext');
      if (`${kind}` !== '2d') return null;
      let s = states.get(this);
      if (!s) {
        states.set(this, s = new CanvasRenderingContext2D(inks, this));
        begin(this, contexts.get(s));
      }
      return s;
    },
    toDataURL() {
      if (!this.width || !this.height) return 'data:,';
      if (!states.has(this)) this.getContext('2d');
      const out = order(this, 'png', []);
      if (!out) fail('SecurityError', 'the canvas has a picture from elsewhere');
      return 'data:image/png;base64,' + $.base64(new Uint8Array(out));
    },
    toBlob(f) {
      need(arguments, 1, 'toBlob');
      if (typeof f !== 'function') throw new TypeError('the argument is no function');
      if (!this.width || !this.height) return $.task(() => f(null));
      if (!states.has(this)) this.getContext('2d');
      const out = order(this, 'png', []);
      if (!out) fail('SecurityError', 'the canvas has a picture from elsewhere');
      $.task(() => f(new global.Blob([out], { type: 'image/png' })));
    },
  });
  // A new size, even the same one, makes the canvas empty.
  for (const name of ['width', 'height']) {
    const old = Object.getOwnPropertyDescriptor(Canvas.prototype, name);
    Object.defineProperty(Canvas.prototype, name, { ...old, set(v) { old.set.call(this, v); const s = states.get(this); if (s) begin(this, contexts.get(s)); } });
  }
})
