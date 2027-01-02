(function ($) {
  'use strict';
  // The rules of sheets as objects (CSSOM, section 6). A sheet is kept as the texts of its rules; what changes is
  // written again, and the cascade reads it from there.
  const { global, KEY, need, scalar, face, add, DOMException } = $;
  const { defineProperty } = Object;
  const fail = (name, text) => { throw new DOMException(text, name); };
  const document = global.document;

  // The next place behind a string, a comment, an escape, or a block that begins at AT.
  const past = (t, at) => {
    const c = t[at];
    if (c === '\\') return at + 2;
    if (c === '/' && t[at + 1] === '*') {
      const end = t.indexOf('*/', at + 2);
      return end < 0 ? t.length : end + 2;
    }
    if (c === '"' || c === "'") {
      let n = at + 1;
      while (n < t.length && t[n] !== c && t[n] !== '\n') n += t[n] === '\\' ? 2 : 1;
      return n + 1;
    }
    if (c === '(' || c === '[' || c === '{') {
      const end = { '(': ')', '[': ']', '{': '}' }[c];
      if (c === '(' && /url$/i.test(t.slice(Math.max(0, at - 3), at)) && !/^\s*["']/.test(t.slice(at + 1, at + 20))) {
        let n = at + 1;
        while (n < t.length && t[n] !== ')') n += t[n] === '\\' ? 2 : 1;
        return n + 1;
      }
      let n = at + 1;
      while (n < t.length && t[n] !== end) n = past(t, n);
      return n + 1;
    }
    return at + 1;
  };
  const bare = t => t.replace(/\/\*[^]*?\*\//g, '').trim();
  // The rules of a text, each with what stands before its block and what stands in it.
  const split = (t, inside = false) => {
    const out = [];
    let at = 0;
    while (at < t.length) {
      if (/\s/.test(t[at]) || t[at] === ';' && inside) { at++; continue; }
      if (t.startsWith('/*', at)) { at = past(t, at); continue; }
      if (t.startsWith('<!--', at)) { at += 4; continue; }
      if (t.startsWith('-->', at)) { at += 3; continue; }
      const from = at, isAt = t[at] === '@';
      let n = at;
      while (n < t.length && t[n] !== '{' && !(t[n] === ';' && (isAt || inside))) n = past(t, n);
      if (n >= t.length) {
        out.push({ head: bare(t.slice(from)), body: null, isAt });
        break;
      }
      if (t[n] === ';') {
        out.push({ head: bare(t.slice(from, n)), body: null, isAt });
        at = n + 1;
        continue;
      }
      const end = past(t, n);
      out.push({ head: bare(t.slice(from, n)), body: t.slice(n + 1, t[end - 1] === '}' ? end - 1 : end), isAt });
      at = end;
    }
    return out;
  };

  class MediaList {
    #all; #tell;
    constructor(key, text, tell) { $.illegal(key); this.#tell = tell; this.#set(text); }
    #set(text) { this.#all = bare(scalar(text)) ? text.split(',').map(t => t.trim().replace(/\s+/g, ' ')) : []; this.#all.forEach((t, n) => { this[n] = t; }); }
    get mediaText() { return this.#all.join(', '); }
    set mediaText(v) { this.#set(v ?? ''); this.#tell(); }
    get length() { return this.#all.length; }
    item(n) { return this.#all[n >>> 0] ?? null; }
    appendMedium(m) { if (!this.#all.includes(m)) { this.#set([...this.#all, m].join(', ')); this.#tell(); } }
    deleteMedium(m) { if (!this.#all.includes(m)) fail('NotFoundError', `${m} is not in the list`); this.#set(this.#all.filter(x => x !== m).join(', ')); this.#tell(); }
    toString() { return this.mediaText; }
    [Symbol.iterator]() { return this.#all.values(); }
  }
  face(MediaList);
  class CSSRuleList {
    constructor(key) { $.illegal(key); }
    get length() { return lists.get(this).length; }
    item(n) { return lists.get(this)[n >>> 0] ?? null; }
    [Symbol.iterator]() { return lists.get(this).values(); }
  }
  face(CSSRuleList);
  const lists = new WeakMap();
  const listOf = all => {
    const plain = new CSSRuleList(KEY);
    const p = new Proxy(plain, {
      get: (o, key) => typeof key === 'string' && /^\d+$/.test(key) ? all[key] : Reflect.get(o, key, p),
      has: (o, key) => typeof key === 'string' && /^\d+$/.test(key) ? key in all : Reflect.has(o, key),
      ownKeys: o => [...Object.keys(all), ...Reflect.ownKeys(o)],
      getOwnPropertyDescriptor: (o, key) => typeof key === 'string' && key in all && /^\d+$/.test(key) ? { value: all[key], writable: false, enumerable: true, configurable: true } : Reflect.getOwnPropertyDescriptor(o, key),
    });
    lists.set(p, all);
    return p;
  };

  // What each rule is inside: its head, its declarations, its rules, and whom it tells of a change.
  const insides = new WeakMap(), I = o => insides.get(o) ?? (() => { throw new TypeError('Illegal invocation'); })();
  const indent = t => t.split('\n').map(l => '  ' + l).join('\n');
  class CSSRule {
    constructor(key, own) { $.illegal(key); insides.set(this, own); }
    get cssText() { return I(this).text(); }
    set cssText(v) {}
    get parentRule() { return I(this).parent; }
    get parentStyleSheet() { return I(this).sheet; }
    get type() { return I(this).type; }
  }
  face(CSSRule);
  $.constants(CSSRule, { STYLE_RULE: 1, CHARSET_RULE: 2, IMPORT_RULE: 3, MEDIA_RULE: 4, FONT_FACE_RULE: 5, PAGE_RULE: 6, KEYFRAMES_RULE: 7, KEYFRAME_RULE: 8, MARGIN_RULE: 9, NAMESPACE_RULE: 10, COUNTER_STYLE_RULE: 11, SUPPORTS_RULE: 12 });
  const insert = (own, text, at, make) => {
    at >>>= 0;
    const found = split(scalar(text), own.nested);
    if (found.length !== 1) fail('SyntaxError', 'this is no rule');
    if (at > own.rules.length) fail('IndexSizeError', 'the place is behind the end');
    const rule = make(found[0]);
    if (!rule) fail('SyntaxError', `this is no rule: ${`${text}`.slice(0, 80)}`);
    own.rules.splice(at, 0, rule);
    own.changed(at === own.rules.length - 1 ? rule : null);
    return at;
  };
  const drop = (own, at) => {
    at >>>= 0;
    if (at >= own.rules.length) fail('IndexSizeError', 'there is no such rule');
    const [gone] = own.rules.splice(at, 1);
    Object.assign(I(gone), { parent: null, sheet: null, changed() {} });
    own.changed(null);
  };
  class CSSGroupingRule extends CSSRule {
    get cssRules() { const own = I(this); return own.list ??= listOf(own.rules); }
    insertRule(text, at = 0) { need(arguments, 1, 'insertRule'); const own = I(this); return insert(own, text, at, r => build(r, own.sheet, this, own.nested || own.type === 1)); }
    deleteRule(at) { need(arguments, 1, 'deleteRule'); drop(I(this), at); }
  }
  face(CSSGroupingRule);
  const styled = own => own.style ??= $.styleOf(own.body, () => { own.body = null; own.changed(null); });
  const declared = own => own.body === null || own.style ? own.style.cssText : (own.body = styled(own).cssText, own.body);
  const setStyle = (own, v) => { styled(own).cssText = v; };
  class CSSStyleRule extends CSSGroupingRule {
    get selectorText() { return I(this).head; }
    set selectorText(v) { v = scalar(v); if (valid(v)) { I(this).head = v.trim(); I(this).changed(null); } }
    get style() { return styled(I(this)); }
    set style(v) { setStyle(I(this), v); }
  }
  face(CSSStyleRule);
  const valid = text => { try { return !!text.trim() && ($.supports(`selector(${text})`) || text.split(',').length > 1 || text.includes('::') || text.includes('&') || (document.createDocumentFragment().querySelector(text), true)); } catch { return false; } };
  class CSSConditionRule extends CSSGroupingRule { get conditionText() { return I(this).cond; } }
  face(CSSConditionRule);
  class CSSMediaRule extends CSSConditionRule {
    get media() { const own = I(this); return own.media ??= new MediaList(KEY, own.cond, () => { own.cond = own.media.mediaText; own.head = `@media ${own.cond}`; own.changed(null); }); }
    get matches() { return $.media(I(this).cond); }
  }
  face(CSSMediaRule);
  class CSSSupportsRule extends CSSConditionRule { get matches() { return $.supports(I(this).cond); } }
  face(CSSSupportsRule);
  class CSSContainerRule extends CSSConditionRule {
    get containerName() { return /^(?!not\b)[\w-]+(?=\s|$)/.exec(I(this).cond)?.[0] ?? ''; }
    get containerQuery() { return I(this).cond.slice(this.containerName.length).trim(); }
  }
  face(CSSContainerRule);
  class CSSLayerBlockRule extends CSSGroupingRule { get name() { return I(this).cond; } }
  face(CSSLayerBlockRule);
  class CSSLayerStatementRule extends CSSRule { get nameList() { return Object.freeze(I(this).cond.split(',').map(t => t.trim())); } }
  face(CSSLayerStatementRule);
  class CSSScopeRule extends CSSGroupingRule {}
  face(CSSScopeRule);
  class CSSStartingStyleRule extends CSSGroupingRule {}
  face(CSSStartingStyleRule);
  class CSSImportRule extends CSSRule {
    get href() { return /^(?:url\(\s*)?["']?([^"')\s]*)/i.exec(I(this).cond)?.[1] ?? ''; }
    get media() { return new MediaList(KEY, I(this).cond.replace(/^(?:url\([^)]*\)|"[^"]*"|'[^']*')/i, '').trim(), () => {}); }
    get styleSheet() { return null; }
    get layerName() { return null; }
    get supportsText() { return null; }
  }
  face(CSSImportRule);
  class CSSNamespaceRule extends CSSRule {
    get namespaceURI() { return /["']([^"']*)["']|url\(([^)]*)\)/.exec(I(this).cond)?.slice(1).find(Boolean) ?? ''; }
    get prefix() { return /^([\w-]+)\s+(?:["']|url)/.exec(I(this).cond)?.[1] ?? ''; }
  }
  face(CSSNamespaceRule);
  const withStyle = name => ({ [name]: class extends CSSRule { get style() { return styled(I(this)); } set style(v) { setStyle(I(this), v); } } })[name];
  const CSSFontFaceRule = face(withStyle('CSSFontFaceRule')), CSSPageRule = face(withStyle('CSSPageRule'));
  add('CSSPageRule', { get selectorText() { return I(this).cond; } });
  class CSSPropertyRule extends CSSRule {
    get name() { return I(this).cond; }
    get syntax() { return inBody(this, 'syntax')?.replace(/^["']|["']$/g, '') ?? ''; }
    get inherits() { return inBody(this, 'inherits') === 'true'; }
    get initialValue() { return inBody(this, 'initial-value'); }
  }
  const inBody = (r, name) => new RegExp(`(?:^|[;\\s{])${name}\\s*:\\s*([^;}]*)`, 'i').exec(I(r).body)?.[1].trim() ?? null;
  face(CSSPropertyRule);
  class CSSCounterStyleRule extends CSSRule { get name() { return I(this).cond; } get system() { return inBody(this, 'system') ?? ''; } get symbols() { return inBody(this, 'symbols') ?? ''; } }
  face(CSSCounterStyleRule);
  class CSSKeyframeRule extends CSSRule {
    get keyText() { return I(this).head; }
    set keyText(v) { I(this).head = `${v}`; I(this).changed(null); }
    get style() { return styled(I(this)); }
    set style(v) { setStyle(I(this), v); }
  }
  face(CSSKeyframeRule);
  const stepKey = t => t.split(',').map(k => ({ from: '0%', to: '100%' })[k.trim().toLowerCase()] ?? k.trim()).join(', ');
  class CSSKeyframesRule extends CSSRule {
    get name() { return I(this).cond; }
    set name(v) { const own = I(this); own.cond = `${v}`; own.head = `@keyframes ${v}`; own.changed(null); }
    get cssRules() { const own = I(this); return own.list ??= listOf(own.rules); }
    get length() { return I(this).rules.length; }
    appendRule(text) { const own = I(this), [r] = split(`${text}`); if (r?.body !== null && r) { own.rules.push(frameRule(r, own.sheet, this)); own.changed(null); } }
    deleteRule(key) { const own = I(this), at = own.rules.findLastIndex(r => r.keyText === stepKey(`${key}`)); if (at >= 0) drop(own, at); }
    findRule(key) { return I(this).rules.findLast(r => r.keyText === stepKey(`${key}`)) ?? null; }
  }
  face(CSSKeyframesRule);
  const frameRule = (r, sheet, parent) => {
    const own = { type: 8, head: stepKey(r.head), body: r.body, sheet, parent, changed: () => I(parent).changed(null), text: () => `${own.head} { ${declared(own)} }` };
    return new CSSKeyframeRule(KEY, own);
  };

  const GROUPS = {
    media: [CSSMediaRule, 4], supports: [CSSSupportsRule, 12], container: [CSSContainerRule, 0], layer: [CSSLayerBlockRule, 0], scope: [CSSScopeRule, 0], 'starting-style': [CSSStartingStyleRule, 0],
  };
  const PLAIN = {
    'font-face': [CSSFontFaceRule, 5], page: [CSSPageRule, 6], property: [CSSPropertyRule, 0], 'counter-style': [CSSCounterStyleRule, 11],
  };
  // A rule as an object, or null when it is none.
  const build = (r, sheet, parent, nested = false) => {
    const own = {
      head: r.head, body: r.body, sheet, parent, nested, type: 0, cond: '', rules: [], style: null,
      changed: () => parent ? I(parent).changed(null) : sheet && sheets.get(sheet).changed(null),
    };
    const fill = text => { for (const s of split(text, nested)) { const made = build(s, sheet, rule, nested); if (made) own.rules.push(made); } };
    let rule = null;
    const block = (first, more) => `${first} {${more.length ? '\n' + more.map(m => indent(m)).join('\n') + '\n' : ' '}}`;
    if (r.isAt) {
      const [, name, rest] = /^@([-\w]+)\s*([^]*)$/.exec(r.head) ?? [];
      if (!name) return null;
      const kind = name.toLowerCase().replace(/^-webkit-|^-moz-/, '');
      own.cond = rest.trim().replace(/\s+/g, ' ');
      if (GROUPS[kind] && r.body !== null) {
        own.type = GROUPS[kind][1];
        rule = new GROUPS[kind][0](KEY, own);
        fill(r.body);
        own.text = () => block(`@${kind}${own.cond ? ' ' + own.cond : ''}`, own.rules.map(x => x.cssText));
        own.source = () => `${own.head}{${own.rules.map(source).join('\n')}}`;
      } else if (kind === 'keyframes' && r.body !== null) {
        own.type = 7;
        own.cond = own.cond.replace(/^["']|["']$/g, '');
        rule = new CSSKeyframesRule(KEY, own);
        for (const s of split(r.body)) if (s.body !== null && !s.isAt) own.rules.push(frameRule(s, sheet, rule));
        own.text = () => block(`@keyframes ${own.cond}`, own.rules.map(x => x.cssText));
        own.source = () => `${own.head}{${own.rules.map(source).join('\n')}}`;
      } else if (PLAIN[kind] && r.body !== null) {
        own.type = PLAIN[kind][1];
        rule = new PLAIN[kind][0](KEY, own);
        const raw = kind === 'property' || kind === 'counter-style';
        own.text = () => `@${kind}${own.cond ? ' ' + own.cond : ''} { ${raw || kind === 'font-face' && !own.style ? own.body.trim().replace(/\s+/g, ' ') : declared(own)} }`;
      } else if (kind === 'layer' && r.body === null) {
        rule = new CSSLayerStatementRule(KEY, own);
        own.text = () => `@layer ${own.cond};`;
      } else if (kind === 'import' && r.body === null) {
        own.type = 3;
        rule = new CSSImportRule(KEY, own);
        own.text = () => `@import ${own.cond};`;
      } else if (kind === 'namespace' && r.body === null) {
        own.type = 10;
        rule = new CSSNamespaceRule(KEY, own);
        own.text = () => `@namespace ${own.cond};`;
      } else return null;
      return rule;
    }
    if (r.body === null || !r.head || !nested && !valid(r.head)) return null;
    own.type = 1;
    rule = new CSSStyleRule(KEY, own);
    // Rules that stand in this one.
    if (/[{]/.test(r.body)) {
      const plain = [];
      let at = 0;
      const t = r.body;
      for (let n = 0, from = 0; n <= t.length;) {
        if (n === t.length || t[n] === ';') { plain.push(t.slice(from, n)); from = ++n; continue; }
        if (t[n] === '{') {
          const end = past(t, n), made = build({ head: bare(t.slice(from, n)), body: t.slice(n + 1, end - 1), isAt: bare(t.slice(from, n))[0] === '@' }, sheet, rule, true);
          if (made) own.rules.push(made);
          from = n = end;
          continue;
        }
        n = past(t, n);
      }
      void at;
      own.body = plain.filter(p => bare(p)).join(';');
    }
    own.text = () => own.rules.length ? `${own.head} {\n${[declared(own), ...own.rules.map(x => x.cssText)].filter(Boolean).map(indent).join('\n')}\n}` : `${own.head} { ${declared(own) ? declared(own) + ' ' : ''}}`;
    own.source = () => `${own.head}{${own.body ?? own.style.cssText}${own.rules.length ? ';' + own.rules.map(source).join('\n') : ''}}`;
    return rule;
  };
  // What the cascade gets: as it was written, unless a script changed it.
  const source = r => { const own = I(r); return own.source ? own.source() : own.style ? r.cssText : own.type === 8 || own.body !== null && !own.cond && own.type !== 5 ? `${own.head}{${own.body}}` : own.body !== null ? `${own.head}{${own.body}}` : `${own.head};`; };

  class StyleSheet {
    constructor(key) { $.illegal(key); }
    get type() { return 'text/css'; }
    get href() { return sheets.get(this).href; }
    get ownerNode() { return sheets.get(this).node; }
    get parentStyleSheet() { return null; }
    get title() { return sheets.get(this).node?.getAttribute('title') || null; }
    get media() { const own = sheets.get(this); return own.media ??= new MediaList(KEY, own.node?.getAttribute('media') ?? own.query ?? '', () => own.node ? own.node.setAttribute('media', own.media.mediaText) : own.changed(null)); }
    get disabled() { return sheets.get(this).off; }
    set disabled(v) { const own = sheets.get(this); if (own.off === !!v) return; own.off = !!v; own.changed(null); }
  }
  face(StyleSheet);
  const sheets = new WeakMap();
  const rulesOf = s => {
    const own = sheets.get(s);
    if (own.closed) fail('SecurityError', 'the sheet is of another origin');
    return own;
  };
  const fresh = (s, given) => {
    const own = {
      node: null, href: null, query: null, off: false, closed: false, made: false, rules: null, text: '', ...given,
      // All that the cascade gets. One that was only added to is not put together anew.
      changed(added) {
        if (own.rules) own.text = added && own.text !== null && !own.off ? own.text + '\n' + source(added) : own.rules.map(source).join('\n');
        own.show();
      },
    };
    sheets.set(s, own);
    defineProperty(own, 'rules', {
      get() { if (!own.all) { own.all = []; own.text ??= $.sheet(own.node) ?? ''; for (const r of split(own.text)) { const made = build(r, s, null); if (made) own.all.push(made); } } return own.all; },
      set(v) { own.all = v; },
    });
    return own;
  };
  const used = new Map();
  class CSSStyleSheet extends StyleSheet {
    constructor(options = {}) {
      super(KEY);
      if (options === KEY) return;
      const { media = '', disabled = false } = options ?? {};
      const own = fresh(this, { made: true, off: !!disabled, query: typeof media === 'string' ? media : media.mediaText, show: () => { for (const [n, all] of used) if (all.includes(this)) show(n, all); } });
      own.doc = document;
    }
    get ownerRule() { return null; }
    get cssRules() { const own = rulesOf(this); return own.list ??= listOf(own.rules); }
    get rules() { return this.cssRules; }
    insertRule(text, at = 0) {
      need(arguments, 1, 'insertRule');
      const own = rulesOf(this);
      if (own.made && /^\s*@import/i.test(text)) fail('SyntaxError', 'no other sheet can be named here');
      return insert(own, text, at, r => build(r, this, null));
    }
    deleteRule(at) { need(arguments, 1, 'deleteRule'); drop(rulesOf(this), at); }
    addRule(selector = 'undefined', block = 'undefined', at = rulesOf(this).rules.length) { this.insertRule(`${selector} { ${block} }`, at); return -1; }
    removeRule(at = 0) { this.deleteRule(at); }
    replaceSync(text) {
      need(arguments, 1, 'replaceSync');
      const own = sheets.get(this);
      if (!own.made) fail('NotAllowedError', 'only a sheet that a script made can be replaced');
      own.text = scalar(text).replace(/@import[^;]*;/gi, '');
      own.rules = null;
      own.list = undefined;
      own.show();
    }
    async replace(text) { need(arguments, 1, 'replace'); this.replaceSync(text); return this; }
  }
  face(CSSStyleSheet);
  const textOf = s => { const own = sheets.get(s); return own.off ? '' : own.query ? `@media ${own.query}{${own.text}}` : own.text; };
  // The sheets that a document or a shadow tree took over, with one of Breener's own for fonts.
  let extra = '';
  const show = (n, all) => $.useSheets(n, n === document && extra ? [extra, ...all.map(textOf)] : all.map(textOf));
  $.ownSheet = () => text => { extra = text; show(document, used.get(document) ?? []); };
  const taken = new WeakMap();
  const adopted = {
    get adoptedStyleSheets() {
      if (!taken.has(this)) {
        const all = [], n = this;
        const check = s => { if (!sheets.has(s)) throw new TypeError('this is no sheet'); if (!sheets.get(s).made) fail('NotAllowedError', 'only a sheet that a script made can be taken over'); return s; };
        const tell = () => { if (all.length) used.set(n, all); else used.delete(n); show(n, all); };
        taken.set(this, { all, check, tell, list: new Proxy(all, {
          set(o, key, v) { if (typeof key === 'string' && /^\d+$/.test(key)) check(v); const ok = Reflect.set(o, key, v); tell(); return ok; },
          deleteProperty(o, key) { const ok = Reflect.deleteProperty(o, key); return ok; },
        }) });
      }
      return taken.get(this).list;
    },
    set adoptedStyleSheets(v) {
      void this.adoptedStyleSheets;
      const { all, check, tell } = taken.get(this), next = [...v].map(check);
      if (next.length === all.length && next.every((s, n) => s === all[n])) return;
      all.splice(0, all.length, ...next);
      tell();
    },
    get styleSheets() {
      const root = this, all = () => $.isPage(root) || root.nodeType === 11 ? [...root.querySelectorAll('style, link[rel~=stylesheet i]')].map(sheetOf).filter(Boolean) : [];
      const plain = Object.create(StyleSheetList.prototype);
      return new Proxy(plain, {
        get: (o, key) => key === 'length' ? all().length : typeof key === 'string' && /^\d+$/.test(key) ? all()[key] : key === 'item' ? n => all()[n >>> 0] ?? null : key === Symbol.iterator ? () => all().values() : Reflect.get(o, key),
        has: (o, key) => typeof key === 'string' && /^\d+$/.test(key) ? key < all().length : Reflect.has(o, key),
        ownKeys: () => Object.keys(all()),
        getOwnPropertyDescriptor: (o, key) => typeof key === 'string' && /^\d+$/.test(key) && key < all().length ? { value: all()[key], enumerable: true, configurable: true, writable: false } : undefined,
      });
    },
  };
  class StyleSheetList { constructor(key) { $.illegal(key); } get length() { return 0; } item() { return null; } *[Symbol.iterator]() {} }
  face(StyleSheetList);
  add('Document', adopted);
  add('ShadowRoot', adopted);

  // The sheet of an element.
  const known = new WeakMap();
  const sheetOf = n => {
    const isLink = n.localName === 'link';
    if (!n.isConnected || isLink && (!n.relList.contains('stylesheet') || n.hasAttribute('disabled')) || !isLink && !/^(text\/css)?$/i.test(n.getAttribute('type') ?? '')) return null;
    const mark = $.sheetMark(n);
    if (mark === null) return null;
    let own = known.get(n);
    if (own && sheets.get(own).shown === mark) return own;
    const s = new CSSStyleSheet(KEY);
    const inside = fresh(s, {
      node: n, href: isLink ? n.href : null, text: null, shown: mark,
      closed: isLink && !n.hasAttribute('crossorigin') && $.url(n.href)?.[10] !== global.origin && !n.href.startsWith('data:'),
      show() { $.sheet(n, inside.off ? '' : inside.text); inside.shown = $.sheetMark(n); },
    });
    known.set(n, s);
    return s;
  };
  const OFF = new WeakSet();
  const sheet = {
    get sheet() { return sheetOf(this); },
    get disabled() { return sheetOf(this)?.disabled ?? false; },
    set disabled(v) { const s = sheetOf(this); if (s) s.disabled = v; },
  };
  void OFF;
  add('HTMLStyleElement', sheet);
  add('SVGStyleElement', sheet);
  add('HTMLLinkElement', { get sheet() { return sheetOf(this); } });
  add('CSSStyleDeclaration', { get parentRule() { return null; } });

  // CSS.escape and CSS.supports (CSSOM, section 8; Conditional Rules, section 6).
  const CSS = Object.create({});
  const all = {
    escape(text) {
      need(arguments, 1, 'escape');
      text = `${text}`;
      let out = '';
      for (let n = 0; n < text.length; n++) {
        const c = text[n], code = text.charCodeAt(n);
        if (code === 0) out += '\uFFFD';
        else if (code < 32 || code === 127 || /\d/.test(c) && (n === 0 || n === 1 && text[0] === '-')) out += `\\${code.toString(16)} `;
        else if (c === '-' && text.length === 1) out += '\\-';
        else out += code >= 128 || /[-\w]/.test(c) ? c : '\\' + c;
      }
      return out;
    },
    supports(a, b) {
      need(arguments, 1, 'supports');
      if (arguments.length > 1) return !/[;{}]/.test(b) && !/!\s*important/i.test(b) && $.supports(`(${a}: ${b})`);
      return $.supports(`${a}`) || $.supports(`(${a})`);
    },
    registerProperty(p) {
      const text = `@property ${p.name} { syntax: ${JSON.stringify(p.syntax ?? '*')}; inherits: ${!!p.inherits}; ${p.initialValue === undefined ? '' : `initial-value: ${p.initialValue};`} }`;
      const s = new CSSStyleSheet();
      s.replaceSync(text);
      document.adoptedStyleSheets = [...document.adoptedStyleSheets, s];
    },
  };
  for (const key in all) defineProperty(CSS, key, { value: all[key], writable: true, enumerable: true, configurable: true });
  defineProperty(CSS, Symbol.toStringTag, { value: 'CSS', configurable: true });
  defineProperty(global, 'CSS', { value: CSS, writable: true, configurable: true });
})
