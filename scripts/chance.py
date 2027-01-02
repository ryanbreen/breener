#!/usr/bin/env python3
"""chance.py cookies|forms FIRST COUNT OUT: cases made by chance for `breener-suite cases`.

What has to come of each is worked out here by a small model, which was written from the standards and not from the
code: RFC 6265 in its draft 6265bis for cookies, and HTML with the URL standard for forms.
"""

import random
import re
import sys
from datetime import datetime, timezone
from fractions import Fraction
from pathlib import Path
from urllib.parse import urljoin, urlsplit


def field(t):
    data = t if isinstance(t, bytes) else t.encode("utf-8")
    return "".join(chr(b) if 32 <= b < 127 and b != 92 else f"\\x{b:02x}" for b in data)


# --- Cookies ---------------------------------------------------------------------------------------------------------

HOSTS = ["example.com", "a.example.com", "b.example.com", "x.a.example.com", "notexample.com", "shop.co.uk", "www.shop.co.uk", "co.uk", "me.github.io",
         "you.github.io", "github.io", "127.0.0.1", "10.0.0.1", "localhost", "one.localhost"]
ENDINGS = {"com", "uk", "co.uk", "io", "github.io", "localhost", "test"}
PATHS = ["/", "/a", "/a/", "/a/b", "/a/b/c", "/ab", "/a/b/"]
NAMES = ["n", "m", "N", "", "__Secure-n", "__Host-n", "__host-N", "__SECURE-m", "a b"]
MONTHS = "jan feb mar apr may jun jul aug sep oct nov dec".split()


def date_of(t):
    """Section 5.1.1."""
    time = day = month = year = None
    for token in re.split(r"[\x09\x20-\x2f\x3b-\x40\x5b-\x60\x7b-\x7e]+", t):
        if time is None and (m := re.match(r"(\d{1,2}):(\d{1,2}):(\d{1,2})(?!\d)", token)):
            time = [int(x) for x in m.groups()]
        elif day is None and (m := re.match(r"(\d{1,2})(?!\d)", token)):
            day = int(m[1])
        elif month is None and token[:3].lower() in MONTHS:
            month = MONTHS.index(token[:3].lower()) + 1
        elif year is None and (m := re.match(r"(\d{2,4})(?!\d)", token)):
            year = int(m[1])
    if None in (time, day, month, year):
        return None
    year += 1900 if 70 <= year <= 99 else 2000 if year <= 69 else 0
    if year < 1601 or time[0] > 23 or time[1] > 59 or time[2] > 59:
        return None
    try:
        return int(datetime(year, month, day, *time, tzinfo=timezone.utc).timestamp())
    except ValueError:
        return None


def domain_match(host, domain):
    return host == domain or host.endswith("." + domain) and not re.fullmatch(r"[\d.]+", host)


def is_address(host):
    return re.fullmatch(r"[\d.]+", host)


def site(host):
    """The registered domain, where an address and an ending of the list are each a site of their own."""
    parts = host.split(".")
    for n in range(len(parts)):
        if ".".join(parts[n:]) in ENDINGS:
            return ".".join(parts[max(n - 1, 0):])
    return host


def path_match(path, of):
    return path == of or path.startswith(of) and (of.endswith("/") or path[len(of)] == "/")


