#!/usr/bin/env python3
"""Make crates/layout/src/operators.rs from a saved copy of MathML Core (https://www.w3.org/TR/mathml-core/)."""
import html
import re
import sys

text = html.unescape(re.sub(r"<[^>]+>", "", open(sys.argv[1], encoding="utf-8").read()))
part = text[text.index("716 entries"):]
part = part[:part.index("Figure 27")]
ranges = []
for one in re.findall(r"\{0x([0-9A-F]{4})\}|\[0x([0-9A-F]{4})[^0]0x([0-9A-F]{4})\]", part):
    low, high = (one[0], one[0]) if one[0] else one[1:]
    ranges.append((int(low, 16), int(high, 16)))
count = sum(b - a + 1 for a, b in ranges)
assert count == 716, count
out = ["//! The operators of formulas (MathML Core, appendix B.1, figure 27), made by scripts/operators.py.", "",
       "/// The four highest bits are the category, and the rest is the character and the form.", "#[rustfmt::skip]",
       f"pub const ENTRIES: [(u16, u16); {len(ranges)}] = ["]
line = "   "
for a, b in ranges:
    word = f" (0x{a:04x}, 0x{b:04x}),"
    if len(line) + len(word) > 140:
        out.append(line)
        line = "   "
    line += word
out += [line, "];", ""]
open(sys.argv[2], "w", encoding="utf-8").write("\n".join(out))
