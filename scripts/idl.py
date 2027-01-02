#!/usr/bin/env python3
"""Write crates/script/src/glue.rs from the standards' own descriptions of their interfaces (crates/script/idl/).

  scripts/idl.py             write it
  scripts/idl.py --missing   say which members have no function yet, as INTERFACE.MEMBER

A member is there once crates/script/src/api/ has a function for it, and not before, so that a page that asks
for it is told the truth. The function of `Node.insertBefore` is `node_insert_before`, that of a setter begins
with `set_`, and a member that came from a mixin may have the mixin's name. Everything else comes from the
description: how many arguments a call needs, what each one is turned into, what `this` has to be, attributes
that only say what the markup says, handlers of events, constants, and what an event is made with.
"""
import argparse
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1] / 'crates/script'

# What the inside of each kind of object is called. Elements and events are found by what they come from.
INSIDE = {
    'NodeList': 'LIST', 'HTMLCollection': 'LIST', 'RadioNodeList': 'LIST', 'HTMLFormControlsCollection': 'LIST',
    'HTMLOptionsCollection': 'LIST', 'NamedNodeMap': 'ATTRS', 'DOMTokenList': 'TOKENS', 'DOMStringMap': 'DATASET',
    'CSSStyleDeclaration': 'STYLE', 'Attr': 'ATTR', 'DOMImplementation': 'IMPLEMENTATION', 'MutationObserver': 'OBSERVER',
    'MutationRecord': 'RECORD', 'EventTarget': 'TARGET', 'Window': 'WINDOW', 'Range': 'RANGE', 'StaticRange': 'RANGE',
    'AbstractRange': 'RANGE', 'NodeRange': 'RANGE', 'History': 'HISTORY', 'ElementInternals': 'INTERNALS',
}
# Interfaces that are there. Those of elements all are.
MORE = '''EventTarget Node Event CustomEvent UIEvent MouseEvent KeyboardEvent FocusEvent InputEvent WheelEvent CompositionEvent PointerEvent
    TouchEvent MessageEvent ErrorEvent HashChangeEvent PopStateEvent PageTransitionEvent BeforeUnloadEvent SubmitEvent FormDataEvent ToggleEvent CommandEvent
    ProgressEvent AnimationEvent TransitionEvent PromiseRejectionEvent StorageEvent DragEvent ClipboardEvent CloseEvent
    SecurityPolicyViolationEvent Document XMLDocument DocumentFragment ShadowRoot DocumentType CharacterData Text CDATASection
    ProcessingInstruction Comment Element Attr NodeList HTMLCollection RadioNodeList HTMLFormControlsCollection HTMLOptionsCollection
    NamedNodeMap DOMTokenList DOMStringMap CSSStyleDeclaration DOMImplementation MutationObserver MutationRecord AbstractRange NodeRange Range StaticRange
    History ElementInternals SVGElement SVGGraphicsElement SVGSVGElement MathMLElement HTMLElement HTMLUnknownElement Window'''.split()

# Attributes that know only some words: those, what it is without the attribute, and what it is with another word.
REFERRER = (['', 'no-referrer', 'no-referrer-when-downgrade', 'same-origin', 'origin', 'strict-origin', 'origin-when-cross-origin',
             'strict-origin-when-cross-origin', 'unsafe-url'], '', '')
