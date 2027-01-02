#!/usr/bin/env python3
"""cases.py WPT OUT: the tables of cases in web-platform-tests as a file for `breener-suite cases`.

Many tests of cookies and of fields are a table in a script: what is given, and what has to come of it. They need no
script to be run, only to be read. This reads the values of a table as JavaScript writes them: texts, numbers,
lists, objects, and the few names that the tables use. A case that it cannot read is counted and named.
"""

import re
import sys
from pathlib import Path

HOST, WWW = "web-platform.test", "www.web-platform.test"
# The start of 2027. Some tables have dates on both sides of it.
NOW = 1_798_761_600


class Cannot(Exception):
    """What this does not read."""


class Values:
    """The values in a text from a place on, with the names in `known`."""

    def __init__(self, text, at, known):
        self.text, self.at, self.known = text, at, known

    def skip(self):
        self.at = re.compile(r"(\s|//[^\n]*|/\*.*?\*/)*", re.S).match(self.text, self.at).end()

    def sees(self, sign):
        self.skip()
        if self.text.startswith(sign, self.at):
            self.at += len(sign)
            return True
        return False

    def needs(self, sign):
        if not self.sees(sign):
            raise Cannot(f"no {sign} at {self.text[self.at:self.at + 40]!r}")

    def value(self):
        v = self.one()
        while self.sees("+"):
            w = self.one()
            v = v + w if isinstance(v, str) == isinstance(w, str) else shown(v) + shown(w)
        return v

    def list(self, end):
        out = []
        while not self.sees(end):
            out.append(self.value())
            if not self.sees(","):
                self.needs(end)
                break
        return out

    def one(self):
        self.skip()
        c = self.text[self.at:self.at + 1]
        if c in "\"'":
            v = self.quoted(c)
        elif c == "`":
            v = self.template()
        elif self.sees("["):
            v = self.list("]")
        elif self.sees("{"):
            v = {}
            while not self.sees("}"):
                self.skip()
                key = self.quoted(self.text[self.at]) if self.text[self.at] in "\"'" else self.word()
                self.needs(":")
                v[key] = self.value()
                if not self.sees(","):
                    self.needs("}")
                    break
        elif m := re.compile(r"-?\d+(\.\d+|e-?\d+)?").match(self.text, self.at):
            self.at = m.end()
            v = float(m[0]) if m[1] else int(m[0])
            while self.sees("*"):
                v *= self.one()
        else:
            name = self.word()
            if name == "new":
                # A file, a date, or a list that is made: nothing of ours looks into it.
                self.skip()
                self.word()
                self.needs("(")
                self.list(")")
                return "made"
            while re.compile(r"\.\w").match(self.text, self.at) and name not in self.known:
                self.at += 1
                name += "." + self.word()
            if name not in self.known:
                raise Cannot(f"the name {name}")
            v = self.known[name]
            if callable(v):
                self.needs("(")
                v = v(*self.list(")"))
        while m := re.compile(r"\.(repeat|toString|slice|length)\b").match(self.text, self.at):
            self.at = m.end()
            n = [] if m[1] == "length" else (self.needs("("), self.list(")"))[1]
            v = {"repeat": lambda: v * n[0], "toString": lambda: format(v, "x") if n else shown(v), "slice": lambda: v[n[0]:], "length": lambda: len(v)}[m[1]]()
        return v

    def word(self):
        m = re.compile(r"[\w$]+").match(self.text, self.at)
        if not m:
            raise Cannot(f"the sign {self.text[self.at:self.at + 20]!r}")
        self.at = m.end()
        return m[0]

    def escape(self):
        """What stands behind a backslash."""
        for pattern in (r"u\{([0-9a-fA-F]+)\}", r"u([0-9a-fA-F]{4})", r"x([0-9a-fA-F]{2})"):
            if m := re.compile(pattern).match(self.text, self.at):
                self.at = m.end()
                return chr(int(m[1], 16))
        c = self.text[self.at]
        self.at += 1
        return {"n": "\n", "r": "\r", "t": "\t", "0": "\0", "b": "\b", "f": "\f", "v": "\v", "\n": ""}.get(c, c)

    def quoted(self, end):
        out = []
        self.at += 1
        while (c := self.text[self.at]) != end:
            self.at += 1
            out.append(self.escape() if c == "\\" else c)
        self.at += 1
        return "".join(out)

    def template(self):
        out = []
        self.at += 1
        while (c := self.text[self.at]) != "`":
            if self.text.startswith("${", self.at):
                self.at += 2
                out.append(shown(self.value()))
                self.needs("}")
                continue
            self.at += 1
            out.append(self.escape() if c == "\\" else c)
        self.at += 1
        return "".join(out)


