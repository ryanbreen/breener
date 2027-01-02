# What comes from elsewhere

Breener's code is written from the texts of standards. No source of another browser, engine, or library that does a part of this work
was read for it. What is in this repository and was not written for it is listed here.

| What | Where it is | Where it comes from |
| --- | --- | --- |
| The names of characters (`&amp;` and the others) | `crates/html/src/entities.txt` | The HTML standard of the WHATWG, section 13.5 |
| Names of encodings, and the tables of the old ones | `labels.txt` and `indexes.txt` in `crates/html/src` | The Encoding Standard of the WHATWG and its index files |
| The style sheet of HTML | `crates/css/src/ua.css` and `hints.css` | Written after section 15, "Rendering", of the HTML standard, whose text gives most rules as CSS |
| The style sheet of formulas | the same file | MathML Core of the W3C, appendix A |
| The distances of operators in formulas | `crates/layout/src/operators.rs`, made by `scripts/operators.py` | MathML Core, appendix B |
| The names of colors | `crates/css/src/colors.txt` | CSS Color 4 of the W3C |
| Classes for line breaks, directions, mirrored signs, compositions, joining, scripts, and punctuation | `crates/text/src/tables.rs`, made by `scripts/data.py` | The data files of Unicode 18.0 |
| How outlines of the kind CFF are read | `crates/text/src/cff.rs` | Written after Adobe's Technical Notes 5176 and 5177 |
| Which endings of names are shared by many owners | `deps/userland/crates/bu-http/data/public_suffix_list.dat` in Wonderland, read by `crates/url/src/site.rs` | The Public Suffix List, as data, under the Mozilla Public License 2.0 |
| The cases for cookies and for the checks of forms | Not here; `scripts/cases.py` reads them from the tables of web-platform-tests | web-platform-tests, under the BSD 3-Clause license |
| The decoders of PNG, JPEG, GIF, and WebP | `crates/picture/src` | Wonderland's `bu-picture`, by the same author, without the parts that write files |

Forms were written from the HTML standard, sending from it and from the standards of URL and of multipart forms (RFC 7578), cookies from RFC 6265bis, the rest of
the network's rules from RFC 6797, RFC 7617, RFC 7616, RFC 9110, RFC 8187, and Referrer Policy of the W3C, and the keychain from Apple's reference for Keychain
Services. What `scripts/chance.py` expects was written from the same texts, apart from the code that it tries.

`scripts/data.py FOLDER` makes the tables again from these files: `entities.json` (HTML), `encodings.json` and `indexes.json` (the Encoding
Standard), `color4.html` (CSS Color 4), and from Unicode `LineBreak.txt`, `EastAsianWidth.txt`, `DerivedBidiClass.txt`, `BidiBrackets.txt`, `BidiMirroring.txt`,
`ArabicShaping.txt`, `UnicodeData.txt`, and `emoji-data.txt`. `scripts/operators.py` reads the text of MathML Core.

The texts of the WHATWG are under the Creative Commons Attribution 4.0 license, and parts of them that are in source code under the
BSD 3-Clause license. Those of the W3C are under the W3C Document License and its Software and Document License. Unicode's data files are under
the Unicode License v3.

The tests of others that Breener runs (html5lib-tests and web-platform-tests) are not in this repository. [tests.md](tests.md) says which
state of them was used. Only the tests themselves were read, and none of the programs that come with them.