CROSS = (['anonymous', 'use-credentials'], None, 'anonymous')
LOADING = (['lazy', 'eager'], 'eager', 'eager')
FORM_TYPE = (['application/x-www-form-urlencoded', 'multipart/form-data', 'text/plain'], 'application/x-www-form-urlencoded', 'application/x-www-form-urlencoded')
WORDS = {
    'referrerPolicy': REFERRER, 'crossOrigin': CROSS, 'loading': LOADING,
    'dir': (['ltr', 'rtl', 'auto'], '', ''),
    'autocapitalize': (['none', 'off', 'on', 'sentences', 'words', 'characters'], '', 'sentences'),
    'enterKeyHint': (['enter', 'done', 'go', 'next', 'previous', 'search', 'send'], '', ''),
    'inputMode': (['none', 'text', 'tel', 'url', 'email', 'numeric', 'decimal', 'search'], '', ''),
    'popover': (['auto', 'manual', 'hint'], None, 'manual'),
    'fetchPriority': (['high', 'low', 'auto'], 'auto', 'auto'),
    'decoding': (['sync', 'async', 'auto'], 'auto', 'auto'),
    'preload': (['none', 'metadata', 'auto'], 'metadata', 'metadata'),
    'HTMLFormElement.method': (['get', 'post', 'dialog'], 'get', 'get'),
    'HTMLFormElement.enctype': FORM_TYPE, 'HTMLFormElement.encoding': FORM_TYPE,
    'HTMLFormElement.autocomplete': (['on', 'off'], 'on', 'on'),
    'formMethod': (['get', 'post', 'dialog'], '', 'get'),
    'formEnctype': (FORM_TYPE[0], '', FORM_TYPE[0][0]),
    'HTMLInputElement.type': ('hidden text search tel url email password date month week time datetime-local number range color checkbox '
                              'radio file submit image reset button'.split(), 'text', 'text'),
    'HTMLButtonElement.type': (['submit', 'reset', 'button'], 'submit', 'submit'),
    'HTMLTableCellElement.scope': (['row', 'col', 'rowgroup', 'colgroup'], '', ''),
    'HTMLTrackElement.kind': (['subtitles', 'captions', 'descriptions', 'chapters', 'metadata'], 'subtitles', 'metadata'),
    'HTMLTextAreaElement.wrap': None,
    'HTMLLinkElement.as': (['fetch', 'audio', 'document', 'embed', 'font', 'image', 'manifest', 'object', 'report', 'script', 'sharedworker',
                            'style', 'track', 'video', 'worker', 'xslt', 'json'], '', ''),
    'shadowRootMode': (['open', 'closed'], '', ''),
    'shadowRootSlotAssignment': (['manual', 'named'], '', ''),
    'popoverTargetAction': (['toggle', 'show', 'hide'], 'toggle', 'toggle'),
    'closedBy': (['any', 'closerequest', 'none'], 'none', 'none'),
}
# What the text says of some attributes, and the description does not.
OTHERS = {'HTMLInputElement.size': {'ReflectPositive': None, 'ReflectDefault': '20'}}
# Where nobody can touch a screen these are not there. Pages ask for them to find out, and leave out what the pointer does if they are.
ABSENT = {'ontouchstart', 'ontouchend', 'ontouchmove', 'ontouchcancel'}
FIELDS = {f'HTML{n}Element' for n in 'Button FieldSet Input Object Output Select TextArea Progress Meter Label Legend Option'.split()}
# Attributes whose names in the markup are others, where the description does not say so.
WHOLE = {'long': 'i32', 'unsigned long': 'u32', 'short': 'i32', 'unsigned short': 'u16', 'octet': 'u8', 'byte': 'i32',
         'long long': 'i64', 'unsigned long long': 'i64'}


class Member:
    def __init__(self, kind, name, type_, args, words, flags):
        self.kind, self.name, self.type, self.args, self.words, self.flags = kind, name, type_, args, words, flags
        self.origin = ''


class Reader:
    TOKEN = re.compile(r'\s+|//[^\n]*|/\*.*?\*/|(-?(?:\d+\.\d*|\d*\.\d+)(?:[eE][-+]?\d+)?|-?0[xX][0-9a-fA-F]+|-?\d+(?:[eE][-+]?\d+)?|[_-]?[A-Za-z][\w-]*|"[^"]*"|\.\.\.|.)', re.S)

    def __init__(self, text):
        self.t = [m.group(1) for m in self.TOKEN.finditer(text) if m.group(1)]
        self.n = 0

    def peek(self, ahead=0):
        return self.t[self.n + ahead] if self.n + ahead < len(self.t) else ''

    def take(self, want=None):
        t = self.peek()
        if want and t != want:
            sys.exit(f'idl: wanted {want} at {" ".join(self.t[max(0, self.n - 8):self.n + 8])}')
        self.n += 1
        return t

    def has(self, want):
        if self.peek() == want:
            self.n += 1
            return True
        return False

    def extras(self):
        """The words in brackets before something: {name: text after the `=` or None}."""
        out = {}
        while self.has('['):
            while not self.has(']'):
                name = self.take()
                value = None
                if self.has('='):
                    if self.peek() == '(':
                        value = self.group()
                    else:
                        value = self.take().strip('"')
                if self.peek() == '(':
                    self.group()
                out[name] = value
                self.has(',')
        return out

    def group(self):
        out, depth = [], 0
        while True:
            t = self.take()
            depth += (t == '(') - (t == ')')
            if t not in '()' and t != ',':
                out.append(t.strip('"'))
            if depth == 0:
                return out

    def type(self):
        """A type. What stands in brackets before it is in `own` after that."""
        own = self.extras()
        if self.has('('):
            parts = [self.type()]
            while self.has('or'):
                parts.append(self.type())
            self.take(')')
            name = '(' + ' or '.join(parts) + ')'
        else:
            name = self.take()
            if name in ('unsigned', 'unrestricted'):
                name += ' ' + self.take()
            if name.endswith('long') and self.peek() == 'long':
                name += ' ' + self.take()
            if self.has('<'):
                inner = [self.type()]
                while self.has(','):
                    inner.append(self.type())
                self.take('>')
                name += '<' + ', '.join(inner) + '>'
        if self.has('?'):
            name += '?'
        self.own = own
        return name

    def literal(self):
        t = self.take()
        if t in '[{':
            self.take()
            return '{}'
        return t

    def arguments(self):
        self.take('(')
        out = []
        while not self.has(')'):
            words = self.extras()
            optional = self.has('optional')
            type_ = self.type()
            words = {**words, **self.own}
            many = self.has('...')
            name = self.take()
            default = self.literal() if self.has('=') else None
            out.append((name, type_, optional, many, default, words))
            self.has(',')
        return out


