#!/usr/bin/env python3
"""Serve a folder of web-platform-tests on this computer, for `breener-suite wpt`.

  scripts/wpt-server.py ROOT [PORT [PORT2]]

It knows of the tests' own server what their pages need: pages made for `.any.js` and `.window.js`, `.headers` beside
a file, `.sub.` and `?pipe=`, and the handlers in Python that lie among the tests, which get a request and a response
with the members that they use. The tests come from their own repository and are not a part of this one.
"""
import email.parser
import gzip
import http.server
import importlib.machinery
import importlib.util
import os
from pathlib import Path
import re
import sys
import threading
import time
import types
import urllib.parse
import uuid
import zlib

ROOT, PORTS, LOCK, STORE = Path('.'), [8000, 8001], threading.RLock(), {}
HOST, OTHER = 'localhost', '127.0.0.1'
TYPES = {
    'html': 'text/html', 'htm': 'text/html', 'js': 'text/javascript', 'mjs': 'text/javascript', 'css': 'text/css', 'json': 'application/json',
    'xml': 'text/xml', 'xhtml': 'application/xhtml+xml', 'xht': 'application/xhtml+xml', 'svg': 'image/svg+xml', 'png': 'image/png', 'gif': 'image/gif',
    'jpg': 'image/jpeg', 'jpeg': 'image/jpeg', 'webp': 'image/webp', 'txt': 'text/plain', 'text': 'text/plain', 'ttf': 'font/ttf', 'woff': 'font/woff',
    'woff2': 'font/woff2', 'otf': 'font/otf', 'mp4': 'video/mp4', 'webm': 'video/webm', 'ogg': 'audio/ogg', 'mp3': 'audio/mpeg', 'wasm': 'application/wasm',
}
REPORT = '''
setup({output: false, timeout_multiplier: 0.5});
add_completion_callback((tests, harness) => {
  const clean = t => `${t ?? ''}`.replace(/[\\x01\\x02]/g, '?');
  console.log('WPT!' + [[harness.status, harness.message], ...tests.map(t => [t.status, t.name, t.message])].map(p => p.map(clean).join('\\x01')).join('\\x02'));
});
'''


def to_bytes(v):
    return v if isinstance(v, bytes) else str(v).encode('utf-8' if isinstance(v, str) and any(ord(c) > 255 for c in v) else 'latin-1')


def to_text(v):
    return v.decode('latin-1') if isinstance(v, bytes) else str(v)


# What handlers import.
utils = types.ModuleType('wptserve.utils')
utils.isomorphic_decode = lambda v: v.decode('latin-1') if isinstance(v, bytes) else v
utils.isomorphic_encode = lambda v: v.encode('latin-1') if isinstance(v, str) else v
package = types.ModuleType('wptserve')
package.utils = utils
sys.modules.update({'wptserve': package, 'wptserve.utils': utils})


class Many(dict):
    """Names with a list of values each."""
    def first(self, key, *usual):
        if key in self:
            return dict.__getitem__(self, key)[0]
        if usual:
            return usual[0]
        raise KeyError(key)

    def last(self, key, *usual):
        return dict.__getitem__(self, key)[-1] if key in self else usual[0]

    def __getitem__(self, key):
        return self.first(key)

    def get(self, key, usual=None):
        return self.first(key, usual)

    def get_list(self, key):
        return dict.get(self, key, [])

    def items(self):
        return [(k, v) for k, all_ in dict.items(self) for v in all_]


class Headers(Many):
    def __init__(self, message):
        super().__init__()
        for k, v in message.items():
            dict.setdefault(self, k.lower().encode(), []).append(v.encode('latin-1', 'replace'))
        self.message = message

    def raw_items(self):
        return self.message.items()

    def __str__(self):
        return str(self.message)

    def _key(self, key):
        return to_bytes(key).lower()

    def __contains__(self, key):
        return dict.__contains__(self, self._key(key))

    def first(self, key, *usual):
        return b', '.join(dict.__getitem__(self, self._key(key))) if key in self else super().first(key, *usual)

    def get_list(self, key):
        return dict.get(self, self._key(key), [])


class Value:
    def __init__(self, v):
        self.value = v


class Stash:
    def take(self, key, path=None):
        with LOCK:
            return STORE.pop((to_text(key), path), None)

    def put(self, key, value, path=None):
        with LOCK:
            STORE[(to_text(key), path)] = value

    @property
    def lock(self):
        return LOCK


class Server:
    stash = Stash()
    config = {'host': HOST, 'browser_host': HOST, 'ports': {'http': PORTS, 'https': [8443], 'ws': [8002]}, 'domains': {'': HOST, 'www': 'www.' + HOST, 'www1': 'www1.' + HOST}}


