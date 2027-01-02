# Tests, and how many pass

The tests of others are not in this repository. `breener-suite` (in `crates/suite`) runs them from a folder, without a window. Only the tests
themselves were read and used, and none of the programs that come with them.

## HTML

[html5lib-tests](https://github.com/html5lib/html5lib-tests) at commit `c5495c539ca8a79c3c5107f5f14010bcff9a35d5`:

| Part | Pass | Fail | Not run |
| --- | --- | --- | --- |
| Tokenizer | 7,039 | 0 | 11 |
| Tree construction | 3,890 | 8 | 6 |

- The eleven of the tokenizer are those with half of a pair of UTF-16, which no text in Breener can hold, and those for a tree that becomes XML.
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
| CSS 2 (`css/CSS2`) | 5,482 | 406 | 425 |
| Cascade (`css/css-cascade`) | 26 | 8 | 18 |
| Flexible boxes (`css/css-flexbox`) | 786 | 172 | 76 |
| Grid (`css/css-grid`) | 783 | 949 | 160 |
| Tables (`css/css-tables`) | 113 | 40 | 48 |
| Text (`css/css-text`) | 1,089 | 381 | 116 |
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

- 1,081,479 pages were made and laid out while this was written, each with the code of the moment, and the last 71,714 with the layout of this commit. None
  ended in a panic or went on for ever. The slowest took 4.1 seconds.
- 88 pictures (PNG, JPEG, GIF, WebP, and SVG) were damaged 1,500 times each, 132,000 files in all. No panic, and the slowest took
  1.2 seconds.
- Twenty-two kinds of page with something nested or repeated 100,000 times, from plain tags to grids, tables, selectors, `calc()`, and formulas: all of them
  end, within four seconds and with at most 1.3 GB.

## Pages, servers, and processes that want to end the window

`breener-suite hostile` tries them in a window without a screen. The window is a process of its own, and the suite watches it from outside: it goes on to
the end, keeps within its memory (2,000 MB for everything), answers each key, click, and turn of the wheel within half a second, draws each frame within
half a second, and closes the tab at the end.

- **By name**, 22 cases: boxes, shadows, and letters of any size and number, elements that stick inside each other, large pictures, gradients, one picture in many
  sizes, a font whose kerning never ends, a process that sends pictures, lists, or questions without end, an answer without end, packed
  or not, a server that drips beside a tab that loads normally all the time, a page that names itself after another, a process that cannot be started, a
  link from the network to a file, a file without an end, a question from elsewhere to this computer, and a process that asks for its own page again when the server leads elsewhere. All pass. The first version
  failed 18 of the first 20, which were written from two reviews. One more was found by the runs below, and the last by a later review.
- **By chance, pages.** `breener-suite hostile-pages COUNT [FIRST]` makes pages with sizes up to the largest and much of everything, and does with each what
  somebody could do. In 34,000 pages no window ended, none used more than 1,217 MB, and each tab was closed.
- **By chance, messages.** `breener-suite hostile-messages COUNT [FIRST]` has a page's process that says anything that fits the form of a message, about 30
  times in each conversation. In 21,000 conversations, about 600,000 messages, no window ended, none used more than 1,613 MB, and each tab was closed.
- The tests of `breener-net` have servers that stall, drip, lie about lengths, and pack much into little, each beside a request that has to be answered
  meanwhile, and a page from elsewhere that leads to this computer by seven forms of its address, or into the house, and a redirect to a file.

What is slow beside other windows is tried again alone, up to three times. Seven of the pages and 38 of the conversations stayed
slow even then, while the Mac was very busy. Most had letters of 500 to 1,000 pixels, which the graphics device took a second for; letters above 300 pixels are
shapes since then, and all but four of the 45 were quick in the first run after that. Those four were quick in one of the next
runs. The slowest of them has hundreds of covers as large as the window on each other, which take their time on the graphics device that other programs
used too: the window's own part was less than 20 ms.

## Scripts

The engine, Wonderland's bu-js, passes 43,718 of the 43,802 tests of test262 (99.81 percent). What it gives a page is tested by
web-platform-tests, at the commit above. Only the tests are used: `breener-suite wpt` opens each page as the window would, and
`scripts/wpt-server.py` is a small server of our own that answers what the tests ask for, so a test whose own program on the server is not one of the kinds that it
knows fails here. *Together* counts the single tests, and two folders have most of them.

| Folder | Pages | Of them without a failure | Tests | Pass | Share |
| --- | --- | --- | --- | --- | --- |
| `dom/nodes` | 426 | 263 | 13,984 | 12,063 | 86.3 % |
| `dom/abort` | 6 | 4 | 37 | 32 | 86.5 % |
| `dom/collections` | 12 | 12 | 60 | 60 | 100.0 % |
| `dom/events` | 106 | 76 | 767 | 640 | 83.4 % |
| `dom/lists` | 5 | 4 | 189 | 188 | 99.5 % |
| `dom/ranges` | 66 | 38 | 44,678 | 40,295 | 90.2 % |
| `dom/traversal` | 18 | 15 | 1,610 | 1,605 | 99.7 % |
| `domparsing` | 102 | 22 | 2,744 | 402 | 14.7 % |
| `html/dom` | 264 | 124 | 65,357 | 63,877 | 97.7 % |
| `html/webappapis` | 334 | 139 | 1,271 | 854 | 67.2 % |
| `html/semantics/scripting-1` | 554 | 221 | 3,265 | 1,953 | 59.8 % |
| `custom-elements` | 223 | 72 | 4,757 | 3,701 | 77.8 % |
| `shadow-dom` | 194 | 66 | 806 | 501 | 62.2 % |
| `fetch/api` | 183 | 84 | 2,457 | 1,936 | 78.8 % |
| `xhr` | 358 | 224 | 1,279 | 927 | 72.5 % |
| `url` | 50 | 34 | 10,717 | 10,344 | 96.5 % |
| `encoding` | 60 | 36 | 12,157 | 11,808 | 97.1 % |
| `uievents` | 18 | 12 | 122 | 106 | 86.9 % |
| `resize-observer` | 37 | 21 | 58 | 36 | 62.1 % |
| `intersection-observer` | 168 | 55 | 401 | 199 | 49.6 % |
| Together | 3,184 | 1,522 | 166,716 | 151,527 | 90.9 % |

What the failures have in common:

- **Parts that are missing:** what scripts do inside a framed page, forms, service workers, registries of custom elements for one tree, style sheets
  that a script imports, and answers that are read while they arrive. Many of the pages of `custom-elements`, `shadow-dom`, and
  `html/webappapis` need one of these.
- **Tests of what is only proposed**, which have `tentative` in their names. One page about the words of ARIA has 1,160 of the failures of `html/dom`.
- **Hands:** pages that press keys, move a pointer, or answer a dialog through a browser's own driver.

## One change costs one change

*That nothing is forgotten.* `breener-suite twins` makes a page from a number and changes it at random: classes, texts, attributes, rules, elements that come, go, and
move, the size of the window, and where the pointer is. After each step every style, every place, and the list for the window are compared with those of a page that is made
anew from the same tree, and the top of it is drawn both ways and compared pixel by pixel. 300,000 steps on 15,000 pages were all the same with the code of this
commit, after about 1.8 million steps of earlier runs had found what there was to find.

*What it costs.* On a page of 44,000 nodes, one change and then a question for a size (`offsetHeight`), in milliseconds, the middle one of many on a busy Mac:

| Nothing | A class | A class that changes a height | A text | A longer text | A color | A new element | An element less | Ten questions | A class of `body` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1.6 | 1.6 | 3.3 | 3.0 | 3.2 | 1.9 | 3.5 | 3.0 | 3.0 | 47 |

## Scripts that want to do harm

The cases by name of `breener-suite hostile` have seven more, which are scripts: one without an end, one that takes memory, one that makes elements for ever, one that changes
all of them, one that goes to another page all the time, one with very many requests, and timers without an end. All seven pass: none of them stopped the window or ended it.
The one that takes memory came to 1,065 MB, the one that makes elements to 930 MB, and the one with the questions to 428 MB, and the others stayed below 200 MB. While the
machine was very busy, single frames took longer than the half second that is allowed.

The messages of this round are in the conversations by chance too: a process that says any of them found one that ended the window, a menu of choices at a place that no
page has, and after the repair 2,000 conversations ended none. The window had 1,338 MB at most.

## Thirty pages

Each was saved with what it loads in one visit, and is read from there, so these are times without a network. The last ten are programs rather than texts. The width is 1,280
pixels. *First* is the first text on the screen and *whole* the moment when all is there and the scripts have nothing more to do at once, both in
milliseconds from when the address was asked for. *Memory* is that of the page's process, in MB. *Frames* are the middle one and that for 99 of 100, in milliseconds, while
the page scrolls from top to bottom. *Before* is the program as it was before it had scripts. Each figure is the lowest of two, as other
work was going on all the time.

On macOS, in a virtual machine on a Mac (Apple silicon):

| Page | Nodes | First / whole, with | without | before | Memory, with | without | before | Frames, with | without |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Wikipedia, Roman Empire | 45,193 | 353 / 1,732 | 528 / 591 | 472 / 1,387 | 169 | 192 | 164 | 1.8 / 5.6 | 2.1 / 8.7 |
| Wikipedia, countries by GDP | 10,258 | 220 / 523 | 298 / 337 | 194 / 528 | 101 | 111 | 112 | 2.0 / 12.7 | 1.6 / 8.9 |
| Wikipedia, Fourier transform | 73,951 | 477 / 1,549 | 401 / 444 | 354 / 916 | 269 | 174 | 147 | 1.6 / 9.8 | 3.0 / 19.6 |
| Wikipedia, Cairo, in Arabic | 25,699 | 499 / 2,153 | 531 / 911 | 398 / 1,134 | 188 | 107 | 157 | 2.5 / 9.8 | 2.3 / 11.1 |
| Wikipedia, Tokyo, in Japanese | 7,128 | 193 / 475 | 149 / 167 | 172 / 353 | 109 | 80 | 82 | 2.0 / 14.9 | 2.3 / 11.7 |
| Wikipedia, Mosaic | 9,432 | 162 / 466 | 201 / 252 | 155 / 446 | 96 | 89 | 92 | 1.3 / 3.7 | 1.6 / 19.9 |
| Wikipedia, Aurochs | 11,988 | 217 / 495 | 199 / 225 | 154 / 395 | 123 | 91 | 94 | 2.3 / 7.9 | 1.8 / 6.4 |
| Wikipedia, periodic table, in German | 28,610 | 248 / 1,034 | 296 / 364 | 216 / 670 | 251 | 149 | 128 | 1.7 / 4.9 | 1.7 / 4.4 |
| Wikipedia, Jerusalem, in Hebrew | 24,142 | 246 / 1,517 | 372 / 558 | 316 / 954 | 172 | 153 | 155 | 2.1 / 17.0 | 1.9 / 8.5 |
| Wikipedia, periodic table | 37,568 | 306 / 1,108 | 380 / 413 | 272 / 756 | 274 | 171 | 152 | 1.8 / 8.7 | 1.7 / 4.6 |
| MDN, flex | 20,692 | 176 / 771 | 101 / 101 | 90 / 177 | 150 | 31 | 26 | 1.3 / 11.6 | 1.2 / 5.2 |
| HTML standard, parsing | 35,016 | 261 / 337 | 252 / 357 | 205 / 713 | 183 | 138 | 123 | 1.4 / 7.5 | 1.3 / 7.6 |
| An article of NPR | 3,175 | 763 / 3,936 | 99 / 131 | 93 / 200 | 458 | 40 | 40 | 1.0 / 4.6 | 1.0 / 4.2 |
| A blog post | 1,098 | 84 / 156 | 61 / 93 | 63 / 175 | 61 | 24 | 23 | 1.0 / 5.1 | 1.0 / 5.2 |
| The first page of the web | 122 | 44 / 44 | 40 / 40 | 41 / 41 | 15 | 15 | 12 | - | - |
| A page without any style | 111 | 61 / 77 | 43 / 43 | 41 / 41 | 28 | 15 | 14 | 1.9 / 54.1 | 1.7 / 52.4 |
| RFC 9110 | 38,408 | 190 / 391 | 175 / 175 | 185 / 596 | 132 | 104 | 113 | 1.2 / 2.8 | 1.4 / 3.3 |
| Pride and Prejudice | 12,121 | 87 / 413 | 89 / 370 | 212 / 814 | 231 | 231 | 236 | 2.6 / 4.9 | 2.5 / 5.7 |
| Hacker News | 1,181 | 103 / 123 | 66 / 70 | 65 / 125 | 30 | 20 | 19 | 1.7 / 33.3 | 2.8 / 40.3 |
| Debian, about | 706 | 115 / 118 | 91 / 95 | 107 / 188 | 76 | 64 | 64 | 1.7 / 30.9 | 1.3 / 26.8 |
| *React, learn* | 6,881 | 252 / 1,048 | 109 / 109 | 127 / 243 | 140 | 38 | 40 | 0.9 / 29.4 | 1.0 / 29.2 |
| *GitHub, a repository* | 5,529 | 301 / 1,981 | 176 / 198 | 215 / 629 | 592 | 67 | 324 | 1.5 / 108.3 | 1.1 / 63.8 |
| *The Guardian, first page* | 5,987 | 171 / 623 | 173 / 572 | 137 / 718 | 117 | 100 | 128 | 1.1 / 8.6 | 1.5 / 12.8 |
| *OpenStreetMap* | 1,341 | 383 / 521 | 125 / 138 | 127 / 293 | 201 | 95 | 90 | - | - |
| *IKEA, chairs* | 9,030 | 245 / 1,487 | 166 / 437 | 130 / 547 | 236 | 78 | 63 | 0.9 / 12.4 | 0.6 / 7.3 |
| *A forum (Discourse)* | 2,385 | 212 / 236 | 138 / 138 | 119 / 204 | 83 | 68 | 59 | 1.2 / 49.9 | 1.3 / 48.9 |
| *TodoMVC, React* | 241 | 71 / 104 | 48 / 48 | 39 / 39 | 40 | 15 | 13 | 60.7 / 60.7 | - |
| *Search of Hacker News* | 1,504 | 144 / 180 | 47 / 47 | 48 / 48 | 65 | 16 | 14 | 2.4 / 29.2 | - |
| *crates.io, a library* | 2,037 | 554 / 155 | 44 / 44 | 45 / 98 | 131 | 17 | 15 | 1.0 / 58.5 | - |
| *Rust, documentation of Vec* | 38,443 | 309 / 488 | 253 / 447 | 223 / 730 | 152 | 141 | 113 | 1.3 / 9.0 | 1.3 / 11.7 |

On Breenix, in another one on the same Mac:

| Page | Nodes | First / whole, with | without | before | Memory, with | without | before | Frames, with | without |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Wikipedia, Roman Empire | 45,193 | 206 / 1,125 | 350 / 523 | 192 / 702 | 212 | 140 | 107 | 8.1 / 25.0 | 7.7 / 21.6 |
| Wikipedia, countries by GDP | 10,258 | 92 / 411 | 114 / 293 | 74 / 283 | 92 | 57 | 42 | 7.5 / 13.6 | 6.1 / 15.8 |
| Wikipedia, Fourier transform | 73,951 | 171 / 1,037 | 252 / 426 | 136 / 454 | 269 | 119 | 92 | 7.5 / 17.4 | 7.2 / 16.1 |
| Wikipedia, Cairo, in Arabic | 25,699 | 211 / 1,240 | 265 / 488 | 174 / 667 | 193 | 132 | 96 | 7.8 / 20.6 | 7.7 / 23.0 |
| Wikipedia, Tokyo, in Japanese | 7,128 | 102 / 374 | 69 / 230 | 62 / 238 | 90 | 46 | 36 | 6.8 / 46.5 | - |
| Wikipedia, Mosaic | 9,430 | 91 / 378 | 97 / 276 | 77 / 297 | 90 | 55 | 43 | 6.4 / 20.8 | 6.4 / 16.8 |
| Wikipedia, Aurochs | 11,988 | 100 / 371 | 99 / 262 | 74 / 252 | 101 | 57 | 44 | 9.2 / 17.9 | 8.4 / 12.7 |
| Wikipedia, periodic table, in German | 28,610 | 131 / 680 | 161 / 316 | 105 / 399 | 203 | 94 | 71 | 7.0 / 22.5 | 6.4 / 22.3 |
| Wikipedia, Jerusalem, in Hebrew | 24,140 | 164 / 1,363 | 195 / 365 | 142 / 532 | 194 | 125 | 90 | 6.6 / 23.1 | 6.3 / 22.7 |
| Wikipedia, periodic table | 37,568 | 186 / 968 | 240 / 401 | 148 / 528 | 256 | 128 | 97 | 7.3 / 19.5 | 7.3 / 20.2 |
| MDN, flex | 10,349 | 81 / 300 | 57 / 57 | 43 / 210 | 142 | 38 | 26 | 4.5 / 12.5 | 4.9 / 11.6 |
| HTML standard, parsing | 35,016 | 171 / 220 | 191 / 236 | 138 / 491 | 171 | 120 | 108 | 6.3 / 11.9 | 7.0 / 12.4 |
| An article of NPR | 3,178 | 571 / 3,135 | 53 / 197 | 53 / 219 | 564 | 39 | 36 | 6.2 / 30.2 | 6.1 / 24.5 |
| A blog post | 1,098 | 61 / 112 | 41 / 60 | 28 / 81 | 59 | 26 | 18 | 6.2 / 15.3 | 6.6 / 32.0 |
| The first page of the web | 122 | 8 / 8 | 11 / 11 | 9 / 9 | 9 | 9 | 6 | - | - |
| A page without any style | 111 | 29 / 45 | 9 / 9 | 8 / 8 | 23 | 9 | 7 | 7.2 / 112.4 | 7.7 / 123.9 |
| RFC 9110 | 38,408 | 171 / 391 | 159 / 159 | 138 / 491 | 129 | 99 | 94 | 8.0 / 13.0 | 8.0 / 12.7 |
| Pride and Prejudice | 12,121 | 65 / 473 | 63 / 541 | 172 / 847 | 225 | 225 | 195 | 7.4 / 47.7 | 7.5 / 43.3 |
| Hacker News | 1,181 | 45 / 62 | 23 / 41 | 22 / 82 | 28 | 15 | 14 | 8.1 / 84.8 | 8.0 / 88.7 |
| Debian, about | 706 | 52 / 67 | 33 / 49 | 32 / 58 | 27 | 15 | 13 | 6.1 / 85.1 | 6.4 / 89.5 |
| *React, learn* | 6,881 | 285 / 1,030 | 230 / 230 | 270 / 329 | 160 | 41 | 39 | 5.8 / 41.2 | 6.0 / 43.5 |
| *GitHub, a repository* | 5,331 | 419 / 1,552 | 309 / 342 | 176 / 538 | 577 | 84 | 187 | 5.2 / 75.2 | 4.0 / 66.6 |
| *The Guardian, first page* | 5,987 | 137 / 659 | 128 / 626 | 107 / 737 | 101 | 76 | 118 | 4.1 / 50.1 | 4.5 / 44.8 |
| *OpenStreetMap* | 1,341 | 294 / 524 | 56 / 173 | 47 / 163 | 126 | 37 | 26 | - | - |
| *IKEA, chairs* | 9,790 | 199 / 1,570 | 138 / 575 | 93 / 563 | 281 | 67 | 63 | 4.9 / 76.0 | 2.5 / 27.7 |
| *A forum (Discourse)* | 2,385 | 165 / 187 | 98 / 98 | 92 / 150 | 94 | 82 | 71 | 4.4 / 120.2 | 4.9 / 126.5 |
| *TodoMVC, React* | 241 | 36 / 74 | 14 / 14 | 15 / 15 | 32 | 10 | 8 | - | - |
| *Search of Hacker News* | 1,504 | 90 / 128 | 15 / 15 | 16 / 16 | 55 | 10 | 9 | 13.3 / 51.7 | - |
| *crates.io, a library* | 2,037 | 816 / 132 | 14 / 14 | 13 / 29 | 90 | 12 | 11 | 28.1 / 110.6 | - |
| *Rust, documentation of Vec* | 38,443 | 206 / 405 | 161 / 342 | 116 / 428 | 138 | 115 | 84 | 6.3 / 16.8 | 5.9 / 16.7 |

A page without its scripts against the same page before this round, in the middle of the thirty: the first text comes after 1.12 times the time on macOS and 1.26 times on
Breenix, and the whole page after 0.57 and 0.80 times. The files are there at once here, so the first picture of a long article is now the whole article with its styles,
and not a part of it. Scrolling takes the same time, and the page's process 1.06 and 1.28 times the memory. With its scripts a page needs about 2.4 times as long until
all is there, and 1.5 and 2 times the memory.

`--no-scripts` gives the column *without*. A dash is a page that does not scroll, or that has no text without its scripts.

All thirty come up on both systems and look as they should, with these exceptions. OpenStreetMap shows its controls, and in the place of the map the pictures with which its server
refuses a browser whose name it does not know. The forum gives its simple view, as it does to every browser that it does not know.
On crates.io the small pictures of people are an empty white shape that is too large, as lengths that count from a container count from the window here. Its page asks
for its data only when it is *whole*, so its first text comes later.

## Where the time goes

Samples of the page's process while the three heaviest pages came up, as shares of the time in which it worked:

| | NPR | IKEA | Wikipedia, Roman Empire |
| --- | --- | --- | --- |
| Scripts running, with the functions of the engine | 40 % | 19 % | 1 % |
| Reading scripts | 10 % | 14 % | 0 % |
| Collector | 1 % | 1 % | 0 % |
| The document for scripts | 10 % | 8 % | 1 % |
| Styles | 10 % | 18 % | 48 % |
| Memory: taking, freeing, and copying | 15 % | 13 % | 11 % |
| Pictures | 1 % | 6 % | 11 % |
| Hashing | 4 % | 3 % | 7 % |
| Boxes, places, text, the tree, and the list | 3 % | 6 % | 17 % |
| The rest | 7 % | 12 % | 5 % |

So a faster engine helps NPR most. On the long article most of the time goes to the first matching of selectors. A hash that is made for speed would give a few percent everywhere.

An idle window takes no time of the processor on either system (0 ticks over ten seconds on Breenix, and 0.0 percent on macOS).

`breener --save FOLDER ADDRESS` saves a page in this way, and `breener --saved FOLDER --measure ADDRESS` says the figures again.
