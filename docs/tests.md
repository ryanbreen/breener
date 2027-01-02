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
| CSS 2 (`css/CSS2`) | 5,493 | 395 | 425 |
| Cascade (`css/css-cascade`) | 26 | 8 | 18 |
| Flexible boxes (`css/css-flexbox`) | 788 | 170 | 76 |
| Grid (`css/css-grid`) | 787 | 945 | 160 |
| Tables (`css/css-tables`) | 115 | 38 | 48 |
| Text (`css/css-text`) | 1,086 | 384 | 116 |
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

## Beside Safari and Chrome

[compare.md](compare.md) says how this is measured. Breener 21b4aa3f18, Safari 27.3.1, and Chrome 159.0.8154.113 on macOS 27.3.1 in a virtual machine, with
scripts off in all three, and the same files for each.

**How pages look.** 81 of 88 pages are done, which means that Breener is no farther from the nearer of the two others than they are from each other. On average it is 1.93 percent
off, and they are 6.08 percent from each other. Before the work on it, 20 of the 76 pages of that time were done, at 11.98 percent, by an earlier form of
the measure. Those that are not done:

- `line-heights` and `text-look`: lines with `sub` and `sup`, which are as high here as the HTML standard says, and a little lower in both others.
- `languages`: letters of Hindi that join, and the widths of some Japanese signs.
- `layers`, `shadows`, `sticky`, and `borders`: groups with one opacity, shapes that cut, and edges of shadows and dots, each at most 1.1 percent.
- `x-wiktion`, an article of Wiktionary, by 0.03 percent: the names of languages in their own writing.

**How long they take, and what they need.** The middle one of seven rounds, with the middle half of them in brackets. All three took turns. The Mac was busy with
other work. Graphics are virtual there too, so these figures compare the three, and say little about a real Mac. Scrolling above all is for another look.

| | Breener | Safari | Chrome |
| --- | --- | --- | --- |
| Start, nothing in memory, to the first text, ms | 8,405 (5,962–11,373) | 19,981 (11,057–23,013) | 14,381 (10,036–19,658) |
| Start again, to the first text, ms | 1,826 (791–2,069) | 4,560 (3,891–7,810) | 4,425 (3,288–7,892) |
| Wikipedia, Roman Empire: first text, ms | 1,366 (1,191–5,236) | 960 (914–2,196) | 296 (260–788) |
| Wikipedia, Roman Empire: largest part, ms | 1,366 (1,191–5,236) | 1,016 (970–2,280) | 384 (332–788) |
| Wikipedia, Roman Empire: whole page, ms | 2,609 (2,406–6,568) | 4,092 (4,050–5,348) | 676 (511–1,397) |
| Wikipedia, Roman Empire again: first text, ms | 563 (479–1,579) | 366 (356–926) | 316 (206–534) |
| Wikipedia, Roman Empire again: whole page, ms | 1,668 (1,503–3,062) | 3,511 (3,503–4,092) | 635 (473–780) |
| MDN, flex: first text, ms | 126 (81–232) | 133 (96–174) | 256 (190–570) |
| MDN, flex: largest part, ms | 216 (210–437) | 133 (96–174) | 256 (190–570) |
| MDN, flex: whole page, ms | 240 (214–598) | 127 (100–231) | 141 (85–442) |
| MDN, flex again: first text, ms | 104 (74–264) | 53 (52–82) | 104 (98–130) |
| MDN, flex again: whole page, ms | 279 (185–850) | 49 (42–100) | 61 (52–68) |
| A news page: first text, ms | 115 (97–306) | 114 (80–354) | 164 (154–230) |
| A news page: largest part, ms | 266 (194–572) | 464 (276–624) | 164 (154–230) |
| A news page: whole page, ms | 266 (194–572) | 469 (284–676) | 73 (57–167) |
| A news page again: first text, ms | 96 (69–120) | 53 (47–133) | 204 (76–694) |
| A news page again: whole page, ms | 174 (161–352) | 381 (160–428) | 102 (34–675) |
| Hacker News: first text, ms | 128 (58–156) | 22 (19–22) | 124 (102–240) |
| Hacker News: largest part, ms | 128 (58–156) | 22 (19–22) | 124 (102–240) |
| Hacker News: whole page, ms | 139 (75–222) | 29 (28–29) | 23 (16–31) |
| Hacker News again: first text, ms | 31 (26–99) | 15 (14–15) | 96 (58–192) |
| Hacker News again: whole page, ms | 65 (57–262) | 11 (11–14) | 32 (12–54) |
| Scrolling, middle frame, ms | 20 (17–38) | 17 (17–18) | 17 (17–17) |
| Scrolling, late frames, percent | 42 (32–73) | 9.3 (6.3–34) | 10 (1.7–13) |
| Processor time for these four pages, ms | 1,290 (1,185–3,970) | 3,430 (3,085–6,470) | 2,190 (2,075–3,380) |
| Processor while nothing happens, percent | 0.0 (0.0–0.2) | 4.6 (3.8–28) | 11 (4.8–19) |
| Memory with the long page, MB | 616 (615–617) | 238 (228–260) | 671 (661–675) |
| Memory with ten pages in tabs, MB | 947 (918–950) | 531 (523–534) | 717 (692–723) |
| The application, MB | 9.7 | a part of macOS | 2,269 |