class Store:
    """Sections 5.6 to 5.8. Nothing of third parties is kept or sent, which section 7.1 leaves to us."""

    LIMIT = 400 * 86400

    def __init__(self):
        self.all = []
        self.made = 0

    def secure(self, scheme, host):
        return scheme == "https" or host.startswith("127.") or host == "localhost" or host.endswith(".localhost")

    def set(self, now, scheme, host, path, way, text):
        self.all = [c for c in self.all if c["ends"] is None or c["ends"] > now]
        if re.search(r"[\x00-\x08\x0a-\x1f\x7f]", text):
            return
        first, *rest = text.split(";")
        name, eq, value = first.partition("=")
        if not eq:
            name, value = "", first
        name, value = name.strip(" \t"), value.strip(" \t")
        if len(name) + len(value) > 4096 or not name and not value:
            return
        last = {}
        for av in rest:
            key, _, v = av.partition("=")
            key, v = key.strip(" \t").lower(), v.strip(" \t")
            if len(v) > 1024:
                continue
            if key == "expires":
                v = date_of(v)
                if v is None:
                    continue
                v = min(v, now + self.LIMIT)
            elif key == "max-age":
                if not re.fullmatch(r"-?\d+", v):
                    continue
                v = now + min(int(v), self.LIMIT) if int(v) > 0 else -(1 << 60)
            elif key == "domain":
                v = (v[1:] if v.startswith(".") else v).lower()
            last[key] = v
        ends = last.get("max-age", last.get("expires"))
        domain = last.get("domain", "")
        # An address is nobody's ending, but nobody is below it either, so its name as a domain says nothing new.
        if domain in ENDINGS or domain and ("." not in domain or is_address(domain)):
            if domain != host:
                return
            domain = ""
        if domain and not domain_match(host, domain):
            return
        alone, domain = not domain, domain or host
        p = last.get("path", "")
        if not p.startswith("/"):
            p = path[:path.rindex("/")] or "/"
        secure, hidden = "secure" in last, "httponly" in last
        here = self.secure(scheme, host)
        if secure and not here or hidden and "j" in way:
            return
        if not secure and not here and any(c["name"] == name and c["secure"] and site(c["domain"]) == site(domain) and (domain_match(c["domain"], domain) or domain_match(domain, c["domain"]))
                                           and path_match(p, c["path"]) for c in self.all):
            return
        same = last.get("samesite", "").lower()
        if "o" not in way and "v" not in way or same == "none" and not secure:
            return
        sign = (name or value).lower()
        if sign.startswith(("__secure-", "__host-")) and (not name or not secure):
            return
        if sign.startswith("__host-") and not (alone and last.get("path", "").startswith("/") and p == "/"):
            return
        self.made += 1
        new = dict(name=name, value=value, domain=domain, alone=alone, path=p, secure=secure, hidden=hidden, same=same, ends=ends, made=self.made)
        for c in self.all:
            if all(c[k] == new[k] for k in ("name", "domain", "alone", "path")):
                if "j" in way and c["hidden"]:
                    return
                new["made"] = c["made"]
                self.all.remove(c)
                break
        if ends is None or ends > now:
            self.all.append(new)

    def get(self, now, scheme, host, path, way):
        def fits(c):
            if not (c["domain"] == host if c["alone"] else domain_match(host, c["domain"])) or not path_match(path, c["path"]):
                return False
            if c["secure"] and not self.secure(scheme, host) or c["hidden"] and "j" in way or c["ends"] is not None and c["ends"] <= now:
                return False
            if "o" in way:
                return True
            return "v" in way and "j" not in way and (c["same"] == "none" or c["same"] != "strict" and "s" in way)

        found = sorted(filter(fits, self.all), key=lambda c: (-len(c["path"]), c["made"]))
        return "; ".join(c["name"] + "=" + c["value"] if c["name"] else c["value"] for c in found)


def any_date(r, now):
    d = datetime.fromtimestamp(now + r.choice([-1, 1, 1]) * r.randrange(10 ** r.randrange(1, 9)), timezone.utc)
    return r.choice([
        d.strftime("%a, %d %b %Y %H:%M:%S GMT"), d.strftime("%A, %d-%b-%y %H:%M:%S GMT"), d.strftime("%a %b %d %Y %H:%M:%S GMT+0000"), d.strftime("%d %B %Y"),
        d.strftime("%H:%M:%S %Y %b %d"), d.strftime("%d/%b/%Y:%H:%M:%S"), d.strftime("%a, 31 %b %Y %H:%M:%S GMT"), d.strftime("%Y-%m-%dT%H:%M:%SZ"), "0", "soon",
        d.strftime("%d %b %Y 24:00:00"), d.strftime("%d%b%Y %H:%M:%S"), d.strftime("%a, %d %b 1%y %H:%M:%S GMT")])