class Body:
    def __init__(self, data):
        self.data, self.at = data, 0

    def read(self, n=-1):
        out = self.data[self.at:] if n < 0 else self.data[self.at:self.at + n]
        self.at += len(out)
        return out


def query(text):
    out = Many()
    for k, v in urllib.parse.parse_qsl(text, keep_blank_values=True, encoding='latin-1'):
        out.setdefault(k.encode('latin-1'), []).append(v.encode('latin-1'))
    return out


class Auth:
    username = password = None


class Request:
    def __init__(self, h, body):
        self.method, self.protocol_version, self.body, self.raw_input = h.command, h.request_version, body, Body(body)
        self.url = f'http://{h.headers.get("Host", HOST)}{h.path}'
        self.url_parts = urllib.parse.urlsplit(self.url)
        self.request_path, self.headers, self.GET = self.url_parts.path, Headers(h.headers), query(self.url_parts.query)
        self.raw_headers = self.headers
        self.server, self.POST, self.cookies, self.auth = Server(), Many(), Many(), Auth()
        kind = h.headers.get('Content-Type', '')
        if kind.startswith('application/x-www-form-urlencoded'):
            self.POST = query(body.decode('latin-1'))
        elif kind.startswith('multipart/form-data'):
            message = email.parser.BytesParser().parsebytes(b'Content-Type: ' + kind.encode('latin-1') + b'\r\n\r\n' + body)
            for part in message.get_payload() if message.is_multipart() else []:
                name = part.get_param('name', header='content-disposition')
                data = part.get_payload(decode=True)
                if part.get_filename() is not None:
                    data = Value(data)
                    data.filename, data.file, data.type = part.get_filename(), Body(data.value), part.get_content_type()
                self.POST.setdefault(to_bytes(name), []).append(data)
        for part in h.headers.get('Cookie', '').split(';'):
            if '=' in part:
                k, v = part.strip().split('=', 1)
                self.cookies.setdefault(k.encode('latin-1'), []).append(Value(v.encode('latin-1')))
        given = h.headers.get('Authorization', '')
        if given.startswith('Basic '):
            import base64
            self.auth.username, _, self.auth.password = base64.b64decode(given[6:]).partition(b':')


class Out(list):
    def set(self, k, v):
        self[:] = [p for p in self if p[0].lower() != to_text(k).lower()]
        self.append(k, v)

    def append(self, k, v):
        for one in v if isinstance(v, (list, tuple)) else [v]:
            list.append(self, (to_text(k), to_text(one)))

    def update(self, all_):
        for k, v in all_:
            self.set(k, v)

    def get(self, k, usual=None):
        return next((v for n, v in self if n.lower() == to_text(k).lower()), usual)

    def __contains__(self, k):
        return any(n.lower() == to_text(k).lower() for n, _ in self)

    def __setitem__(self, k, v):
        list.__setitem__(self, k, v) if isinstance(k, slice) else self.set(k, v)


class Writer:
    def __init__(self, h, response):
        self.h, self.r, self.begun, self.ended = h, response, False, False

    def write_status(self, code, message=None):
        self.begun = True
        self.h.raw(f'HTTP/1.1 {code} {to_text(message) if message is not None else http.client.responses.get(code, "")}\r\n'.encode('latin-1'))

    def write_header(self, k, v):
        if not self.begun:
            self.write_status(200)
        self.h.raw(to_bytes(k) + b': ' + to_bytes(v) + b'\r\n')

    def end_headers(self):
        self.ended = True
        self.h.raw(b'Connection: close\r\n\r\n')

    def write(self, data):
        self.begun = True
        self.h.raw(to_bytes(data))
        return True

    write_raw_content = write

    def write_content(self, data):
        if not self.ended:
            self.end_headers()
        self.write(data)

    def flush(self):
        pass


class Response:
    def __init__(self, h):
        self.headers, self.status, self.content, self.writer, self.close_connection, self.add_required_headers = Out(), 200, b'', Writer(h, self), False, True
        self.explicit_flush = False

    def set_cookie(self, name, value, path='/', max_age=None, **more):
        self.headers.append('Set-Cookie', f'{to_text(name)}={to_text(value)}; Path={to_text(path)}' + (f'; Max-Age={max_age}' if max_age is not None else ''))

    def delete_cookie(self, name, path='/', **more):
        self.headers.append('Set-Cookie', f'{to_text(name)}=; Path={path}; Max-Age=0')

    unset_cookie = delete_cookie

    def set_error(self, code, message=''):
        self.status, self.content = (code, message), message

    def iter_content(self, read_file=False):
        yield to_bytes(self.content)