*First text* of Safari and Chrome is their First Contentful Paint. The largest part and the whole page can come before it in Chrome, as the end of loading does not wait for a frame.

## Twenty pages

Each was saved with what it loads in one visit, and is read from there, so these are times without a network. The width is 1,280 pixels. *First* is the first
text on the screen and *whole* the end of the last change, both from the moment when the address was asked for. *Memory* is that of the page's process.
*Frames* are the middle one and that for 99 of 100, while the page scrolls from top to bottom. Each figure is the middle one of three.

macOS ran in a virtual machine on a Mac (Apple silicon) that was busy with other work: the load was between 45 and 104 while these times were taken. The
same page took up to thirteen times as long in one of the three as in another, so these say what a very busy machine gives, and little about a quiet one. Breenix ran
in its own virtual machine on the same Mac in turn with it, with a load between 44 and 58, and its three were close to each other. The two columns are
therefore no comparison of the systems.

| Page | Nodes | First / whole, macOS, ms | First / whole, Breenix, ms | Memory, macOS, MB | Memory, Breenix, MB | Frames, macOS, ms | Frames, Breenix, ms |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikipedia, Roman Empire | 44,470 | 1513 / 3246 | 351 / 1208 | 164 | 106 | 7.5 / 230.2 | 10.0 / 17.7 |
| Wikipedia, countries by GDP | 10,018 | 1280 / 2450 | 92 / 395 | 112 | 41 | 6.7 / 135.1 | 9.1 / 22.6 |
| Wikipedia, Fourier transform | 43,164 | 1401 / 2458 | 186 / 651 | 146 | 89 | 4.2 / 126.0 | 10.8 / 22.1 |
| Wikipedia, Cairo, in Arabic | 25,240 | 1743 / 3712 | 236 / 906 | 157 | 94 | 9.2 / 281.5 | 10.7 / 32.3 |
| Wikipedia, Tokyo, in Japanese | 6,879 | 942 / 1932 | 79 / 336 | 82 | 34 | 3.9 / 38.4 | 5.5 / 14.6 |
| Wikipedia, Mosaic | 9,207 | 301 / 786 | 96 / 410 | 92 | 42 | 3.6 / 34.5 | 8.9 / 15.8 |
| Wikipedia, Aurochs | 11,705 | 247 / 627 | 96 / 363 | 94 | 42 | 3.7 / 57.4 | 12.3 / 22.6 |
| Wikipedia, periodic table, in German | 26,447 | 462 / 1258 | 145 / 559 | 127 | 69 | 5.5 / 162.9 | 9.8 / 16.5 |
| Wikipedia, Jerusalem, in Hebrew | 23,344 | 3112 / 5103 | 202 / 777 | 155 | 89 | 7.0 / 87.8 | 9.4 / 26.0 |
| Wikipedia, periodic table | 36,700 | 1229 / 2877 | 207 / 742 | 152 | 93 | 6.6 / 138.3 | 10.5 / 21.7 |
| MDN, flex | 9,134 | 361 / 701 | 62 / 309 | 27 | 25 | 2.1 / 58.8 | 6.3 / 15.2 |
| HTML standard, parsing | 35,015 | 1575 / 3026 | 175 / 623 | 122 | 106 | 2.9 / 46.5 | 9.8 / 18.8 |
| An article of NPR | 1,980 | 355 / 653 | 65 / 306 | 40 | 34 | 1.7 / 44.8 | 7.3 / 29.5 |
| A blog post | 850 | 241 / 587 | 36 / 103 | 23 | 16 | 2.2 / 25.5 | 9.2 / 17.4 |
| The first page of the web | 122 | 133 / 133 | 9 / 9 | 12 | 6 | does not scroll | does not scroll |
| A page without any style | 108 | 238 / 238 | 11 / 11 | 14 | 7 | 6.1 / 224.0 | 11.6 / 275.8 |
| RFC 9110 | 38,353 | 1081 / 2522 | 178 / 633 | 114 | 93 | 3.3 / 78.8 | 10.6 / 16.1 |
| Pride and Prejudice | 12,121 | 433 / 3894 | 225 / 1117 | 236 | 196 | 8.2 / 155.1 | 9.4 / 20.0 |
| Hacker News | 1,189 | 225 / 492 | 29 / 162 | 19 | 13 | 4.9 / 267.1 | 12.4 / 99.6 |
| Debian, about | 705 | 238 / 498 | 41 / 70 | 63 | 13 | 3.2 / 109.1 | 8.8 / 125.9 |

An idle window takes no time of the processor on either system (0 ticks over ten seconds on Breenix, and 0.0 percent on macOS).

`breener --save FOLDER ADDRESS` saves a page in this way, and `breener --saved FOLDER --measure ADDRESS` says the figures again.