def shown(v):
    if isinstance(v, float):
        return f"{v:.15f}".rstrip("0").rstrip(".")
    return {True: "true", False: "false", None: "null"}[v] if v is None or isinstance(v, bool) else str(v)


def field(t):
    """A text as a field of a line: what is not plain is written as \\xNN."""
    data = t.encode("utf-8", "surrogatepass")
    return "".join(chr(b) if 32 <= b < 127 and b != 92 else f"\\x{b:02x}" for b in data)


class Out:
    def __init__(self):
        self.lines, self.count, self.left = [], 0, []

    def case(self, name):
        self.count += 1
        self.line("case", name)

    def line(self, *fields):
        self.lines.append("\t".join(field(str(f)) for f in fields))


def each(text, start, known, out, where):
    """The values behind each place where START matches."""
    for m in re.finditer(start, text):
        try:
            yield Values(text, m.end(), known).value()
        except (Cannot, IndexError, TypeError) as e:
            out.left.append(f"{where}: {e}")


def cookies(root, out):
    base = {"HOST": HOST, "host": HOST, "INSECURE_ORIGIN": f"http://{HOST}", "wwwHost": WWW, "document.location.hostname": HOST, "undefined": None, "true": True,
            "false": False, "null": None, "Math.pow": lambda a, b: a**b, "cookieStringWithNameAndValueLengths": lambda n, v: "t" * n + "=" + "1" * v}
    files = [f for d in ("attributes", "name", "value", "size", "ordering", "encoding", "domain") for f in sorted((root / "cookies" / d).rglob("*.html"))]
    for f in files:
        where = str(f.relative_to(root))
        text = f.read_text(encoding="utf-8").replace("{{host}}", HOST).replace("{{domains[www]}}", WWW)
        host = WWW if "www" in where or "domain-child" in where or "ordering" in where else HOST
        scheme = "https" if "https" in where else "http"
        known = dict(base)
        for m in re.finditer(r"const (\w+)\s*= (?=[\"'`])", text):
            try:
                known[m[1]] = Values(text, m.end(), known).value()
            except Cannot:
                pass
        # The default path is that of cookies/resources/cookie.py, and then a page of the same folder is looked at.
        sets, near, own = f"{scheme}://{host}/cookies/resources/cookie.py", f"{scheme}://{host}/cookies/resources/echo-cookie.html", f"{scheme}://{host}/{where}"
        each_control = "CTLS" in text and "for (const ctl" in text
        for ctl in ([*range(32), 127] if each_control else [None]):
            if ctl is not None:
                known |= {"ctl.code": ctl, "ctl.chr": chr(ctl)}
            for table in each(text, r"const \w*Tests = (?=\[)", known, out, where):
                for c in table:
                    given = c["cookie"] if isinstance(c["cookie"], list) else [c["cookie"]]
                    want = c.get("expected")
                    if each_control and "expected" not in c:
                        # Every one of them but the tab ends the whole cookie.
                        want = given[0].split(";")[0] if ctl == 9 else ""
                        if ctl == 9 and ("domain=t" in given[0] or "path=t" in given[0] or "Secure" in given[0]):
                            continue
                    if want is None:
                        out.left.append(f"{where}: nothing is expected in {c.get('name')}")
                        continue
                    out.case(f"{where}: {c.get('name', '')}")
                    if each_control and "path2=t" in given[0]:
                        c["defaultPath"] = False
                    for g in given:
                        # A new line ends the header, and so the cookie.
                        g = g.split("\n")[0] if f.name == "value.html" else g
                        out.line("set", NOW, sets, "ovs", g)
                    at = f"{scheme}://{host}{c['location']}" if "location" in c else near if c.get("defaultPath", True) else own
                    out.line("get", NOW, at, "ovs", want)
    f = root / "cookies/path/match.html"
    for table in each(f.read_text(encoding="utf-8"), r"var tests = (?=\[)", base, out, f.name):
        for c in table:
            out.case(f"cookies/path/match.html: {c['name']}")
            at = f"http://{HOST}/cookies/resources/echo-cookie.html"
            out.line("set", 0, at, "ovs", f"{c['name']}=1; path={c['path']}")
            out.line("get", 0, at, "ovs", f"{c['name']}=1" if c.get("match", True) else "")
    f = root / "cookies/path/match-segment-boundaries.https.window.js"
    near = "/cookies/path/resources"
    for c in each(f.read_text(encoding="utf-8"), r"\npathTest\((?=\{)", base | {"DIR": near, "TARGET": near + "/echo.py"}, out, f.name):
        out.case(f"cookies/path/{f.name}: {c['name']}")
        out.line("set", 0, f"https://{HOST}/cookies/resources/cookie.py", "ovs", f"a=1; Path={c['path']}")
        out.line("get", 0, f"https://{HOST}{near}/echo.py", "ovs", "a=1" if c["sent"] else "")
    for f in sorted((root / "cookies/prefix").glob("__*.header*.html")):
        scheme = "https" if "https" in f.name else "http"
        text = f.read_text(encoding="utf-8")
        known = base | {"self.origin": f"{scheme}://{HOST}", "CROSS_SITE_HOST": "not-web-platform.test", "SECURE_CROSS_SITE_ORIGIN": "https://not-web-platform.test"}
        loop = re.search(r"(?=\[[^\n]*\]\.forEach\(extraParams)", text)
        more = Values(text, loop.end(), known).value() if loop else [""]
        split = text.find("\n  });\n", loop.end()) if loop else 0
        for extra, part in [(e, text[:split]) for e in more] + [("", text[split:])]:
            for c in each(part, r"set_prefixed_cookie_via_http_test\((?=\{)", known | {"extraParams": extra}, out, f.name):
                out.case(f"cookies/prefix/{f.name}: {c['title']}")
                name = c["prefix"] + "prefixtestcookie"
                out.line("set", 0, c["origin"] + "/cookies/resources/set.py", "ovs", f"{name}=bar; {c['params']}")
                out.line("get", 0, c["origin"] + "/cookies/resources/list.py", "ovs", f"{name}=bar" if c["shouldExistViaHTTP"] else "")