def any_attribute(r, now, host):
    def key(k):
        k = r.choice([k, k, k, k.upper(), k.lower()])
        return r.choice(["", " ", " ", "  ", "\t"]) + k + r.choice(["", "", "", " "])

    parts = host.split(".")
    domains = [host, "." + host, ".".join(parts[1:]), "." + ".".join(parts[1:]), ".".join(parts[-2:]), parts[-1], r.choice(HOSTS), "", ".", host.upper(), ".." + host]
    kind = r.choice(["Domain", "Domain", "Path", "Path", "Secure", "Secure", "HttpOnly", "SameSite", "SameSite", "Max-Age", "Expires", "Color", ""])
    value = {
        "Domain": lambda: r.choice(domains), "Path": lambda: r.choice(PATHS + ["", "a", "*", "/A"]), "Secure": lambda: r.choice(["", "", "no"]), "HttpOnly": lambda: "",
        "SameSite": lambda: r.choice(["Lax", "Strict", "None", "none", "STRICT", "x", ""]),
        "Max-Age": lambda: r.choice(["0", "-1", "60", "3600", "99999999999999999999", "5000000", "", "-", "1x", "+5", "007", "--1", "1.5"]),
        "Expires": lambda: any_date(r, now), "Color": lambda: "red", "": lambda: r.choice(["", "x"]),
    }[kind]()
    if not value and r.random() < 0.6:
        return key(kind)
    return key(kind) + "=" + r.choice(["", "", " "]) + value + r.choice(["", "", " "])


def cookies(r, out):
    store, now = Store(), 1_798_761_600
    hosts = r.sample(HOSTS, 3) + ["a.example.com", "example.com"]
    for _ in range(r.randrange(4, 40)):
        now += r.choice([0, 1, 7, 61, 3601, 90_001, 6_000_001])
        scheme, host, path = r.choice(["https", "https", "http"]), r.choice(hosts), r.choice(PATHS)
        way = r.choice(["ovs", "ovs", "ovs", "os", "o", "oj", "vs", "v", "s", "j", ""])
        url = f"{scheme}://{host}{path}"
        if r.random() < 0.6:
            name, value = r.choice(NAMES), r.choice(["1", "2", "a=b", "", '"q"', " x ", "__Host-x", "x,y"])
            text = r.choice([f"{name}={value}", f"{name}={value}", f"{name} = {value}", value]) + "".join(";" + any_attribute(r, now, host) for _ in range(r.choice([0, 1, 1, 2, 3, 5])))
            if r.random() < 0.01:
                text += r.choice(["\x00", "\n", "\x7f", "\t"])
            out("set", now, url, way, text)
            store.set(now, scheme, host, path, way, text)
        else:
            out("get", now, url, way, store.get(now, scheme, host, path, way))
    for host in hosts:
        out("get", now, f"https://{host}/a/b/c", "ovs", store.get(now, "https", host, "/a/b/c", "ovs"))


# --- Forms -----------------------------------------------------------------------------------------------------------

WORDS = ["", "a", "b c", "x&y=z", "caf\u00e9", "1+1", "~*-._", "\u4e2d", '"q"', "<i>", " two  ", "100%", "\U0001f600"]
NUMBER = re.compile(r"-?(\d+(\.\d+)?|\.\d+)([eE][+-]?\d+)?")
PAGE = "https://a.test/dir/page?old=1"


def html(t):
    return "".join(f"&#{ord(c)};" if c in "&<>\"'\r\n" else c for c in t)


def plain(x):
    """A number as a script writes it, for those that are made here."""
    return str(int(x)) if x == int(x) else repr(float(x))