class Idl:
    def __init__(self):
        self.interfaces, self.mixins, self.dictionaries, self.enums, self.types, self.includes = {}, {}, {}, {}, {}, []

    def read(self, text):
        r = Reader(text)
        while r.peek():
            words = r.extras()
            t = r.take()
            if t == 'callback' and r.peek() != 'interface':
                self.types[r.take()] = 'callback'
                while not r.has(';'):
                    r.take()
                continue
            if t == 'callback':
                t = r.take()
                callback = True
            else:
                callback = False
            partial = t == 'partial'
            if partial:
                t = r.take()
            if t == 'typedef':
                type_ = r.type()
                self.types[r.take()] = type_
            elif t == 'enum':
                name = r.take()
                r.take('{')
                self.enums[name] = []
                while not r.has('}'):
                    self.enums[name].append(r.take().strip('"'))
                    r.has(',')
            elif t == 'dictionary':
                name = r.take()
                base = r.take() if r.has(':') else None
                own = self.dictionaries.setdefault(name, [None, []])
                own[0] = base or own[0]
                r.take('{')
                while not r.has('}'):
                    r.extras()
                    required = r.has('required')
                    type_ = r.type()
                    member = r.take()
                    default = r.literal() if r.has('=') else None
                    own[1].append((member, type_, required, default))
                    r.take(';')
            elif t in ('interface', 'namespace'):
                mixin = r.has('mixin')
                name = r.take()
                base = r.take() if r.has(':') else None
                table = self.mixins if mixin else self.interfaces
                own = table.setdefault(name, {'base': None, 'members': [], 'words': {}})
                own['base'] = base or own['base']
                own['words'].update(words)
                if not r.has('{'):
                    r.take(';')
                    continue
                members = self.members(r, words if partial else {})
                if callback:
                    self.types[name] = 'callback'
                    del table[name]
                else:
                    own['members'] += [m for m in members if m.name not in ABSENT]
            elif r.peek() == 'includes':
                r.take()
                self.includes.append((t, r.take()))
            else:
                sys.exit(f'idl: what is {t} {r.peek()}?')
            r.take(';')

    def members(self, r, around):
        out = []
        while not r.has('}'):
            words = {**around, **r.extras()}
            flags = set()
            while r.peek() in ('static', 'readonly', 'stringifier', 'inherit', 'getter', 'setter', 'deleter', 'async', 'async_'):
                if r.peek(1) in ('(', ';', '=') and r.peek() != 'stringifier' and r.peek(1) != '(':
                    break
                flags.add(r.take())
                if 'stringifier' in flags and r.peek() == ';':
                    break
            if r.has(';'):
                out.append(Member('stringifier', '', '', [], words, flags))
                continue
            if r.has('const'):
                type_, name = r.type(), r.take()
                r.take('=')
                out.append(Member('const', name, type_, r.take(), words, flags))
            elif r.has('constructor'):
                out.append(Member('constructor', '', '', r.arguments(), words, flags))
            elif r.peek() in ('iterable', 'maplike', 'setlike', 'async_iterable') and r.peek(1) == '<':
                kind = r.take()
                out.append(Member(kind, '', r.t[r.n + 1], [], words, flags))
                while r.peek() != ';':
                    r.take()
            elif r.has('attribute'):
                type_ = r.type()
                words = {**words, **r.own}
                out.append(Member('attribute', r.take().lstrip('_'), type_, [], words, flags))
            else:
                type_ = r.type()
                name = r.take().lstrip('_') if r.peek() != '(' else ''
                args = r.arguments()
                kind = 'method' if name else 'special'
                out.append(Member(kind, name, type_, args, words, flags))
            r.take(';')
        return out

    def plain(self, t):
        """A type without the names that only stand for others."""
        null = t.endswith('?')
        t = t.rstrip('?')
        if t in self.types:
            inner = self.plain(self.types[t])
            return inner if inner.endswith('?') or not null else inner + '?'
        if t in self.enums:
            t = 'DOMString'
        return t + '?' if null else t

    def chain(self, name):
        out = []
        while name:
            out.append(name)
            name = self.interfaces.get(name, {'base': None})['base']
        return out

    def fields(self, name):
        if name not in self.dictionaries:
            return []
        base, own = self.dictionaries[name]
        return (self.fields(base) if base else []) + own