def fields(root, out):
    """The tables of `constraints`: a tag, its kinds, and the attributes and values that are right or wrong."""
    for f in sorted((root / "html/semantics/forms/constraints").glob("form-validation-validity-*.html")):
        what = re.match(r"form-validation-validity-(\w+)", f.stem)[1]
        # What only scripts can do, and the sum of all, which each of the others says already.
        if what in ("customError", "textarea"):
            continue
        for table in each(f.read_text(encoding="utf-8"), r"var testElements = (?=\[)", {"true": True, "false": False, "null": None, "Math.pow": lambda a, b: a**b}, out, f.name):
            for group in table:
                for kind in group.get("types") or [""]:
                    for c in group["testData"]:
                        given = dict(c["conditions"])
                        if given.get("files"):
                            out.left.append(f"{f.name}: a file that only a script can give")
                            continue
                        out.case(f"{f.name}: {group['tag']} {kind} {c['name'].replace('[target] ', '')} {given}")
                        out.line("page", f"https://{HOST}/", tag(group["tag"], kind, given))
                        # The tests write the value as a script does, and never as a person.
                        if "value" in given and group["tag"] != "select":
                            out.line("set-value", "x", given["value"] or "")
                        right = c["expected"] if what != "valid" else not c["expected"]
                        out.line("wrong", "x", "any" if what == "valid" else what, "yes" if right else "no")


def html(t):
    return "".join(f"&#{ord(c)};" if c in "&<>\"'\r\n" or ord(c) > 126 else c for c in t)


def tag(name, kind, given):
    """One element with what a table sets for it. What it says comes later."""
    attributes, inside = [' id=x'], ""
    if kind:
        attributes.append(f' type="{kind}"')
    for key, v in given.items():
        if key == "value" or v == []:
            continue
        if v is True or v is not False and v is not None:
            attributes.append(f' {key.lower()}="{"" if v is True else html(shown(v))}"')
    if name == "select":
        inside = '<option value="">x</option>' + (f'<option value="{html(shown(given["value"]))}" selected>y</option>' if given.get("value") else "")
    return f"<form><{name}{''.join(attributes)}>{inside}" + ("" if name == "input" else f"</{name}>") + "</form>"


def main():
    root, out = Path(sys.argv[1]), Out()
    cookies(root, out)
    fields(root, out)
    Path(sys.argv[2]).write_text("\n".join(out.lines) + "\n", encoding="utf-8")
    print(f"{out.count} cases, {len(out.left)} not read")
    for l in out.left:
        print("  " + l)


main()
