(function ($) {
  'use strict';
  // Dates, numbers, lists, and the order of texts (ECMA-402), as far as a page needs them to show something. Words are
  // English whatever language is asked for, and say so in resolvedOptions(); numbers are parted as that language does.
  const { global, need } = $;
  const { defineProperty } = Object;
  const Intl = {};
  defineProperty(Intl, Symbol.toStringTag, { value: 'Intl', configurable: true });
  defineProperty(global, 'Intl', { value: Intl, writable: true, configurable: true });
  const put = make => {
    defineProperty(make.prototype, Symbol.toStringTag, { value: `Intl.${make.name}`, configurable: true });
    defineProperty(Intl, make.name, { value: make, writable: true, configurable: true });
    return make;
  };

  // Tags of languages.
  const TAG = /^([a-z]{2,3}|[a-z]{5,8})(?:-([a-z]{4}))?(?:-([a-z]{2}|\d{3}))?((?:-(?:[a-z0-9]{5,8}|\d[a-z0-9]{3}))*)((?:-[a-wyz0-9](?:-[a-z0-9]{2,8})+)*)(-x(?:-[a-z0-9]{1,8})+)?$/i;
  const canonical = tag => {
    const m = TAG.exec(tag);
    if (!m) throw new RangeError(`${tag} is no tag of a language`);
    const [, language, script, region, variants, more, own] = m;
    return language.toLowerCase() + (script ? '-' + script[0].toUpperCase() + script.slice(1).toLowerCase() : '') + (region ? '-' + region.toUpperCase() : '')
      + ((variants ?? '') + (more ?? '') + (own ?? '')).toLowerCase();
  };
  const tags = list => {
    if (list === undefined) return [];
    if (typeof list === 'string' || list instanceof Locale) return [canonical(`${list}`)];
    if (list === null) throw new TypeError('null is no list of languages');
    return [...new Set(Array.from(Object(list), t => {
      if (typeof t !== 'string' && typeof t !== 'object' || t === null) throw new TypeError('this is no tag of a language');
      return canonical(`${t}`);
    }))];
  };
  const wanted = list => tags(list)[0] ?? 'en-US';
  // The language of the words that come out.
  const english = tag => /^en-(GB|AU|NZ|IE|IN|ZA)\b/.test(tag) ? 'en-GB' : 'en-US';
  defineProperty(Intl, 'getCanonicalLocales', { value: function getCanonicalLocales(list) { return tags(list); }, writable: true, configurable: true });
  const VALUES = {
    calendar: ['gregory', 'iso8601'], collation: ['default'], numberingSystem: ['latn'],
    currency: 'AUD BRL CAD CHF CNY CZK DKK EUR GBP HKD HUF IDR ILS INR JPY KRW MXN MYR NOK NZD PHP PLN RON RUB SEK SGD THB TRY TWD UAH USD VND ZAR'.split(' '),
    timeZone: 'Africa/Cairo Africa/Johannesburg Africa/Lagos America/Chicago America/Denver America/Los_Angeles America/New_York America/Sao_Paulo Asia/Dubai Asia/Kolkata Asia/Shanghai Asia/Singapore Asia/Tokyo Australia/Sydney Europe/Berlin Europe/London Europe/Moscow Europe/Paris Pacific/Auckland UTC'.split(' '),
    unit: 'acre bit byte celsius centimeter day degree fahrenheit fluid-ounce foot gallon gigabit gigabyte gram hectare hour inch kilobit kilobyte kilogram kilometer liter megabit megabyte meter mile milliliter millimeter millisecond minute month ounce percent petabyte pound second stone terabit terabyte week yard year'.split(' '),
  };
  defineProperty(Intl, 'supportedValuesOf', { value: function supportedValuesOf(key) { if (!Object.hasOwn(VALUES, `${key}`)) throw new RangeError(`there are no values of ${key}`); return [...VALUES[key]]; }, writable: true, configurable: true });
  const supported = { value: function supportedLocalesOf(list) { return tags(list).filter(t => /^en\b/.test(t)); }, writable: true, configurable: true };
  const choice = (options, name, all, usual) => {
    const v = options[name];
    if (v === undefined) return usual;
    const t = `${v}`;
    if (!all.includes(t)) throw new RangeError(`${t} is no value of ${name}`);
    return t;
  };
  const digits = (options, name, low, high, usual) => {
    const v = options[name];
    if (v === undefined) return usual;
    const n = +v;
    if (!(n >= low && n <= high)) throw new RangeError(`${name} is out of its range`);
    return Math.floor(n);
  };

  class Locale {
    #tag;
    constructor(tag, options = {}) {
      if (typeof tag !== 'string' && !(tag instanceof Locale)) throw new TypeError('a language is a text');
      let [, language, script, region] = TAG.exec(canonical(`${tag}`));
      ({ language = language, script = script, region = region } = options);
      const rest = canonical(`${tag}`).replace(/^[a-z]+(-[A-Z][a-z]{3})?(-([A-Z]{2}|\d{3}))?/, '');
      this.#tag = canonical([language, script, region].filter(Boolean).join('-') + rest);
    }
    get baseName() { return this.#tag.replace(/-[a-z0-9]-.*$/, ''); }
    get language() { return TAG.exec(this.#tag)[1]; }
    get script() { return TAG.exec(this.#tag)[2]; }
    get region() { return TAG.exec(this.#tag)[3]; }
    get calendar() { return undefined; }
    get collation() { return undefined; }
    get hourCycle() { return undefined; }
    get caseFirst() { return undefined; }
    get numeric() { return false; }
    get numberingSystem() { return undefined; }
    maximize() { return new Locale(this.#tag); }
    minimize() { return new Locale(this.#tag); }
    getTextInfo() { return { direction: /^(ar|fa|he|ur|yi|ps|sd|ug|dv|ckb)\b/.test(this.#tag) ? 'rtl' : 'ltr' }; }
    getWeekInfo() { return { firstDay: /-(US|CA|JP|IL|BR|IN|KR|MX|TW)\b/.test(this.#tag) ? 7 : 1, weekend: [6, 7], minimalDays: 1 }; }
    toString() { return this.#tag; }
  }
  put(Locale);

  // Numbers.
  // What parts the groups and the fraction in numbers of a language.
  const MARKS = [
    [/^(de-CH|de-LI|it-CH)\b/, '\u2019', '.'], [/^(de-AT)\b/, '\u00A0', ','], [/^(de|es|it|nl|id|tr|da|el|hr|sr|sl|ro|vi|is|pt-BR|ca|gl|eu)\b/, '.', ','],
    [/^fr-CH\b/, '\u202F', ','], [/^fr\b/, '\u202F', ','], [/^(ru|uk|pl|cs|sk|sv|nb|no|nn|fi|hu|bg|lt|lv|et|be|kk|pt)\b/, '\u00A0', ','],
  ];
  const marksOf = tag => { const m = MARKS.find(m => m[0].test(tag)); return m ? [m[1], m[2]] : [',', '.']; };
  const MONEY = { USD: '$', EUR: '\u20AC', GBP: '\u00A3', JPY: '\u00A5', CNY: 'CN\u00A5', INR: '\u20B9', KRW: '\u20A9', ILS: '\u20AA', VND: '\u20AB', BRL: 'R$', CAD: 'CA$', AUD: 'A$', NZD: 'NZ$', HKD: 'HK$', MXN: 'MX$', TWD: 'NT$', PHP: '\u20B1' };
  const MONEY_NAMES = { USD: 'US dollar', EUR: 'euro', GBP: 'British pound', JPY: 'Japanese yen', CNY: 'Chinese yuan', INR: 'Indian rupee', CAD: 'Canadian dollar', AUD: 'Australian dollar', CHF: 'Swiss franc' };
  const WHOLE_MONEY = { JPY: 0, KRW: 0, VND: 0, CLP: 0, ISK: 0, HUF: 2, BHD: 3, KWD: 3, TND: 3, OMR: 3, JOD: 3 };
  const UNITS = {
    acre: 'ac', bit: 'bit', byte: 'byte', celsius: '\u00B0C', centimeter: 'cm', day: 'day', degree: 'deg', fahrenheit: '\u00B0F', foot: 'ft', gallon: 'gal', gigabit: 'Gb', gigabyte: 'GB', gram: 'g', hour: 'hr', inch: 'in', kilobit: 'kb',
    kilobyte: 'kB', kilogram: 'kg', kilometer: 'km', liter: 'L', megabit: 'Mb', megabyte: 'MB', meter: 'm', mile: 'mi', milliliter: 'mL', millimeter: 'mm', millisecond: 'ms', minute: 'min', month: 'mth', ounce: 'oz', percent: '%', petabyte: 'PB',
    pound: 'lb', second: 'sec', stone: 'st', terabit: 'Tb', terabyte: 'TB', week: 'wk', yard: 'yd', year: 'yr', hectare: 'ha', 'fluid-ounce': 'fl oz',
  };
  const MANY = new Set(['day', 'hour', 'month', 'week', 'year']);
  // A number without its sign, as [whole, fraction], with the digits that are asked for.
  const cut = (x, o) => {
    let whole, part = '';
    if (typeof x === 'bigint') whole = `${x}`;
    else if (o.significant) {
      const t = x.toExponential(Math.min(100, o.significant[1] - 1)), [m, e] = t.split('e'), all = m.replace('.', ''), at = +e + 1;
      if (at <= 0) { whole = '0'; part = '0'.repeat(-at) + all; } else { whole = all.slice(0, at).padEnd(at, '0'); part = all.slice(at); }
      if (x === 0) { whole = '0'; part = all.slice(1); }
      const least = Math.max(0, o.significant[0] - (whole === '0' && x !== 0 ? part.match(/^0*/)[0].length * -1 + 0 : whole === '0' ? 1 : whole.length));
      while (part.length > least && part.endsWith('0')) part = part.slice(0, -1);
    } else if (x < 1e21) [whole, part = ''] = x.toFixed(o.fraction[1]).split('.');
    else whole = `${BigInt(x)}`;
    if (o.fraction) while (part.length > o.fraction[0] && part.endsWith('0')) part = part.slice(0, -1);
    if (o.fraction) part = part.padEnd(o.fraction[0], '0');
    return [whole.padStart(o.integer, '0'), part];
  };
  class NumberFormat {
    #o; #format;
    constructor(list, options) {
      const tag = wanted(list);
      options = options === undefined ? {} : Object(options);
      const o = this.#o = { tag, marks: marksOf(tag) };
      o.style = choice(options, 'style', ['decimal', 'percent', 'currency', 'unit'], 'decimal');
      o.currency = options.currency === undefined ? undefined : `${options.currency}`.toUpperCase();
      if (o.currency !== undefined && !/^[A-Z]{3}$/.test(o.currency)) throw new RangeError(`${options.currency} is no currency`);
      if (o.style === 'currency' && o.currency === undefined) throw new TypeError('a currency has to be named');
      o.currencyDisplay = choice(options, 'currencyDisplay', ['code', 'symbol', 'narrowSymbol', 'name'], 'symbol');
      o.currencySign = choice(options, 'currencySign', ['standard', 'accounting'], 'standard');
      o.unit = options.unit === undefined ? undefined : `${options.unit}`;
      if (o.unit !== undefined && !o.unit.split('-per-').every(u => UNITS[u])) throw new RangeError(`${o.unit} is no unit`);
      if (o.style === 'unit' && o.unit === undefined) throw new TypeError('a unit has to be named');
      o.unitDisplay = choice(options, 'unitDisplay', ['short', 'narrow', 'long'], 'short');
      o.notation = choice(options, 'notation', ['standard', 'scientific', 'engineering', 'compact'], 'standard');
      o.compactDisplay = choice(options, 'compactDisplay', ['short', 'long'], 'short');
      o.signDisplay = choice(options, 'signDisplay', ['auto', 'never', 'always', 'exceptZero', 'negative'], 'auto');
      const g = options.useGrouping;
      o.grouping = g === undefined ? o.notation === 'compact' ? 'min2' : 'auto' : g === false || g === 'false' ? false : g === 'min2' ? g : 'auto';
      o.integer = digits(options, 'minimumIntegerDigits', 1, 21, 1);
      const usual = o.style === 'currency' && o.notation === 'standard' ? WHOLE_MONEY[o.currency] ?? 2 : 0;
      const least = digits(options, 'minimumSignificantDigits', 1, 21), most = digits(options, 'maximumSignificantDigits', least ?? 1, 21);
      if (least !== undefined || most !== undefined) o.significant = [least ?? 1, most ?? 21];
      else {
        const top = o.style === 'currency' && o.notation === 'standard' ? usual : o.style === 'percent' ? 0 : 3;
        let low = digits(options, 'minimumFractionDigits', 0, 100), high = digits(options, 'maximumFractionDigits', 0, 100);
        if (o.notation === 'compact' && low === undefined && high === undefined) o.compact = true;
        if (low === undefined) low = Math.min(usual, high ?? usual);
        if (high === undefined) high = Math.max(top, low);
        if (low > high) throw new RangeError('maximumFractionDigits is out of its range');
        o.fraction = [low, high];
      }
    }
    get format() { return this.#format ??= x => this.formatToParts(x).map(p => p.value).join(''); }
    formatToParts(x) {
      const o = this.#o, out = [], add = (type, value) => { if (value) out.push({ type, value }); };
      if (typeof x === 'string') x = /^\s*[+-]?\d{16,}\s*$/.test(x) ? BigInt(x.trim()) : +x;
      else if (typeof x !== 'bigint') x = +x;
      const minus = x < 0 || Object.is(x, -0);
      if (x < 0) x = -x;
      if (o.style === 'percent') x = typeof x === 'bigint' ? x * 100n : x * 100;
      let body = [], after = '', zero = false;
      if (x !== x) body = [['nan', 'NaN']];
      else if (x === Infinity) body = [['infinity', '\u221E']];
      else {
        let own = o, e = 0;
        if (o.notation !== 'standard') {
          x = Number(x);
          const size = x === 0 ? 0 : Math.floor(Math.log10(x) + 1e-12);
          if (o.notation === 'compact') {
            const fit = s => Math.min(4, Math.max(0, Math.floor(s / 3)));
            let step = fit(size);
            const round = n => { const y = x / 10 ** (3 * n); return o.compact ? y < 100 ? +y.toPrecision(2) : Math.round(y) : y; };
            if (o.compact && round(step) >= 1000 && step < 4) step++;
            x = round(step);
            if (o.compact) own = { ...o, fraction: [0, x < 1 ? 20 : 1] };
            after = step ? o.compactDisplay === 'long' ? ' ' + ['', 'thousand', 'million', 'billion', 'trillion'][step] : ['', 'K', 'M', 'B', 'T'][step] : '';
          } else {
            e = o.notation === 'engineering' ? Math.floor(size / 3) * 3 : size;
            x /= 10 ** e;
          }
        }
        const [whole, part] = cut(x, own);
        zero = !/[1-9]/.test(whole + part);
        const [group, point] = o.marks, groups = [];
        if (o.grouping && whole.length > (o.grouping === 'min2' || /^(es|pl|pt-PT)\b/.test(o.tag) ? 4 : 3)) {
          const first = /^(en-IN|hi)\b/.test(o.tag) ? 2 : 3;
          let at = whole.length - 3;
          groups.unshift(whole.slice(at));
          while (at > 0) { groups.unshift(whole.slice(Math.max(0, at - first), at)); at -= first; }
        } else groups.push(whole);
        groups.forEach((g, n) => { if (n) body.push(['group', group]); body.push(['integer', g]); });
        if (part) body.push(['decimal', point], ['fraction', part]);
        if (o.notation === 'scientific' || o.notation === 'engineering') { body.push(['exponentSeparator', 'E']); if (e < 0) body.push(['exponentMinusSign', '-']); body.push(['exponentInteger', `${Math.abs(e)}`]); }
      }
      const s = o.signDisplay, sign = s === 'never' ? '' : minus && !(zero && (s === 'exceptZero' || s === 'negative')) ? '-' : s === 'always' || s === 'exceptZero' && !zero ? '+' : '';
      const local = o.marks[1] === ',', books = o.currencySign === 'accounting' && sign === '-' && o.style === 'currency';
      const money = o.style === 'currency' && (o.currencyDisplay === 'code' ? o.currency : o.currencyDisplay === 'narrowSymbol' ? MONEY[o.currency]?.replace(/^[A-Z]+(?=\W)/, '') ?? o.currency
        : o.currency === 'CAD' && /-CA\b/.test(o.tag) || o.currency === 'AUD' && /-AU\b/.test(o.tag) ? '$' : MONEY[o.currency] ?? o.currency);
      if (books) add('literal', '('); else if (sign) add(sign === '-' ? 'minusSign' : 'plusSign', sign);
      if (money && o.currencyDisplay !== 'name' && !local) { add('currency', money); if (/[A-Z]$/i.test(money)) add('literal', '\u00A0'); }
      for (const [type, value] of body) add(type, value);
      if (after) { if (after[0] === ' ') add('literal', ' '); add('compact', after.trim()); }
      const one = body.length === 1 && body[0][1] === '1';
      if (money && o.currencyDisplay === 'name') { add('literal', ' '); const name = MONEY_NAMES[o.currency] ?? o.currency; add('currency', one || /yen|yuan/.test(name) || name === o.currency ? name : name + 's'); }
      else if (money && local) { add('literal', '\u00A0'); add('currency', money); }
      if (books) add('literal', ')');
      if (o.style === 'percent') { if (local && !/^(it|nl|tr|id|pt)\b/.test(o.tag)) add('literal', '\u00A0'); add('percentSign', '%'); }
      if (o.style === 'unit') {
        const [a, b] = o.unit.split('-per-'), long = o.unitDisplay === 'long', narrow = o.unitDisplay === 'narrow';
        const say = (u, many) => long ? { celsius: many ? 'degrees Celsius' : 'degree Celsius', fahrenheit: many ? 'degrees Fahrenheit' : 'degree Fahrenheit', foot: many ? 'feet' : 'foot', inch: many ? 'inches' : 'inch', percent: 'percent', stone: 'stone' }[u] ?? (many ? u + 's' : u)
          : narrow ? { day: 'd', hour: 'h', minute: 'm', second: 's', week: 'w', month: 'm', year: 'y', byte: 'B', foot: '\u2032', inch: '\u2033' }[u] ?? UNITS[u] : UNITS[u] + (many && MANY.has(u) ? 's' : '');
        const text = say(a, !one) + (b ? long ? ` per ${say(b, false)}` : `/${{ hour: 'h', second: 's', minute: 'min', day: 'd' }[b] ?? UNITS[b]}` : '');
        if (!narrow && !/^[%\u00B0]/.test(text)) add('literal', ' ');
        add('unit', b === 'hour' && a === 'mile' && !long ? 'mph' : text);
      }
      return out;
    }
    formatRange(a, b) { need(arguments, 2, 'formatRange'); const [x, y] = [this.format(a), this.format(b)]; return x === y ? `~${x}` : `${x}\u2013${y}`; }
    resolvedOptions() {
      const o = this.#o, out = { locale: o.tag, numberingSystem: 'latn', style: o.style };
      if (o.style === 'currency') Object.assign(out, { currency: o.currency, currencyDisplay: o.currencyDisplay, currencySign: o.currencySign });
      if (o.style === 'unit') Object.assign(out, { unit: o.unit, unitDisplay: o.unitDisplay });
      out.minimumIntegerDigits = o.integer;
      if (o.fraction) Object.assign(out, { minimumFractionDigits: o.fraction[0], maximumFractionDigits: o.fraction[1] });
      if (o.significant) Object.assign(out, { minimumSignificantDigits: o.significant[0], maximumSignificantDigits: o.significant[1] });
      return Object.assign(out, { useGrouping: o.grouping, notation: o.notation, ...(o.notation === 'compact' ? { compactDisplay: o.compactDisplay } : {}), signDisplay: o.signDisplay, roundingIncrement: 1, roundingMode: 'halfExpand', roundingPriority: 'auto', trailingZeroDisplay: 'auto' });
    }
  }
  // Both can be called without `new`.
  const callable = make => {
    const f = { [make.name]: function (...all) { return new make(...all); } }[make.name];
    f.prototype = make.prototype;
    defineProperty(f, 'prototype', { writable: false, enumerable: false });
    defineProperty(f, 'length', { value: 0, configurable: true });
    defineProperty(make.prototype, 'constructor', { value: f, writable: true, configurable: true, enumerable: false });
    defineProperty(f, 'supportedLocalesOf', supported);
    return put(f);
  };
  callable(NumberFormat);

  // Dates.
  const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
  const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
  const AREAS = { E: 'Eastern', C: 'Central', M: 'Mountain', P: 'Pacific' };
  const DATE = ['weekday', 'year', 'month', 'day'], TIME = ['dayPeriod', 'hour', 'minute', 'second', 'fractionalSecondDigits'];
  const zones = new Map();
  const zoneOf = name => {
    const own = `${name}`, m = /^([+-])(\d\d)(?::?(\d\d))?$/.exec(own);
    if (m) {
      if (+m[2] > 23 || +(m[3] ?? 0) > 59) throw new RangeError(`there is no zone ${own}`);
      const by = (+m[2] * 60 + +(m[3] ?? 0)) * 60000 * (m[1] === '-' ? -1 : 1);
      return { name: `${m[1]}${m[2]}:${m[3] ?? '00'}`, at: () => [by, ''] };
    }
    if (/^(utc|gmt|etc\/(utc|gmt|uct|zulu|universal|greenwich)|zulu|uct)$/i.test(own)) return { name: 'UTC', at: () => [0, 'UTC'] };
    const key = own.toLowerCase();
    if (!zones.has(key)) {
      const right = own.split('/').map(p => p.split('_').map(w => /^(of|es|au|in)$/i.test(w) ? w.toLowerCase() : /^[A-Z]{3}$/.test(w) && !own.includes('/') ? w : w.split('-').map(x => x && x[0].toUpperCase() + x.slice(1).toLowerCase()).join('-')).join('_')).join('/');
      const name = $.zone(right, 0) ? right : $.zone(own, 0) ? own : null;
      if (!name) throw new RangeError(`there is no zone ${own}`);
      zones.set(key, { name, at: t => $.zone(name, t) ?? [0, 'UTC'] });
    }
    return zones.get(key);
  };
  const local = () => { const name = $.timeZone(); try { return zoneOf(name); } catch { return { name, at: t => [-new Date(t).getTimezoneOffset() * 60000, ''] }; } };
  const two = n => `${n}`.padStart(2, '0');
  const zoneName = (kind, [by, short], zone) => {
    const sign = by < 0 ? '-' : '+', all = Math.abs(by) / 60000, h = Math.floor(all / 60), m = all % 60;
    if (zone.name === 'UTC' && !kind.endsWith('Offset')) return kind.startsWith('long') ? 'Coordinated Universal Time' : 'UTC';
    if (kind === 'longOffset') return all ? `GMT${sign}${two(h)}:${two(m)}` : 'GMT';
    const us = /^([ECMP])([SD])T$/.exec(short);
    if (us && kind !== 'shortOffset') {
      const area = AREAS[us[1]];
      return { long: `${area} ${us[2] === 'S' ? 'Standard' : 'Daylight'} Time`, short, shortGeneric: `${us[1]}T`, longGeneric: `${area} Time` }[kind];
    }
    if (kind === 'long' && short === 'GMT') return 'Greenwich Mean Time';
    return all ? `GMT${sign}${h}${m ? ':' + two(m) : ''}` : 'GMT';
  };
  class DateTimeFormat {
    #o; #format;
    constructor(list, options, needs = 'any', usual = 'date') {
      const tag = wanted(list);
      options = options === undefined ? {} : Object(options);
      const o = this.#o = { tag, lang: english(tag), british: english(tag) === 'en-GB' };
      o.zone = options.timeZone === undefined ? local() : zoneOf(options.timeZone);
      const [n, t, l] = ['numeric', '2-digit', 'long'], words = [l, 'short', 'narrow'];
      o.weekday = choice(options, 'weekday', words);
      o.era = choice(options, 'era', words);
      o.year = choice(options, 'year', [n, t]);
      o.month = choice(options, 'month', [n, t, ...words]);
      o.day = choice(options, 'day', [n, t]);
      o.dayPeriod = choice(options, 'dayPeriod', words);
      o.hour = choice(options, 'hour', [n, t]);
      o.minute = choice(options, 'minute', [n, t]);
      o.second = choice(options, 'second', [n, t]);
      o.fractionalSecondDigits = digits(options, 'fractionalSecondDigits', 1, 3);
      o.timeZoneName = choice(options, 'timeZoneName', ['short', l, 'shortOffset', 'longOffset', 'shortGeneric', 'longGeneric']);
      const styles = ['full', l, 'medium', 'short'];
      o.dateStyle = choice(options, 'dateStyle', styles);
      o.timeStyle = choice(options, 'timeStyle', styles);
      const has = names => names.some(k => o[k] !== undefined);
      if (o.dateStyle || o.timeStyle) {
        if (has([...DATE, ...TIME, 'era', 'timeZoneName'])) throw new TypeError('a style goes with no single parts');
        if (needs === 'date' && o.timeStyle || needs === 'time' && o.dateStyle) throw new TypeError('this style does not belong to this part');
        const d = o.dateStyle, s = o.timeStyle;
        if (d) Object.assign(o, d === 'short' ? { year: o.british ? n : t, month: o.british ? t : n, day: o.british ? t : n } : { year: n, month: d === 'medium' ? 'short' : l, day: n }, d === 'full' ? { weekday: l } : {});
        if (s) Object.assign(o, { hour: n, minute: t }, s === 'short' ? {} : { second: t }, s === 'full' ? { timeZoneName: l } : s === l ? { timeZoneName: 'short' } : {});
      } else {
        const empty = !(needs !== 'time' && has(DATE)) && !(needs !== 'date' && has(TIME));
        if (empty && usual !== 'time') Object.assign(o, { year: n, month: n, day: n });
        if (empty && usual !== 'date') Object.assign(o, { hour: n, minute: n, second: n });
      }
      const cycle = choice(options, 'hourCycle', ['h11', 'h12', 'h23', 'h24']);
      if (o.hour) o.cycle = options.hour12 !== undefined ? options.hour12 ? 'h12' : 'h23' : cycle ?? (/^(en-(?!GB|IE|ZA)|en$|hi|ar|ko)/.test(tag) ? 'h12' : 'h23');
    }
    get format() { return this.#format ??= d => this.formatToParts(d).map(p => p.value).join(''); }
    formatToParts(d) {
      const o = this.#o, t = d === undefined ? Date.now() : Number(d);
      if (!(Math.abs(t) <= 8.64e15)) throw new RangeError('this is no time');
      const place = o.zone.at(t), at = new Date(t + place[0]), out = [], add = (type, value) => { const last = out.at(-1); if (type === 'literal' && last?.type === type) last.value += value; else out.push({ type, value }); };
      const num = (v, how) => how === '2-digit' ? two(v % 100) : `${v}`;
      const year = at.getUTCFullYear(), shown = year <= 0 && o.era ? 1 - year : year, month = at.getUTCMonth();
      const day = o.weekday && (o.weekday === 'long' ? DAYS[at.getUTCDay()] : DAYS[at.getUTCDay()].slice(0, o.weekday === 'short' ? 3 : 1));
      const isText = ['long', 'short', 'narrow'].includes(o.month), hasDate = o.year || o.month || o.day;
      const name = isText && (o.month === 'long' ? MONTHS[month] : o.month === 'short' ? o.british && month === 8 ? 'Sept' : MONTHS[month].slice(0, 3) : MONTHS[month][0]);
      if (day) { add('weekday', day); if (hasDate) add('literal', o.british && o.dateStyle !== undefined || o.british && o.weekday === 'long' && isText ? ' ' : ', '); }
      if (isText) {
        const parts = o.british ? [['day', o.day], ['month', o.month], ['year', o.year]] : [['month', o.month], ['day', o.day], ['year', o.year]];
        let first = true;
        for (const [type, how] of parts) {
          if (!how) continue;
          if (!first) add('literal', type === 'year' && o.day && !o.british ? ', ' : ' ');
          add(type, type === 'month' ? name : num(type === 'day' ? at.getUTCDate() : shown, how));
          first = false;
        }
      } else if (hasDate) {
        const parts = o.british ? [['day', o.day], ['month', o.month], ['year', o.year]] : [['month', o.month], ['day', o.day], ['year', o.year]];
        let first = true;
        const wide = o.british && o.year && o.month && o.day;
        for (const [type, how] of parts) {
          if (!how) continue;
          if (!first) add('literal', '/');
          add(type, num(type === 'day' ? at.getUTCDate() : type === 'month' ? month + 1 : shown, wide && type !== 'year' ? '2-digit' : how));
          first = false;
        }
      }
      if (o.era) { add('literal', ' '); add('era', year > 0 ? o.era === 'long' ? 'Anno Domini' : o.era === 'short' ? 'AD' : 'A' : o.era === 'long' ? 'Before Christ' : o.era === 'short' ? 'BC' : 'B'); }
      if (o.hour || o.minute || o.second || o.fractionalSecondDigits) {
        if (out.length) add('literal', o.dateStyle === 'full' || o.dateStyle === 'long' ? ' at ' : ', ');
        const h = at.getUTCHours(), half = o.cycle === 'h12' || o.cycle === 'h11';
        let first = true;
        if (o.hour) { const v = o.cycle === 'h12' ? h % 12 || 12 : o.cycle === 'h11' ? h % 12 : o.cycle === 'h24' ? h || 24 : h; add('hour', o.hour === '2-digit' || !half ? two(v) : `${v}`); first = false; }
        if (o.minute) { if (!first) add('literal', ':'); add('minute', first && !o.second ? num(at.getUTCMinutes(), o.minute) : two(at.getUTCMinutes())); first = false; }
        if (o.second) { if (!first) add('literal', ':'); add('second', first ? num(at.getUTCSeconds(), o.second) : two(at.getUTCSeconds())); first = false; }
        if (o.fractionalSecondDigits) { if (!first) add('literal', '.'); add('fractionalSecond', `${at.getUTCMilliseconds()}`.padStart(3, '0').slice(0, o.fractionalSecondDigits)); }
        if (o.hour && half) { add('literal', ' '); add('dayPeriod', o.british ? h < 12 ? 'am' : 'pm' : h < 12 ? 'AM' : 'PM'); }
      }
      if (o.timeZoneName) { if (out.length) add('literal', o.hour || o.minute || o.second ? ' ' : ', '); add('timeZoneName', zoneName(o.timeZoneName, place, o.zone)); }
      return out;
    }
    formatRange(a, b) { need(arguments, 2, 'formatRange'); const [x, y] = [this.format(a), this.format(b)]; return x === y ? x : `${x} \u2013 ${y}`; }
    formatRangeToParts(a, b) { need(arguments, 2, 'formatRangeToParts'); return [...this.formatToParts(a).map(p => ({ ...p, source: 'startRange' })), { type: 'literal', value: ' \u2013 ', source: 'shared' }, ...this.formatToParts(b).map(p => ({ ...p, source: 'endRange' }))]; }
    resolvedOptions() {
      const o = this.#o, out = { locale: o.lang, calendar: 'gregory', numberingSystem: 'latn', timeZone: o.zone.name };
      if (o.hour) Object.assign(out, { hourCycle: o.cycle, hour12: o.cycle === 'h12' || o.cycle === 'h11' });
      for (const key of o.dateStyle || o.timeStyle ? ['dateStyle', 'timeStyle'] : ['weekday', 'era', 'year', 'month', 'day', ...TIME, 'timeZoneName']) if (o[key] !== undefined) out[key] = o[key];
      return out;
    }
  }
  callable(DateTimeFormat);
  const method = (o, name, f) => defineProperty(o, name, { value: f, writable: true, configurable: true });
  const shownDate = (d, list, options, needs, usual) => { const t = Date.prototype.getTime.call(d); return t !== t ? 'Invalid Date' : new DateTimeFormat(list, options, needs, usual).format(t); };
  method(Date.prototype, 'toLocaleString', function toLocaleString(list, options) { return shownDate(this, list, options, 'any', 'all'); });
  method(Date.prototype, 'toLocaleDateString', function toLocaleDateString(list, options) { return shownDate(this, list, options, 'date', 'date'); });
  method(Date.prototype, 'toLocaleTimeString', function toLocaleTimeString(list, options) { return shownDate(this, list, options, 'time', 'time'); });
  method(Number.prototype, 'toLocaleString', function toLocaleString(list, options) { return new NumberFormat(list, options).format(Number.prototype.valueOf.call(this)); });
  method(BigInt.prototype, 'toLocaleString', function toLocaleString(list, options) { return new NumberFormat(list, options).format(BigInt.prototype.valueOf.call(this)); });

  // The order of texts.
  const MARK = /\p{M}+/gu, FIRST = /^[\p{L}]/u, DIGIT = /^\p{Nd}/u;
  const rank = c => FIRST.test(c) ? 2 : DIGIT.test(c) ? 1 : 0;
  const order = (a, b) => a < b ? -1 : a > b ? 1 : 0;
  const base = (x, y, numeric) => {
    const a = [...x], b = [...y];
    let n = 0, m = 0;
    while (n < a.length && m < b.length) {
      if (numeric && a[n] >= '0' && a[n] <= '9' && b[m] >= '0' && b[m] <= '9') {
        const run = (t, at) => { let to = at; while (t[to] >= '0' && t[to] <= '9') to++; return to; };
        const p = run(a, n), q = run(b, m), v = a.slice(n, p).join('').replace(/^0+(?=.)/, ''), w = b.slice(m, q).join('').replace(/^0+(?=.)/, '');
        const r = v.length - w.length || order(v, w);
        if (r) return Math.sign(r);
        n = p; m = q;
        continue;
      }
      if (a[n] !== b[m]) return order(rank(a[n]), rank(b[m])) || order(a[n], b[m]);
      n++; m++;
    }
    return order(a.length - n, b.length - m);
  };
  const compare = (x, y, o) => {
    if (x === y) return 0;
    let a = x.normalize('NFD'), b = y.normalize('NFD');
    if (o.ignorePunctuation) { a = a.replace(/[\p{P}\p{Z}]/gu, ''); b = b.replace(/[\p{P}\p{Z}]/gu, ''); }
    const c = a.replace(MARK, ''), d = b.replace(MARK, ''), r = base(c.toLowerCase(), d.toLowerCase(), o.numeric);
    if (r || o.sensitivity === 'base') return r;
    if (o.sensitivity !== 'case') { const r = order(a.toLowerCase(), b.toLowerCase()); if (r) return r; }
    if (o.sensitivity === 'accent') return 0;
    for (let n = 0; n < c.length; n++) if (c[n] !== d[n]) { const r = (c[n] === c[n].toLowerCase() ? -1 : 1) * (o.caseFirst === 'upper' ? -1 : 1); return r; }
    return 0;
  };
  class Collator {
    #o; #compare;
    constructor(list, options) {
      options = options === undefined ? {} : Object(options);
      const tag = wanted(list);
      this.#o = { tag, usage: choice(options, 'usage', ['sort', 'search'], 'sort'), sensitivity: choice(options, 'sensitivity', ['base', 'accent', 'case', 'variant'], 'variant'), ignorePunctuation: !!options.ignorePunctuation, numeric: options.numeric === undefined ? /-u-(.*-)?kn(-true)?(?!-false)/.test(tag) : !!options.numeric, caseFirst: choice(options, 'caseFirst', ['upper', 'lower', 'false'], 'false') };
    }
    get compare() { return this.#compare ??= (a, b) => compare(`${a}`, `${b}`, this.#o); }
    resolvedOptions() { const { tag, ...o } = this.#o; return { locale: tag, usage: o.usage, sensitivity: o.sensitivity, ignorePunctuation: o.ignorePunctuation, collation: 'default', numeric: o.numeric, caseFirst: o.caseFirst }; }
  }
  callable(Collator);
  const PLAIN = { sensitivity: 'variant' };
  method(String.prototype, 'localeCompare', function localeCompare(that, list, options) {
    if (this === undefined || this === null) throw new TypeError('this is no text');
    return list === undefined && options === undefined ? compare(`${this}`, `${that}`, PLAIN) : new Collator(list, options).compare(`${this}`, `${that}`);
  });

  class PluralRules {
    #o; #number;
    constructor(list, options) {
      options = options === undefined ? {} : Object(options);
      this.#o = { type: choice(options, 'type', ['cardinal', 'ordinal'], 'cardinal') };
      this.#number = new NumberFormat('en', { ...options, style: 'decimal', useGrouping: false });
    }
    select(x) {
      x = +x;
      const t = this.#number.format(Math.abs(x));
      if (this.#o.type === 'cardinal') return t === '1' ? 'one' : 'other';
      const n = +t, a = n % 10, b = n % 100;
      return a === 1 && b !== 11 ? 'one' : a === 2 && b !== 12 ? 'two' : a === 3 && b !== 13 ? 'few' : 'other';
    }
    selectRange(a, b) { need(arguments, 2, 'selectRange'); void a; return this.select(b); }
    resolvedOptions() { const { minimumIntegerDigits, minimumFractionDigits, maximumFractionDigits } = this.#number.resolvedOptions(); return { locale: 'en-US', type: this.#o.type, minimumIntegerDigits, minimumFractionDigits, maximumFractionDigits, pluralCategories: this.#o.type === 'cardinal' ? ['one', 'other'] : ['few', 'one', 'two', 'other'] }; }
  }
  defineProperty(PluralRules, 'supportedLocalesOf', supported);
  put(PluralRules);

  const SHORT = { second: 'sec.', minute: 'min.', hour: 'hr.', day: 'day', week: 'wk.', month: 'mo.', quarter: 'qtr.', year: 'yr.' };
  const NARROW = { second: 's', minute: 'min', hour: 'h', day: 'd', week: 'w', month: 'mo', quarter: 'q', year: 'y' };
  const AUTO = { day: { '-1': 'yesterday', 0: 'today', 1: 'tomorrow' }, second: { 0: 'now' } };
  for (const u of ['year', 'quarter', 'month', 'week']) AUTO[u] = { '-1': `last ${u}`, 0: `this ${u}`, 1: `next ${u}` };
  for (const u of ['hour', 'minute']) AUTO[u] = { 0: `this ${u}` };
  class RelativeTimeFormat {
    #o; #number;
    constructor(list, options) {
      options = options === undefined ? {} : Object(options);
      this.#o = { style: choice(options, 'style', ['long', 'short', 'narrow'], 'long'), numeric: choice(options, 'numeric', ['always', 'auto'], 'always') };
      this.#number = new NumberFormat('en');
    }
    format(x, unit) { return this.formatToParts(x, unit).map(p => p.value).join(''); }
    formatToParts(x, unit) {
      need(arguments, 2, 'formatToParts');
      x = +x;
      unit = `${unit}`.replace(/s$/, '');
      if (!SHORT[unit]) throw new RangeError(`${unit} is no unit of time`);
      if (!Number.isFinite(x)) throw new RangeError('this is no span of time');
      const { style, numeric } = this.#o, word = numeric === 'auto' && AUTO[unit][Object.is(x, -0) ? 0 : x];
      if (word) return [{ type: 'literal', value: word }];
      const past = x < 0 || Object.is(x, -0), n = Math.abs(x);
      const name = style === 'long' ? unit + (n === 1 ? '' : 's') : style === 'short' ? n !== 1 && (unit === 'day' || unit === 'quarter') ? SHORT[unit].replace(/\.?$/, m => 's' + m) : SHORT[unit] : NARROW[unit];
      const parts = this.#number.formatToParts(n).map(p => ({ ...p, unit })), space = style === 'narrow' ? '' : ' ';
      return [...past ? [] : [{ type: 'literal', value: 'in ' }], ...parts, { type: 'literal', value: `${space}${name}${past ? ' ago' : ''}` }];
    }
    resolvedOptions() { return { locale: 'en-US', ...this.#o, numberingSystem: 'latn' }; }
  }
  defineProperty(RelativeTimeFormat, 'supportedLocalesOf', supported);
  put(RelativeTimeFormat);

  class ListFormat {
    #o;
    constructor(list, options) {
      options = options === undefined ? {} : Object(options);
      const tag = wanted(list);
      this.#o = { tag, type: choice(options, 'type', ['conjunction', 'disjunction', 'unit'], 'conjunction'), style: choice(options, 'style', ['long', 'short', 'narrow'], 'long') };
    }
    format(all) { return this.formatToParts(all).map(p => p.value).join(''); }
    formatToParts(all) {
      const list = all === undefined ? [] : [...all], { type, style, tag } = this.#o, out = [];
      for (const t of list) if (typeof t !== 'string') throw new TypeError('a list has texts alone');
      const word = type === 'unit' ? '' : type === 'disjunction' ? 'or ' : style === 'long' || english(tag) === 'en-GB' ? 'and ' : style === 'short' ? '& ' : '';
      const comma = type === 'unit' && style === 'narrow' ? ' ' : ', ', last = english(tag) === 'en-GB' && word ? ' ' + word : comma + word;
      list.forEach((value, n) => {
        if (n) out.push({ type: 'literal', value: n < list.length - 1 ? comma : list.length === 2 && word ? ' ' + word : last });
        out.push({ type: 'element', value });
      });
      return out;
    }
    resolvedOptions() { return { locale: english(this.#o.tag), type: this.#o.type, style: this.#o.style }; }
  }
  defineProperty(ListFormat, 'supportedLocalesOf', supported);
  put(ListFormat);

  // What is not known by name is given back as it is, which is what `fallback` asks for.
  class DisplayNames {
    #o;
    constructor(list, options) {
      if (options === undefined || options === null) throw new TypeError('the kind of names is missing');
      wanted(list);
      const type = choice(options, 'type', ['language', 'region', 'script', 'currency', 'calendar', 'dateTimeField']);
      if (type === undefined) throw new TypeError('the kind of names is missing');
      this.#o = { type, style: choice(options, 'style', ['long', 'short', 'narrow'], 'long'), fallback: choice(options, 'fallback', ['code', 'none'], 'code') };
    }
    of(code) { code = `${code}`; const name = this.#o.type === 'currency' ? MONEY_NAMES[code.toUpperCase()] : undefined; return name ?? (this.#o.fallback === 'code' ? code : undefined); }
    resolvedOptions() { return { locale: 'en-US', ...this.#o }; }
  }
  defineProperty(DisplayNames, 'supportedLocalesOf', supported);
  put(DisplayNames);

  const LETTER = /\r\n|\p{RI}\p{RI}|\p{Emoji}(?:\p{EMod}|\uFE0F\u20E3?|[\u{E0020}-\u{E007F}]+)?(?:\u200D\p{Emoji}(?:\p{EMod}|\uFE0F)?)*\p{M}*|[^]\p{M}*/gu;
  const WORD = /[\p{L}\p{N}_\p{M}]+(?:['\u2019.][\p{L}\p{N}_\p{M}]+)*|\r\n|[^]/gu, SENTENCE = /[^.!?\n]*(?:[.!?]+["')\]]*\s*|\n|$)/gu;
  class Segmenter {
    #how;
    constructor(list, options) { wanted(list); this.#how = choice(options ?? {}, 'granularity', ['grapheme', 'word', 'sentence'], 'grapheme'); }
    segment(text) {
      const input = `${text}`, how = this.#how;
      const all = function* () {
        for (const m of input.matchAll(how === 'grapheme' ? LETTER : how === 'word' ? WORD : SENTENCE)) {
          if (!m[0]) continue;
          const s = { segment: m[0], index: m.index, input };
          if (how === 'word') s.isWordLike = /[\p{L}\p{N}]/u.test(m[0]);
          yield s;
        }
      };
      return { [Symbol.iterator]: all, containing(n = 0) { for (const s of all()) if (n >= s.index && n < s.index + s.segment.length) return s; return undefined; } };
    }
    resolvedOptions() { return { locale: 'en-US', granularity: this.#how }; }
  }
  defineProperty(Segmenter, 'supportedLocalesOf', supported);
  put(Segmenter);
})