def snake(name):
    name = re.sub(r'([a-z0-9])([A-Z])', r'\1_\2', name)
    name = re.sub(r'([A-Z]+)([A-Z][a-z])', r'\1_\2', name)
    return name.lower()


def quoted(text):
    return '"' + text + '"'


class Writer:
    def __init__(self, idl, functions):
        self.idl, self.have, self.out, self.missing = idl, functions, [], []
        self.list = [n for n in idl.interfaces if n in MORE or 'HTMLElement' in idl.chain(n) or 'SVGElement' in idl.chain(n)]
        self.list.sort(key=lambda n: (len(idl.chain(n)), n))
        self.number = {n: i for i, n in enumerate(self.list)}
        self.dicts = {}

    def inside(self, name):
        chain = self.idl.chain(name)
        if 'Node' in chain and name != 'Attr':
            return 'NODE'
        if 'Event' in chain:
            return 'EVENT'
        return INSIDE.get(name, 'OTHER')

    def argument(self, n, type_, optional, many, default, words, value=None):
        """The Rust that makes an argument."""
        v = value or f'c.arg(cx.vm, {n})'
        if many:
            return f'c.args(cx.vm).into_iter().skip({n}).collect::<Vec<_>>()'
        t = self.idl.plain(type_)
        null = t.endswith('?')
        t = t.rstrip('?')
        if t.startswith('('):
            # What a place of several types takes is for the function to see.
            return v
        one = self.one(t, words)
        if one is None:
            return v
        if null:
            inner = f'cx.nullable({v}, |cx, v| {one.format("v")})?'
            return inner if not optional or default == 'null' else inner
        if optional and default is None:
            return f'cx.optional({v}, |cx, v| {one.format("v")})?'
        if optional:
            return f'cx.optional({v}, |cx, v| {one.format("v")})?.unwrap_or({self.default(t, default)})'
        return one.format(v).removesuffix('.map(|n| n)') + '?'

    def default(self, t, d):
        if t in WHOLE:
            return d
        if t.endswith('double') or t.endswith('float'):
            return d if '.' in d else d + '.0'
        return {'""': 'String::new()'}.get(d, d + '.to_owned()' if d.startswith('"') else d)

    def one(self, t, words):
        if t in ('DOMString', 'USVString', 'CSSOMString', 'ByteString'):
            return 'cx.text_or_empty({})' if 'LegacyNullToEmptyString' in words else 'cx.text({})'
        if t == 'boolean':
            return 'cx.truth({})'
        if t in WHOLE:
            if 'EnforceRange' in words:
                return f'cx.exact({{}}).map(|n| n as {WHOLE[t]})'
            return f'cx.whole::<{WHOLE[t]}>({{}})'
        if t.endswith('double') or t.endswith('float'):
            return 'cx.any_number({})' if t.startswith('unrestricted') else 'cx.number({})'
        if t in self.number and self.inside(t) == 'NODE':
            return f'cx.node({{}}, i::{snake(t).upper()})'
        if t in self.number and t not in ('EventTarget', 'Window'):
            return f'cx.inside({{}}, class::{self.inside(t)}, {quoted(t)})'
        if t == 'callback':
            return None
        return None

    def function(self, name, member, setter=False):
        last = snake(member.name)
        for origin in (name, member.origin):
            f = ('set_' if setter else '') + (snake(origin) + '_' + last if origin else last)
            if origin and f in self.have:
                return f
        # What fields of forms have in common.
        f = ('set_' if setter else '') + 'field_' + last
        return f if name in FIELDS and f in self.have and not (f == 'field_type' and name in ('HTMLButtonElement', 'HTMLObjectElement')) else None

    def this(self, name, static=False):
        if static:
            return 'let cx = &mut Cx::new(vm);'
        kind = self.inside(name)
        if kind == 'NODE':
            return f'let cx = &mut Cx::new(vm); let me = cx.this_node(c, i::{snake(name).upper()})?;'
        if name == 'EventTarget':
            return 'let cx = &mut Cx::new(vm); let me = cx.this_target(c)?;'
        if kind == 'WINDOW':
            return 'let cx = &mut Cx::new(vm); let me = cx.this_window(c)?;'
        if kind == 'INTERNALS':
            return f'let cx = &mut Cx::new(vm); let me = NodeId::from_number(cx.this(c, class::{kind}, {quoted(name)})?);'
        return f'let cx = &mut Cx::new(vm); let me = cx.this(c, class::{kind}, {quoted(name)})?;'

    def glue(self, name, body):
        self.out.append(f'fn {name}(vm: &mut Vm, c: &Call) -> Res {{ {body} }}')

    def needed(self, overloads):
        return min(sum(1 for a in m.args if not a[2] and not a[3]) for m in overloads)

    def interface(self, name):
        own = self.idl.interfaces[name]
        members = []
        for m in own['members']:
            members.append(m)
        for target, mixin in self.idl.includes:
            if target == name and mixin in self.idl.mixins:
                for m in self.idl.mixins[mixin]['members']:
                    copy = Member(m.kind, m.name, m.type, m.args, m.words, m.flags)
                    copy.origin = mixin
                    members.append(copy)
        low = snake(name)
        defs, statics, constants, iterates = [], [], [], 0
        groups, done = {}, set()
        for m in members:
            if m.kind == 'method':
                groups.setdefault((m.name, 'static' in m.flags), []).append(m)
        constructor, length = None, 0
        init = None
        for m in members:
            if m.kind == 'const':
                constants.append((m.name, m.args))
            elif m.kind in ('iterable',):
                iterates = 2
            elif m.kind == 'special' and 'getter' in m.flags and any('unsigned long' in a[1] for a in m.args):
                iterates = max(iterates, 1)
            elif m.kind == 'constructor':
                length = self.needed([m])
                if 'HTMLConstructor' in m.words:
                    constructor, length = 'html_constructor', 0
                elif 'Event' in self.idl.chain(name):
                    init = self.idl.plain(m.args[1][1]) if len(m.args) > 1 else 'EventInit'
                    constructor = f'new_{low}'
                    self.glue(constructor, f'let cx = &mut Cx::new(vm); cx.new_event(c, i::{low.upper()}, {self.dictionary(init)})')
                elif f'{low}_constructor' in self.have:
                    constructor = f'api::{low}_constructor'
                elif f'new_{low}' in self.have:
                    each = ''.join(f'let a{n} = {self.argument(n, a[1], a[2], a[3], a[4], a[5])}; ' for n, a in enumerate(m.args))
                    args = ', '.join(f'a{n}' for n in range(len(m.args)))
                    constructor = f'make_{low}'
                    self.glue(constructor, f'let cx = &mut Cx::new(vm); cx.by_new(c, {quoted(name)})?; cx.need(c, {length}, {quoted(name)})?; {each}'
                                           f'let made = api::new_{low}(cx{", " + args if args else ""}); cx.made(c, i::{low.upper()}, made)')
        fields = {f[0]: f for f in self.idl.fields(init)} if init else {}
        for m in members:
            if m.kind == 'attribute':
                self.attribute(name, m, defs, statics, fields)
            elif m.kind == 'method' and (m.name, 'static' in m.flags) not in done:
                static = 'static' in m.flags
                done.add((m.name, static))
                all_ = groups[(m.name, static)]
                f = self.function(name, m)
                if not f:
                    self.missing.append(f'{name}.{m.name}')
                    continue
                needed = self.needed(all_)
                if len(all_) > 1:
                    args = ', c.args(cx.vm)'
                    each = ''
                else:
                    each = ''.join(f'let a{n} = {self.argument(n, a[1], a[2], a[3], a[4], a[5])}; ' for n, a in enumerate(m.args))
                    args = ''.join(f', a{n}' for n in range(len(m.args)))
                need = f'cx.need(c, {needed}, {quoted(m.name)})?; ' if needed else ''
                me = '' if static else ', me'
                call = f'let r = api::{f}(cx{me}{args});'
                body = f'{self.this(name, static)} {need}{each}'
                if 'CEReactions' in m.words:
                    body += f'let was = cx.react(); {call} cx.reacted(was)?; r.give(cx)'
                else:
                    body += f'{call} r.give(cx)'
                glue = f'{low}_{snake(m.name)}'
                self.glue(glue, body)
                (statics if static else defs).append(f'f({quoted(m.name)}, {min(needed, 255)}, {glue})')
                if 'getter' in m.flags and any('unsigned long' in a[1] for a in m.args):
                    iterates = max(iterates, 1)
            elif m.kind == 'stringifier' or 'stringifier' in m.flags and m.kind == 'method':
                f = f'{low}_to_string'
                if f in self.have:
                    self.glue(f, f'{self.this(name)} api::{f}(cx, me).give(cx)')
                    defs.append(f'f("toString", 0, {f})')
        return dict(name=name, constructor=constructor, length=length, defs=defs, statics=statics, constants=constants, iterates=iterates,
                    parent=self.above(own))

    def above(self, own):
        if own['base'] and own['base'] not in self.number:
            raise SystemExit(f'{own["base"]} is not in the list, and another comes from it')
        return own['base'] or None

    def dictionary(self, name):
        """The place of a dictionary in DICTIONARIES."""
        name = name.rstrip('?')
        if name not in self.dicts:
            self.dicts[name] = len(self.dicts)
        return f'd::{snake(name).upper()}'

    def field(self, f):
        name, type_, required, default = f
        t = self.idl.plain(type_)
        null = t.endswith('?')
        t = t.rstrip('?')
        if t in ('DOMString', 'USVString', 'CSSOMString', 'ByteString'):
            kind = 'Text'
        elif t == 'boolean':
            kind = 'Truth'
        elif t in WHOLE:
            kind = 'Whole'
        elif t.endswith('double') or t.endswith('float'):
            kind = 'Number'
        elif t in ('EventTarget', 'Node', 'Element', 'Window', 'HTMLElement'):
            kind = 'Target'
        elif t.startswith('sequence') or t.startswith('FrozenArray'):
            kind = 'List'
        else:
            kind = 'Any'
        if default is None:
            usual = 'Needed' if required else 'Nothing'
        elif default.startswith('"'):
            usual = f'Text({default})'
        elif default in ('true', 'false'):
            usual = f'Truth({default})'
        elif default == 'null':
            usual = 'Null'
        elif default == '{}':
            usual = 'Nothing'
        else:
            usual = f'Number({float(int(default, 0) if re.fullmatch(r"-?(0[xX])?[0-9a-fA-F]+", default) else float(default))})'
        return f'Field {{ name: {quoted(name)}, kind: FieldKind::{kind}, null: {str(null).lower()}, usual: Usual::{usual} }}'

    def attribute(self, name, m, defs, statics, fields):
        m.words.update(OTHERS.get(f'{name}.{m.name}', {}))
        low = snake(name)
        t = self.idl.plain(m.type)
        words = m.words
        f, s = self.function(name, m), self.function(name, m, True)
        this = self.this(name, 'static' in m.flags)
        me = '' if 'static' in m.flags else ', me'
        get, put = None, None
        mark = (words.get('Reflect') or m.name.lower()) if any(w.startswith('Reflect') for w in words) else None
        if mark == 'class' or m.name == 'className':
            mark = 'class'
        handler = m.type.rstrip('?') in ('EventHandler', 'OnErrorEventHandler', 'OnBeforeUnloadEventHandler')
        if handler:
            get, put = f'cx.handler(me, {quoted(m.name[2:])})', f'cx.set_handler(me, {quoted(m.name[2:])}, c.arg(cx.vm, 0))'
            if self.inside(name) == 'NODE':
                get, put = get.replace('me', 'Target::Node(me)'), put.replace('me', 'Target::Node(me)')
            elif self.inside(name) == 'WINDOW':
                get, put = get.replace('me', 'Target::Window'), put.replace('me', 'Target::Window')
        elif f:
            get = f'api::{f}(cx{me}).give(cx)'
        elif m.name in fields and self.inside(name) == 'EVENT':
            get = f'cx.event_member(me, {quoted(m.name)})'
        known = WORDS.get(f'{name}.{m.name}', WORDS.get(m.name))
        if known and not mark and not f and m.name != 'dir':
            mark, words = {'encoding': 'enctype'}.get(m.name, m.name.lower()), {**words, 'Reflect': None}
        if mark and not handler:
            a = f'Atom::new({quoted(mark)})'
            kind = t.rstrip('?')
            nullable = t.endswith('?')
            low_words = {k: v for k, v in words.items()}
            url = 'ReflectURL' in low_words
            least = next((k for k in ('ReflectNonNegative', 'ReflectPositive', 'ReflectPositiveWithFallback') if k in low_words), None)
            default = low_words.get('ReflectDefault')
            limits = low_words.get('ReflectRange')
            if kind in ('DOMString', 'USVString', 'CSSOMString'):
                if known:
                    all_, without, other = known
                    some = lambda v: 'None' if v is None else f'Some({quoted(v)})'
                    read = f'cx.mark_word(me, {a}, &[{", ".join(map(quoted, all_))}], {some(without)}, {some(other)})'
                elif url:
                    read = f'cx.mark_url(me, {a})'
                elif nullable:
                    read = f'cx.mark_or_null(me, {a})'
                else:
                    read = f'cx.mark(me, {a})'
                empty = '_or_empty' if 'LegacyNullToEmptyString' in low_words else ''
                write = f'cx.set_mark_or_null(me, {a}, v)' if nullable else f'cx.set_mark{empty}(me, {a}, v)'
            elif kind == 'boolean':
                read, write = f'cx.has_mark(me, {a})', f'cx.set_has_mark(me, {a}, v)'
            elif kind in WHOLE or kind == 'double':
                rule = {None: 'Any', 'ReflectNonNegative': 'NotNegative', 'ReflectPositive': 'Positive', 'ReflectPositiveWithFallback': 'PositiveOr'}[least]
                usual = default or ('-1' if least == 'ReflectNonNegative' else '1' if least in ('ReflectPositive', 'ReflectPositiveWithFallback') else '0')
                if kind == 'double':
                    read, write = f'cx.mark_double(me, {a}, {float(usual)}, {str(least == 'ReflectPositive').lower()})', f'cx.set_mark_double(me, {a}, v)'
                else:
                    cut = f'Some(({limits[0]}, {limits[1]}))' if limits else 'None'
                    rule = f'Number {{ rule: Rule::{rule}, usual: {usual}, cut: {cut}, signed: {str(not kind.startswith("unsigned")).lower()} }}'
                    read, write = f'cx.mark_number(me, {a}, &{rule})', f'cx.set_mark_number(me, {a}, &{rule}, v)'
            elif kind == 'DOMTokenList':
                read, write = f'cx.tokens(me, {a})', None
            elif kind.endswith('Element'):
                read, write = f'cx.mark_element(me, {a})', f'cx.set_mark_element(me, {a}, v)'
            else:
                read = write = None
            if 'Reflect' in low_words or any(k.startswith('Reflect') and k != 'ReflectSetter' for k in low_words):
                get = get or read
            put = put or write and write.replace(', v)', ', c.arg(cx.vm, 0))')
            if 'ReflectSetter' in low_words and not get and known:
                get = read
        if s and 'readonly' not in m.flags:
            put = f'{{ let v = {self.argument(0, m.type, False, False, None, words)}; api::{s}(cx{me}, v).give(cx) }}'
        if 'PutForwards' in words and get:
            put = f'{{ let o = {get}; let v = c.arg(cx.vm, 0); cx.put_through(o, {quoted(words["PutForwards"])}, v) }}'
        if 'Replaceable' in words and get:
            put = f'cx.replace(c, {quoted(m.name)})'
        if not get:
            self.missing.append(f'{name}.{m.name}')
            return
        glue = f'get_{low}_{snake(m.name)}'
        to = statics if 'static' in m.flags else defs
        self.glue(glue, f'{this} {get}')
        to.append(f'f({quoted("get " + m.name)}, 0, {glue})')
        writes = put and ('readonly' not in m.flags or 'PutForwards' in words or 'Replaceable' in words)
        if writes:
            body = f'{put}?; Ok(Value::Undefined)'
            if 'CEReactions' in words:
                body = f'let was = cx.react(); let r = {put}; cx.reacted(was)?; r?; Ok(Value::Undefined)'
            self.glue(f'put_{low}_{snake(m.name)}', f'{this} {body}')
            to.append(f'f({quoted("set " + m.name)}, 1, put_{low}_{snake(m.name)})')
        elif 'readonly' not in m.flags:
            self.missing.append(f'{name}.{m.name}=')
        if 'stringifier' in m.flags:
            self.out.append('')
            to.append(f'f("toString", 0, {glue})')

    def write(self, more):
        all_ = [self.interface(n) for n in self.list]
        for d in more:
            self.dictionary(d)
        top = ['// Made by scripts/idl.py from the descriptions in idl/. Change those, or the functions in api/, and make it again.',
               '', '#![allow(clippy::redundant_closure, clippy::let_unit_value, clippy::unit_arg, unused_variables)]',
               'use crate::api;', 'use crate::bind::*;', 'use crate::custom::html_constructor;', 'use crate::events::Target;', 'use breener_dom::{Atom, NodeId};', 'use bu_js::{Call, Def, Res, Value, Vm};', '',
               'const fn f(name: &\'static str, len: u8, f: fn(&mut Vm, &Call) -> Res) -> Def { Def::function(name, len, f) }', '',
               '/// The numbers of the interfaces.', 'pub mod i {']
        top += [f'    pub const {snake(n).upper()}: u16 = {k};' for n, k in self.number.items()]
        top += ['}', '/// The places of the dictionaries.', 'pub mod d {']
        top += [f'    pub const {snake(n).upper()}: usize = {k};' for n, k in self.dicts.items()]
        top += ['}', 'pub static DICTIONARIES: &[&[Field]] = &[']
        for n in self.dicts:
            top += [f'    // {n}', '    &['] + [f'        {self.field(x)},' for x in self.idl.fields(n)] + ['    ],']
        top += ['];', 'pub static INTERFACES: &[Interface] = &[']
        for a in all_:
            words = self.idl.interfaces[a['name']]['words']
            parent = f'Some({self.number[a["parent"]]})' if a['parent'] else 'None'
            constructor = a['constructor'] or 'illegal'
            defs = ', '.join(a['defs'])
            constants = ', '.join(f'({quoted(n)}, {float(int(v, 0))})' for n, v in a['constants'])
            top.append(f'    Interface {{ name: {quoted(a["name"])}, def: Def::constructor({quoted(a["name"])}, {a["length"]}, {constructor}), parent: {parent}, '
                       f'iterates: {a["iterates"]}, members: &[{defs}], statics: &[{", ".join(a["statics"])}], constants: &[{constants}] }},')
            assert words is not None
        top += ['];', '']
        return '\n'.join(top + [o for o in self.out if o]) + '\n'


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--missing', action='store_true')
    options = parser.parse_args()
    idl = Idl()
    for file in sorted((ROOT / 'idl').glob('*.idl')):
        idl.read(file.read_text(encoding='utf-8'))
    functions = set()
    text = ''
    for file in sorted((ROOT / 'src').rglob('*.rs')):
        if file.name != 'glue.rs':
            text += file.read_text(encoding='utf-8')
    for file in sorted((ROOT / 'src/api').glob('*.rs')):
        functions |= set(re.findall(r'^\s*pub fn (\w+)', file.read_text(encoding='utf-8'), re.M))
    writer = Writer(idl, functions)
    used = {m for m in re.findall(r'\bd::([A-Z_]+)\b', text)}
    more = [n for n in idl.dictionaries if snake(n).upper() in used]
    glue = writer.write(more)
    if options.missing:
        print('\n'.join(writer.missing))
        return
    (ROOT / 'src/glue.rs').write_text(glue, encoding='utf-8')
    print(f'{len(writer.list)} interfaces, {len(writer.out)} functions, and {len(writer.missing)} members without one')


main()
