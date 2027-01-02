# Tests, and how many pass

The tests of others are not in this repository. `breener-suite` (in `crates/suite`) runs them from a folder, without a window. Only the tests
themselves were read and used, and none of the programs that come with them.

## HTML

[html5lib-tests](https://github.com/html5lib/html5lib-tests) at commit `c5495c539ca8a79c3c5107f5f14010bcff9a35d5`:

| Part | Pass | Fail | Not run |
| --- | --- | --- | --- |
| Tokenizer | 7,039 | 0 | 11 |
| Tree construction | 3,890 | 8 | 6 |

- The eleven of the tokenizer hold half of a pair of UTF-16, which no text in Breener can hold.
- Six need scripts: `scripted_adoption01`, `scripted_ark`, two of `scripted_foster01`, and two of `scripted_webkit01`.
- The eight that fail are four tests in `webkit02.dat`, each run as a whole page and piece by piece. They are about `selectedcontent`, which copies
  the chosen option of a list into its button.

## Text

Against the data files of Unicode 18.0: line breaks (UAX 14), 19,346 of 19,346, and the order of two directions (UAX 9), 91,707 of 91,707.

## Styles and layout

The reference tests of [web-platform-tests](https://github.com/web-platform-tests/wpt) at commit `2aa891eb3024f058cba64dd21b947b49320ecafd`. A test
passes when its picture is the same as that of its reference, pixel by pixel, or as far from it as the test itself allows.

| Part | Pass | Fail | Not run |
| --- | --- | --- | --- |
| CSS 2 (`css/CSS2`) | 5,477 | 411 | 425 |
| Cascade (`css/css-cascade`) | 26 | 8 | 18 |
| Flexible boxes (`css/css-flexbox`) | 784 | 174 | 76 |
| Grid (`css/css-grid`) | 783 | 949 | 160 |
| Tables (`css/css-tables`) | 113 | 40 | 48 |
| Text (`css/css-text`) | 1,046 | 424 | 116 |
| Selectors (`css/selectors`) | 106 | 12 | 113 |

Those that were not run need scripts, or else paper, somebody's hands, or settings of a browser. What most of the failures have in common:

- **Grid:** `grid-lanes`, which is new and which Breener does not know, is about three quarters of them. Then come `subgrid`, and items on a baseline.
- **Text at whole pixels.** A letter starts at a whole pixel, so a word that is cut in two boxes can stand one pixel beside the same word in one.
  This is most of the rest in CSS 2, and many of the tests of text.
- **Text:** automatic hyphenation, `text-autospace`, `word-space-transform`, `hanging-punctuation`, ligatures, and the scripts of South and Southeast Asia.
- **Lines from top to bottom** (`writing-mode`), in all parts.
- **Smaller ones:** `::first-line`, `background-attachment: fixed`, margins beside `clear`, `visibility: collapse` in flexible boxes, and the last baseline.

## Pages that nobody would write

Each page is made from a number, so what goes wrong once can be made again: broken tags, wrong nesting, values that are far too large, tables and grids
in each other, and broken sheets, pictures, and addresses in them.

- @RANDOM@
- 88 pictures (PNG, JPEG, GIF, WebP, SVG, and fonts) were damaged 1,500 times each, 132,000 files in all. No panic, and the slowest took
  1.2 seconds.
- Twenty-three kinds of page with something nested 100,000 deep, from plain tags to grids, tables, selectors, `calc()`, and formulas: all of them end. The
  slowest is the one of grids, with 12 to 14 seconds and 2.5 GB.

## Twenty pages

Each was saved with what it loads in one visit, and is read from there, so these are times without a network. The width is 1,280 pixels. *First* is the first
text on the screen and *whole* the end of the last change, both from the moment when the address was asked for. *Memory* is that of the page's process. *Frames*
are the middle one and that for 99 of 100, while the page scrolls from top to bottom.

macOS ran in a virtual machine on a Mac (Apple silicon) that was very busy: the load was between 42 and 57 while these times were taken, so a quiet Mac is
several times faster. Breenix ran in its own on the same Mac, with a load between 57 and 66.

| Page | Nodes | First / whole, macOS, ms | First / whole, Breenix, ms | Memory, macOS, MB | Memory, Breenix, MB | Frames, macOS, ms | Frames, Breenix, ms |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikipedia, Roman Empire | 44,470 | 1593 / 3130 | 409 / 1405 | 168 | 101 | 6.4 / 22.0 | 9.9 / 16.9 |
| Wikipedia, countries by GDP | 10,018 | 900 / 2008 | 101 / 380 | 77 | 39 | 6.9 / 55.4 | 8.2 / 21.9 |
| Wikipedia, Fourier transform | 43,164 | 1035 / 2377 | 188 / 644 | 131 | 77 | 7.5 / 49.5 | 10.7 / 20.0 |
| Wikipedia, Cairo, in Arabic | 25,240 | 2071 / 3772 | 276 / 1054 | 169 | 89 | 10.2 / 64.3 | 10.8 / 33.5 |
| Wikipedia, Tokyo, in Japanese | 6,879 | 875 / 1872 | 63 / 250 | 85 | 32 | 9.3 / 56.9 | 3.8 / 10.1 |
| Wikipedia, Mosaic | 9,207 | 873 / 2061 | 81 / 333 | 93 | 41 | 5.4 / 24.5 | 7.6 / 13.2 |
| Wikipedia, Aurochs | 11,705 | 703 / 1763 | 104 / 364 | 100 | 42 | 6.2 / 29.4 | 11.9 / 21.5 |
| Wikipedia, periodic table, in German | 26,447 | 1368 / 2686 | 159 / 601 | 124 | 66 | 5.7 / 63.8 | 9.5 / 16.2 |
| Wikipedia, Jerusalem, in Hebrew | 23,344 | 1097 / 2476 | 254 / 946 | 165 | 82 | 6.4 / 36.2 | 9.1 / 26.3 |
| Wikipedia, periodic table | 36,700 | 2071 / 3589 | 228 / 818 | 144 | 89 | 8.5 / 74.4 | 10.1 / 20.7 |
| MDN, flex | 9,134 | 372 / 711 | 52 / 297 | 26 | 24 | 5.3 / 26.1 | 5.8 / 14.9 |
| HTML standard, parsing | 35,015 | 1354 / 2827 | 178 / 635 | 118 | 99 | 4.8 / 43.7 | 9.5 / 18.2 |
| An article of NPR | 1,980 | 478 / 1053 | 78 / 313 | 40 | 34 | 3.8 / 20.9 | 7.0 / 19.9 |
| A blog post | 850 | 169 / 518 | 38 / 110 | 23 | 15 | 4.5 / 15.0 | 8.6 / 18.7 |
| The first page of the web | 122 | 174 / 174 | 8 / 8 | 12 | 6 | ? / ? | ? / ? |
| A page without any style | 108 | 109 / 109 | 10 / 10 | 13 | 7 | 7.9 / 279.4 | 11.6 / 275.6 |
| RFC 9110 | 38,353 | 936 / 2284 | 201 / 714 | 119 | 87 | 5.9 / 81.3 | 10.5 / 15.8 |
| Pride and Prejudice | 12,121 | 709 / 6501 | 310 / 1346 | 285 | 171 | 11.5 / 105.8 | 9.2 / 19.6 |
| Hacker News | 1,189 | 560 / 770 | 25 / 167 | 19 | 12 | 9.3 / 563.1 | 12.4 / 110.6 |
| Debian, about | 705 | 1029 / 1797 | 42 / 72 | 64 | 13 | 7.5 / 218.8 | 9.3 / 122.1 |

An idle window takes no time of the processor on either system (0 ticks over ten seconds on Breenix, and 0.0 percent on macOS).

`breener --save FOLDER ADDRESS` saves a page in this way, and `breener --saved FOLDER --measure ADDRESS` says the figures again.