class Field:
    """One control: its text in the page, and what it says to its form."""

    def __init__(self, r, n, off):
        self.r, self.id, self.off = r, f"f{n}", off
        self.name = r.choice(["", *"abcd", *"abcd", "n m", "\u00e9", '"'])
        self.attrs, self.inside, self.acts, self.wrong = {"id": self.id}, None, [], {}
        if self.name or r.random() < 0.5:
            self.attrs["name"] = self.name
        self.own_off = r.random() < 0.1
        if self.own_off:
            self.attrs["disabled"] = ""
        self.kind = r.choice(["text", "text", "search", "tel", "password", "url", "email", "number", "range", "color", "date", "month", "time", "checkbox", "checkbox", "radio",
                              "radio", "hidden", "textarea", "textarea", "select", "select", "submit", "button", "image", "file", "reset", "nonsense"])
        self.tag, self.on, self.options = "input", False, []
        getattr(self, "make_" + self.kind, self.make_text)()

    @property
    def is_off(self):
        return self.off or self.own_off

    def flag(self, name, chance):
        if self.r.random() < chance:
            self.attrs[name] = ""
            return True
        return False

    def typed(self, text):
        """Somebody writes in it, if it lets them."""
        self.acts.append(("type", self.id, text))

    def make_text(self):
        r = self.r
        if self.kind != "text" or r.random() < 0.5:
            self.attrs["type"] = self.kind
        v = r.choice(WORDS + ["a\nb"])
        self.attrs["value"] = v
        self.value = self.clean(v)
        required, frozen = self.flag("required", 0.3), self.flag("readonly", 0.1)
        most = None
        if r.random() < 0.3:
            most = r.randrange(6)
            self.attrs["maxlength"] = str(most)
        typed = r.random() < 0.4
        if typed:
            v = r.choice(WORDS)
            self.value = self.clean(v)
            self.typed(v)
        units = len(self.value.encode("utf-16-le")) // 2
        if not frozen:
            self.wrong["valueMissing"] = required and not self.value
            self.wrong["tooLong"] = typed and most is not None and units > most
        if self.kind in ("text", "search", "tel", "password", "nonsense") and r.random() < 0.3 and not frozen:
            p, test = r.choice([("[a-z]+", r"[a-z]+"), ("a|b c", r"a|b c"), (r"\\d{3}%?".replace("\\\\", "\\"), r"\d{3}%?"), (".*", r"[^\n\r]*"), ("(", None)])
            self.attrs["pattern"] = p
            self.wrong["patternMismatch"] = bool(self.value) and test is not None and not re.fullmatch(test, self.value)

    def clean(self, v):
        v = v.replace("\n", "").replace("\r", "")
        return v.strip(" \t\f") if self.kind in ("url", "email") else v

    def make_number(self):
        r = self.r
        self.attrs |= {"type": "number", "value": r.choice(["", "5", "-3", "2.5", "x", "1e2", ".5", "5.", "+5", "08"])}
        self.numbers(lambda v: v if NUMBER.fullmatch(v) else "", lambda v: Fraction(float(v)), 1, ["3", "10", "-2", "x", ""])
        frozen = "readonly" in self.attrs
        if not frozen and self.acts:
            self.wrong["badInput"] = self.value == "" and self.acts[-1][2] != ""

    def numbers(self, clean, number, usual, ends):
        r, first = self.r, self.attrs["value"]
        self.value = clean(first)
        self.flag("readonly", 0.1)
        if r.random() < 0.3:
            v = r.choice(["7", "4.5", "abc", "-1", ""]) if self.kind == "number" else r.choice([first, ""])
            self.value = clean(v)
            self.typed(v)
        bounds = {}
        for name in ("min", "max"):
            if r.random() < 0.4:
                self.attrs[name] = r.choice(ends)
                if clean(self.attrs[name]):
                    bounds[name] = number(self.attrs[name])
        step = Fraction(usual)
        if self.kind == "number" and r.random() < 0.4:
            t = r.choice(["2", "0.5", "any", "0", "-1", "3"])
            self.attrs["step"] = t
            step = None if t == "any" else Fraction(t) if Fraction(t) > 0 else step
        required = self.flag("required", 0.3)
        if "readonly" in self.attrs:
            return
        n = number(self.value) if self.value else None
        base = bounds.get("min", number(first) if clean(first) else 0)
        self.wrong["valueMissing"] = required and n is None
        self.wrong["rangeUnderflow"] = n is not None and "min" in bounds and n < bounds["min"]
        self.wrong["rangeOverflow"] = n is not None and "max" in bounds and n > bounds["max"]
        if step is not None:
            self.wrong["stepMismatch"] = n is not None and (n - base) % step != 0

    def make_date(self):
        def days(v):
            return Fraction(datetime.strptime(v, "%Y-%m-%d").toordinal())

        def clean(v):
            try:
                return v if re.fullmatch(r"\d{4}-\d\d-\d\d", v) and days(v) else ""
            except ValueError:
                return ""

        self.attrs |= {"type": "date", "value": self.r.choice(["", "2027-01-02", "2026-02-29", "2024-02-29", "2027-1-2", "1999-12-31"])}
        self.numbers(clean, days, 1, ["2000-01-01", "2027-06-30", "2020-13-01", ""])

    def make_month(self):
        self.attrs |= {"type": "month", "value": self.r.choice(["", "2027-01", "2027-13", "1999-12", "2027-1"])}
        self.numbers(lambda v: v if re.fullmatch(r"\d{4}-(0[1-9]|1[0-2])", v) else "", lambda v: Fraction(int(v[:4]) * 12 + int(v[5:])), 1, ["2000-01", "2027-06", ""])

    def make_time(self):
        self.attrs |= {"type": "time", "value": self.r.choice(["", "12:30", "24:00", "09:05:30", "9:05", "00:00", "23:59:59.5"])}
        v = self.attrs["value"]
        self.value = v if re.fullmatch(r"([01]\d|2[0-3]):[0-5]\d(:[0-5]\d(\.\d{1,3})?)?", v) else ""

    def make_range(self):
        r = self.r
        low, high, step = r.choice([0, 0, -10, 5]), r.choice([100, 100, 20, -20]), r.choice([1, 1, 5, 7])
        self.attrs |= {"type": "range", "min": str(low), "max": str(high), "step": str(step)}
        v = r.choice([None, "50", "1000", "-50", "x", "12.4", "33"])
        if v is not None:
            self.attrs["value"] = v
        n = Fraction(v) if v and NUMBER.fullmatch(v) else low if high < low else Fraction(low + high, 2)
        n = max(low, min(n, max(high, low)))
        k = (n - low) / step
        k = int(k + Fraction(1, 2))
        while low + k * step > max(high, low):
            k -= 1
        self.value = plain(low + k * step)

    def make_color(self):
        v = self.r.choice(["#ff0000", "#ABCDEF", "red", "", "#fff", " #123456 "])
        self.attrs |= {"type": "color", "value": v}
        self.value = v.strip().lower() if re.fullmatch(r"#[0-9a-fA-F]{6}", v.strip()) else "#000000"

    def make_hidden(self):
        self.attrs |= {"type": "hidden", "value": self.r.choice(WORDS + ["a\nb"])}
        self.value = self.attrs["value"]
        if self.r.random() < 0.1:
            self.attrs["name"] = self.name = "_charset_"
            self.value = "UTF-8"

    def make_checkbox(self):
        r = self.r
        self.attrs["type"] = self.kind
        self.value = "on"
        if r.random() < 0.6:
            self.attrs["value"] = self.value = r.choice(WORDS)
        self.on = self.flag("checked", 0.4)
        self.required = self.flag("required", 0.3)
        if r.random() < 0.3:
            self.acts.append(("tick", self.id))

    make_radio = make_checkbox

    def make_file(self):
        self.attrs["type"] = "file"
        self.wrong["valueMissing"] = self.flag("required", 0.3)

    def make_submit(self):
        self.tag = self.r.choice(["input", "button"])
        self.attrs["type"] = self.kind
        self.value = ""
        if self.r.random() < 0.7:
            self.attrs["value"] = self.value = self.r.choice(WORDS)
        if self.tag == "button":
            self.inside = "go"

    make_button = make_reset = make_submit

    def make_image(self):
        self.attrs |= {"type": "image", "value": "v"}

    def make_textarea(self):
        r, self.tag = self.r, "textarea"
        v = r.choice(WORDS + ["a\nb", "\na", "a\r\nb\rc", "a\n"])
        self.inside = html(v)
        self.value = v.replace("\r\n", "\n").replace("\r", "\n")
        # The first new line of it belongs to the tag, however it is written.
        self.value = self.value.removeprefix("\n")
        required = self.flag("required", 0.3)
        if r.random() < 0.4:
            self.value = r.choice(["new\nline", "", "x"])
            self.typed(self.value)
        self.wrong["valueMissing"] = required and not self.value

    def make_select(self):
        r, self.tag = self.r, "select"
        many = self.flag("multiple", 0.4)
        rows = r.choice([None, None, "1", "4", "x"])
        if rows:
            self.attrs["size"] = rows
        one = not many and rows != "4"
        out, n = [], 0
        for g in range(r.randrange(4)):
            group = r.random() < 0.3
            off = group and r.random() < 0.3
            if group:
                out.append(f'<optgroup label=g{" disabled" if off else ""}>')
            for _ in range(r.randrange(3)):
                o = {"id": f"{self.id}o{n}", "off": off, "own": False, "on": r.random() < 0.3, "top": not group}
                n += 1
                text = r.choice(["a", " b  c ", "\u00e9", ""])
                o["value"] = " ".join(text.split())
                tags = ""
                if r.random() < 0.5:
                    o["value"] = r.choice(WORDS)
                    tags += f' value="{html(o["value"])}"'
                if r.random() < 0.15:
                    o["off"] = o["own"] = True
                    tags += " disabled"
                if o["on"]:
                    tags += " selected"
                self.options.append(o)
                out.append(f'<option id={o["id"]}{tags}>{text}</option>')
            if group:
                out.append("</optgroup>")
        self.inside = "".join(out)
        if not many:
            on = [o for o in self.options if o["on"]]
            for o in on[:-1]:
                o["on"] = False
            if not on and one:
                # The first that can be chosen is, and a list of one row shows nothing if there is none.
                for o in self.options:
                    if not o["off"]:
                        o["on"] = True
                        break
        if self.options and r.random() < 0.3:
            these = r.sample(self.options, r.randrange(len(self.options) + 1) if many else 1)
            self.acts.append(("choose", self.id, *(o["id"] for o in these)))
            for o in self.options:
                o["on"] = o in these
        required = self.flag("required", 0.4)
        hint = self.options[0] if one and self.options and self.options[0]["top"] and self.options[0]["value"] == "" else None
        self.wrong["valueMissing"] = required and not any(o["on"] and o is not hint for o in self.options)

    def text(self):
        attrs = "".join(f' {k}="{html(v)}"' for k, v in self.attrs.items())
        return f"<{self.tag}{attrs}>" + ("" if self.inside is None else f"{self.inside}</{self.tag}>")

    def entries(self, by):
        """What it gives to the list (HTML, section 4.10.22.4)."""
        if self.is_off or self.kind in ("submit", "button", "reset", "image") and by is not self:
            return []
        if self.kind == "image":
            dot = self.name + "." if self.name else ""
            return [(dot + "x", "3"), (dot + "y", "4")]
        if not self.name or self.kind in ("checkbox", "radio") and not self.on:
            return []
        if self.kind == "select":
            return [(self.name, o["value"]) for o in self.options if o["on"] and not o["off"]]
        return [(self.name, None)] if self.kind == "file" else [(self.name, self.value)]