def substitute(text, request):
    """`{{host}}` and its like."""
    def one(m):
        word = re.sub(rb'^\$[^:]*:', b'', m.group(1)).decode()
        name, rest = re.match(r'([a-z_A-Z]+)(.*)', word).groups()
        keys = re.findall(r'\[([^\]]*)\]', rest)
        if name == 'host':
            return HOST.encode()
        if name == 'domains':
            return (keys[0] + '.' + HOST if keys[0] else HOST).encode()
        if name == 'hosts':
            base = OTHER if keys[0] == 'alt' else HOST
            return (keys[1] + '.' + base if keys[1] and base == HOST else base).encode()
        if name == 'ports':
            return str({'http': PORTS, 'https': [8443, 8444], 'ws': [8002], 'wss': [8445]}.get(keys[0], [8446, 8447])[int(keys[1])]).encode()
        if name == 'GET':
            return request.GET.first(keys[0].encode(), b'')
        if name == 'headers':
            return request.headers.first(keys[0].encode(), b'')
        if name == 'header_or_default':
            return b''
        if name == 'location':
            u = request.url_parts
            return {'scheme': u.scheme, 'host': u.netloc, 'hostname': u.hostname, 'port': str(u.port), 'path': u.path, 'pathname': u.path, 'server': f'{u.scheme}://{u.netloc}', 'query': '?' + u.query}[keys[0]].encode()
        if name == 'uuid':
            return str(uuid.uuid4()).encode()
        return b''
    return re.sub(rb'\{\{([^{}]*)\}\}', one, text)


