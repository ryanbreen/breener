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
| CSS 2 (`css/CSS2`) | 5,484 | 404 | 425 |
| Cascade (`css/css-cascade`) | 26 | 8 | 18 |
| Flexible boxes (`css/css-flexbox`) | 787 | 171 | 76 |
| Grid (`css/css-grid`) | 783 | 949 | 160 |
| Tables (`css/css-tables`) | 113 | 40 | 48 |
| Text (`css/css-text`) | 1,088 | 382 | 116 |
| Selectors (`css/selectors`) | 106 | 12 | 113 |
| How HTML looks (`html/rendering`) | 219 | 70 | 78 |
| Forms (`html/semantics/forms`) | 27 | 26 | 107 |
| Going and coming (`html/browsers`) | 1 | 0 | 3 |

Those that were not run need scripts, or else paper, somebody's hands, or settings of a browser. What most of the failures have in common:

- **Grid:** `grid-lanes`, which is new and which Breener does not know, is about three quarters of them. Then come `subgrid`, and items on a baseline.
- **Text at whole pixels.** A letter starts at a whole pixel, so a word that is cut in two boxes can stand one pixel beside the same word in one.
  This is most of the rest in CSS 2, and many of the tests of text.
- **Text:** automatic hyphenation, `text-autospace`, `word-space-transform`, `hanging-punctuation`, ligatures, and the scripts of South and Southeast Asia.
- **Lines from top to bottom** (`writing-mode`), in all parts.
- **Forms and their looks:** lists whose button and options a page draws by itself (`appearance: base-select`), sliders from top to bottom, and buttons that are
  flexible boxes or grids inside.
- **Smaller ones:** `::first-line`, `background-attachment: fixed`, margins beside `clear`, `visibility: collapse` in flexible boxes, and the last baseline.

## Cookies, forms, and logins

Most of web-platform-tests for cookies and forms are scripts, and Breener runs none yet. But many of them are tables: what goes in, and what has to come out.
`scripts/cases.py` reads 1,252 such cases from the tables of `cookies` (attributes, names, values, sizes, order, encoding, paths, and prefixes) and of
`html/semantics/forms` (every check of a field), and `breener-suite cases` gives them to the same code that a page uses. 1,251 come out right. The
other one has a step of 3e-15 for the value 17, which a number of 64 bits cannot hold.

`scripts/chance.py` has a second, small description of cookies and of sending forms, written from the standards apart from the code. It makes cases by chance, and both have to
agree: 80,000 series of cookies and 80,000 forms, all of them the same.

What a person does was tried against a server with five sites of its own, by a window without a screen, a pointer, and keys, and what counts is the bytes that the server got:

| Part | Cases |
| --- | --- |
| Filling in and sending: every control, by hand and by keys, Tab and Return, three kinds of body, other character sets, files, and what stops a form | 68 |
| Cookies between sites: domains, paths, `SameSite`, redirects, pictures of others, prefixes, limits, and the end of a session | 48 |
| Logins: Basic and Digest, asking again, a form with redirects through three sites, keeping and filling a password, and who does not get it | 23 |
| Downloads and going on with one, the next start, private tabs, clearing, and a form that leaves HTTPS | 10 |
| What was written is there again after going back, and another site does not get it | 3 |
| Names of sites as long as they can be, fields for a password that nobody sees, an address with a password in it, a file without its mark, clearing beside a second Breener, and a private download that still runs | 16 |

All of them pass.

**A crash at each write.** A store is cut off after each byte that it writes, over several series of changes with the file written anew between them, and opened again. It always has the
changes up to some point, never half of one, and goes on from there. The same with a disk that is full.

## Pages and processes that mean harm

`breener-suite hostile`, below, tries to end the window or to hold it. Two tests try to get what they should not have. Each has a second, small description of the rules of
[design.md](design.md), written apart from the code, and stops at the first thing that one of the two would not allow.

- **A page's process that lies** (`crates/app/src/browser/tests.rs`). It says every message there is, in wrong order, twice, for another tab, after its end, with the addresses of other sites, and now
  and then with a broken byte, while somebody types, clicks, fills in passwords, sends forms, saves files, opens private tabs, clears, and goes back. The test looks at all that the network and the other pages hear, and at every file afterward. 100,000
  sequences kept to the rules: 695,000 pages, 311,000 requests for parts of pages, 36,000 passwords filled in, 65,000 files saved, and 9,500 rounds of private tabs.
  A run of `cargo test` has 5,000, and `BREENER_SEQUENCES` and `BREENER_SEED` ask for others.
- **Servers that lead on** (`crates/net/src/tests.rs`): redirects of five kinds between three origins on two sites, logins by Basic and Digest, circles, answers that lie about their type, and some
  that never end. What each server heard, with its cookies, logins, `Origin`, and `Referer`, and what came back to the page are checked. 20,000 chains kept to the rules, and `cargo test` has 1,500 (`BREENER_CHAINS`).