def encoded(t):
    return "".join(chr(b) if re.match(rb"[A-Za-z0-9*\-._]", bytes([b])) else "+" if b == 32 else f"%{b:02X}" for b in t.encode("utf-8"))


def crlf(t):
    return re.sub(r"\r\n|\r|\n", "\r\n", t)


def forms(r, out):
    fields, body, n, off, free = [], [], 0, False, False
    for _ in range(r.randrange(1, 12)):
        if not off and not free and r.random() < 0.15:
            off = True
            body.append("<fieldset disabled>")
            if r.random() < 0.5:
                # What is in the first legend stays as it is.
                f = Field(r, n, False)
                n += 1
                fields.append(f)
                body.append(f"<legend>{f.text()}</legend>")
        f = Field(r, n, off)
        n += 1
        fields.append(f)
        body.append(f.text())
        if off and r.random() < 0.4:
            off = False
            body.append("</fieldset>")
    if off:
        body.append("</fieldset>")
    form = {}
    ways = {"action": ["", "/go", "go?x=1#f", "https://b.test", "?q"], "method": ["get", "post", "POST", "put", ""],
            "enctype": ["multipart/form-data", "text/plain", "application/x-www-form-urlencoded", "x", "Multipart/Form-Data"]}
    for k, all in ways.items():
        if r.random() < 0.6:
            form[k] = r.choice(all)
    buttons = [f for f in fields if f.kind in ("submit", "image") and not f.is_off]
    by = r.choice(buttons) if buttons and r.random() < 0.8 else None
    page = "".join(body)
    if by:
        own = {k: r.choice(all) for k, all in ways.items() if r.random() < 0.3}
        page = page.replace(f'<{by.tag} id="{by.id}"', f'<{by.tag} id="{by.id}"' + "".join(f' form{k}="{v}"' for k, v in own.items()))
        said = form | own
    else:
        said = form
    out("page", PAGE, "<form id=form" + "".join(f' {k}="{v}"' for k, v in form.items()) + f">{page}</form>")

    # Of round buttons with one name the last that is on is the one.
    def settle(f):
        if f.kind == "radio" and f.on and f.name:
            for o in fields:
                if o is not f and o.kind == "radio" and o.name == f.name:
                    o.on = False

    for f in fields[::-1]:
        settle(f)
    for f in fields:
        for a in f.acts:
            if a[0] == "tick" and not f.is_off:
                f.on = True if f.kind == "radio" else not f.on
                settle(f)
            out(*a)
    for f in fields:
        if f.kind == "checkbox":
            f.wrong["valueMissing"] = f.required and not f.on
        if f.kind == "radio":
            group = [o for o in fields if o.kind == "radio" and o.name == f.name]
            f.wrong["valueMissing"] = bool(f.name) and any(o.required for o in group) and not any(o.on for o in group)
        for name, is_so in f.wrong.items():
            out("wrong", f.id, name, "yes" if is_so and not f.is_off else "no")

    all = [e for f in fields for e in f.entries(by)]
    url = urljoin(PAGE, said["action"]) if said.get("action") else PAGE
    if not urlsplit(url).path:
        url += "/"
    pairs = [(crlf(k), crlf(v or "")) for k, v in all]
    query = "&".join(encoded(k) + "=" + encoded(v) for k, v in pairs)
    kind = sent = ""
    if said.get("method", "").lower() == "post":
        kind = said.get("enctype", "").lower()
        if kind == "multipart/form-data":
            def name(t):
                return t.replace("\r\n", "%0D%0A").replace('"', "%22")
            for (k, v), (_, raw) in zip(pairs, all):
                more = '; filename=""\r\nContent-Type: application/octet-stream' if raw is None else ""
                sent += f'--BOUNDARY\r\nContent-Disposition: form-data; name="{name(k)}"{more}\r\n\r\n{v}\r\n'
            sent += "--BOUNDARY--\r\n"
            kind += "; boundary=BOUNDARY"
        elif kind == "text/plain":
            sent = "".join(f"{k}={v}\r\n" for k, v in pairs)
        else:
            kind, sent = "application/x-www-form-urlencoded", query
    else:
        before, _, hash = url.partition("#")
        url = before.split("?")[0] + "?" + query + ("#" + hash if hash else "")
    out("send", "form", by.id if by else "-", url, kind, sent)


def main():
    what, first, count, to = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
    with Path(to).open("w", encoding="utf-8") as f:
        def line(*fields):
            f.write("\t".join(field(x if isinstance(x, str) else str(x)) for x in fields) + "\n")
        for n in range(first, first + count):
            line("case", f"{what} {n}")
            {"cookies": cookies, "forms": forms}[what](random.Random(f"{what} {n}"), line)


main()