def wrapper(script, text):
    """The page around a `.any.js` or a `.window.js`."""
    out = ['<!doctype html>', '<meta charset=utf-8>']
    metas = re.findall(r'^//\s*META:\s*([\w-]+)=(.*?)\s*$', text, re.M)
    out += [f'<meta name="timeout" content="{v}">' for k, v in metas if k == 'timeout']
    out += [f'<title>{v}</title>' for k, v in metas if k == 'title']
    out += ['<script>self.GLOBAL = { isWindow: () => true, isWorker: () => false, isShadowRealm: () => false };</script>',
            '<script src="/resources/testharness.js"></script>', '<script src="/resources/testharnessreport.js"></script>']
    out += [f'<script src="{v}"></script>' for k, v in metas if k == 'script']
    return '\n'.join(out + ['<div id=log></div>', f'<script src="{script}"></script>', '']).encode()


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def log_message(self, *args):
        pass

    def raw(self, data):
        self.wfile.write(data)
        self.wfile.flush()

    def answer(self, status, headers, body, slow=None):
        code, text = status if isinstance(status, tuple) else (status, None)
        code = int(code)
        names = {k.lower() for k, _ in headers}
        out = [f'HTTP/1.1 {code} {to_text(text) if text is not None else http.client.responses.get(code, "")}'] + [f'{k}: {v}' for k, v in headers]
        if 'content-length' not in names and 'transfer-encoding' not in names and code not in (204, 304):
            out.append(f'Content-Length: {len(body)}')
        else:
            self.close_connection = True
            out.append('Connection: close')
        self.raw('\r\n'.join(out).encode('latin-1', 'replace') + b'\r\n\r\n')
        if self.command != 'HEAD':
            if slow:
                for n in range(0, len(body), slow[0]):
                    self.raw(body[n:n + slow[0]])
                    time.sleep(slow[1])
            else:
                self.raw(body)

    def go(self):
        size = self.headers.get('Content-Length')
        if 'chunked' in self.headers.get('Transfer-Encoding', ''):
            body = b''
            while n := int(self.rfile.readline().split(b';')[0], 16):
                body += self.rfile.read(n)
                self.rfile.readline()
            self.rfile.readline()
        else:
            body = self.rfile.read(int(size)) if size else b''
        request = Request(self, body)
        path = urllib.parse.unquote(request.url_parts.path).lstrip('/')
        if path == 'resources/testharnessreport.js':
            return self.answer(200, [('Content-Type', 'text/javascript')], REPORT.encode())
        file = ROOT / path
        if '..' in path.split('/'):
            return self.answer(404, [], b'')
        if path.endswith('.py') and file.is_file():
            return self.handler(file, request)
        for end in ('.any', '.window'):
            if path.endswith(end + '.html') and not file.is_file() and file.with_suffix('.js').is_file():
                script = '/' + path[:-4] + 'js' + ('?' + request.url_parts.query if request.url_parts.query else '')
                return self.answer(200, [('Content-Type', 'text/html')], wrapper(script, file.with_suffix('.js').read_text('utf-8')))
        if not file.is_file():
            return self.answer(404, [('Content-Type', 'text/plain')], b'there is no such file')
        data = file.read_bytes()
        if path.endswith('.asis'):
            self.close_connection = True
            return self.raw(data)
        headers, status = Out(), 200
        headers.append('Content-Type', TYPES.get(path.rsplit('.', 1)[-1], 'application/octet-stream'))
        for beside in (file.parent / '__dir__.headers', Path(str(file) + '.headers'), Path(str(file) + '.sub.headers')):
            if beside.is_file():
                text = beside.read_bytes()
                if '.sub.' in beside.name:
                    text = substitute(text, request)
                seen = set()
                for line in text.decode('latin-1').splitlines():
                    if ':' in line:
                        k, v = line.split(':', 1)
                        (headers.append if k.lower() in seen else headers.set)(k.strip(), v.strip())
                        seen.add(k.lower())
        pipes = [p for p in request.GET.first(b'pipe', b'').decode('latin-1').split('|') if p]
        if '.sub.' in file.name and not any(p.startswith('sub') for p in pipes):
            pipes.insert(0, 'sub')
        slow = None
        for p in pipes:
            name, _, rest = p.partition('(')
            args = [re.sub(r'\\(.)', r'\1', a) for a in re.findall(r'((?:\\.|[^,\\])+)', rest[:-1])]
            if name == 'sub':
                data = substitute(data, request)
            elif name == 'header':
                (headers.append if len(args) > 2 and args[2] == 'True' else headers.set)(args[0], args[1] if len(args) > 1 else '')
            elif name == 'status':
                status = int(args[0])
            elif name == 'slice':
                data = data[int(args[0]) if args[0] != 'null' else None:int(args[1]) if len(args) > 1 and args[1] != 'null' else None]
            elif name == 'gzip':
                data = gzip.compress(data)
                headers.set('Content-Encoding', 'gzip')
            elif name == 'trickle':
                wait = sum(float(a[1:]) for a in rest.rstrip(')').split(':') if a.startswith('d'))
                time.sleep(min(wait, 10))
        self.answer(status, headers, data, slow)

    def handler(self, file, request):
        response = Response(self)
        try:
            with LOCK:
                sys.path[:0] = [str(file.parent), str(ROOT)]
                loader = importlib.machinery.SourceFileLoader('handler_' + re.sub(r'\W', '_', str(file)), str(file))
                module = sys.modules.get(loader.name)
                if not module:
                    module = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
                    loader.exec_module(module)
                    sys.modules[loader.name] = module
                del sys.path[:2]
            got = module.main(request, response)
        except BrokenPipeError:
            raise
        except Exception as e:
            return self.answer(500, [('Content-Type', 'text/plain')], f'{type(e).__name__}: {e}'.encode())
        if response.writer.begun:
            self.close_connection = True
            return None
        content = response.content
        if isinstance(got, tuple):
            if len(got) == 3:
                response.status, headers, content = got
            elif len(got) == 2:
                headers, content = got
            else:
                headers, content = [], got[0]
            response.headers.update([]) or [response.headers.append(k, v) for k, v in headers]
        elif got is not None:
            content = got
        if hasattr(content, 'read'):
            content = content.read()
        elif not isinstance(content, (str, bytes)):
            content = b''.join(to_bytes(c) for c in content)
        elif isinstance(content, str):
            content = content.encode('utf-8')
        if 'content-type' not in response.headers and not isinstance(got, tuple):
            response.headers.append('Content-Type', 'text/html')
        self.answer(response.status, response.headers, content)

    def __getattr__(self, name):
        # Tests make up methods.
        if name.startswith('do_'):
            return self.go
        raise AttributeError(name)


class Listener(http.server.ThreadingHTTPServer):
    request_queue_size, daemon_threads, allow_reuse_address = 128, True, True

    def handle_error(self, *args):
        pass


def main():
    global ROOT
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    ROOT = Path(sys.argv[1]).resolve()
    PORTS[:] = [int(p) for p in sys.argv[2:4]] or PORTS
    os.chdir(ROOT)
    for port in PORTS[1:]:
        threading.Thread(target=Listener(('127.0.0.1', port), Handler).serve_forever, daemon=True).start()
    Listener(('127.0.0.1', PORTS[0]), Handler).serve_forever()


if __name__ == '__main__':
    import http.client
    _ = zlib
    main()