To see that the tests would notice, 23 rules were taken out of the code, one at a time. The two found 22, and a test of its own finds the last, a form that would be sent again without a question.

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
used too: the window's own part was less than 20 ms. Ten conversations of the first 1,000 stayed slow under load for a while. With forms, logins, and the repairs of
their rules, all 1,000 were run again beside those of the version without forms, in turns and with a load between 30 and 47, and none of them was slow in the end.

## Twenty pages

Each was saved with what it loads in one visit, and is read from there, so these are times without a network. The width is 1,280 pixels. *First* is the first
text on the screen and *whole* the end of the last change, both from the moment when the address was asked for. *Memory* is that of the page's process.
*Frames* are the middle one and that for 99 of 100, while the page scrolls from top to bottom, with what the window hears of the page before each. Each figure is the middle one of three.

macOS ran in a virtual machine on a Mac (Apple silicon) that was busy with other work: the load was between 35 and 46 while these times were taken. The
slowest of the three took 1.3 times as long as the fastest for the page in the middle, and 4.5 times for the smallest page, so a quiet machine gives less. Breenix ran
in its own virtual machine on the same Mac afterward, with a load between 48 and 71, and its slowest took 1.1 times as long in the middle, and 1.5 times at most. The two columns are
therefore no comparison of the systems.

| Page | Nodes | First / whole, macOS, ms | First / whole, Breenix, ms | Memory, macOS, MB | Memory, Breenix, MB | Frames, macOS, ms | Frames, Breenix, ms |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikipedia, Roman Empire | 44,470 | 562 / 1553 | 240 / 870 | 164 | 107 | 2.8 / 89.6 | 8.9 / 22.1 |
| Wikipedia, countries by GDP | 10,018 | 340 / 770 | 79 / 307 | 113 | 40 | 2.5 / 33.5 | 7.8 / 22.4 |
| Wikipedia, Fourier transform | 43,164 | 381 / 1028 | 167 / 562 | 147 | 89 | 2.6 / 30.7 | 9.6 / 20.6 |
| Wikipedia, Cairo, in Arabic | 25,240 | 429 / 1355 | 246 / 898 | 160 | 94 | 2.9 / 31.5 | 10.8 / 32.8 |
| Wikipedia, Tokyo, in Japanese | 6,879 | 157 / 387 | 74 / 293 | 82 | 34 | 2.6 / 21.3 | 5.4 / 28.7 |
| Wikipedia, Mosaic | 9,207 | 172 / 474 | 90 / 339 | 91 | 42 | 1.6 / 23.0 | 8.6 / 21.7 |
| Wikipedia, Aurochs | 11,705 | 175 / 571 | 85 / 289 | 94 | 43 | 2.5 / 49.9 | 10.9 / 22.7 |
| Wikipedia, periodic table, in German | 26,447 | 327 / 911 | 138 / 509 | 128 | 69 | 2.5 / 42.1 | 9.4 / 30.8 |
| Wikipedia, Jerusalem, in Hebrew | 23,344 | 354 / 1168 | 192 / 704 | 154 | 89 | 2.6 / 30.2 | 8.6 / 28.7 |
| Wikipedia, periodic table | 36,700 | 346 / 1068 | 204 / 711 | 155 | 94 | 2.5 / 43.6 | 10.1 / 29.2 |
| MDN, flex | 9,134 | 136 / 190 | 48 / 263 | 27 | 25 | 1.9 / 52.5 | 5.5 / 12.8 |
| HTML standard, parsing | 35,015 | 276 / 913 | 156 / 560 | 123 | 105 | 1.9 / 36.2 | 8.8 / 15.7 |
| An article of NPR | 1,980 | 167 / 254 | 61 / 281 | 40 | 35 | 1.3 / 42.6 | 6.9 / 38.8 |
| A blog post | 850 | 73 / 245 | 37 / 105 | 24 | 16 | 3.0 / 57.4 | 8.7 / 53.4 |
| The first page of the web | 122 | 82 / 82 | 9 / 9 | 12 | 6 | does not scroll | does not scroll |
| A page without any style | 108 | 51 / 51 | 11 / 11 | 14 | 7 | 6.3 / 82.6 | 10.4 / 150.6 |
| RFC 9110 | 38,353 | 280 / 887 | 164 / 582 | 114 | 93 | 2.5 / 115.5 | 9.9 / 15.7 |
| Pride and Prejudice | 12,121 | 277 / 1141 | 205 / 895 | 236 | 197 | 4.1 / 98.5 | 9.2 / 40.9 |
| Hacker News | 1,189 | 87 / 156 | 27 / 163 | 19 | 13 | 5.4 / 37.7 | 10.0 / 41.3 |
| Debian, about | 705 | 223 / 418 | 41 / 89 | 64 | 13 | 3.1 / 368.4 | 7.8 / 101.4 |

An idle window takes no time of the processor on either system (0 ticks over ten seconds on Breenix, and 0.0 percent on macOS).

`breener --save FOLDER ADDRESS` saves a page in this way, and `breener --saved FOLDER --measure ADDRESS` says the figures again.
