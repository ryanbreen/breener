# How Breener is built

Breener is one program that runs as several processes. This text says what each of them may do, how a page is stored, where the
parts that are still missing will go, how scripts run, and what is measured. What is real today and what is only planned is always said.

## Processes

| Process | What it does | What it can reach |
| --- | --- | --- |
| The window | Controls, tabs, history, scrolling, drawing, copied text, and font files | The screen, the keyboard, files that it opens itself |
| One for each page load | HTML, styles, layout, scripts, and pictures of one page | Its two pipes, and nothing else by what its code does |
| The network | HTTP, TLS, redirects, who may read what, and the cache in memory and on disk | The network and the folder of the cache, and no address that `may` refuses |

All three are the same file, started again with `--page` or `--net`, with an empty environment and two pipes. A page starts in a
process that was made ready before, so a new page does not wait for one. Going to another page always means another process, so
two sites never share memory.

**Messages** are made by one macro in `breener-wire` from plain Rust types. Each has its length in front, at most 256 MiB, and is
read on arrival like something from a stranger: a length that does not fit, a number that means nothing, or text that is not
UTF-8 ends the conversation, and with it the page. Each message of a page belongs to a load, so one that comes late is dropped.
A page asks the window for an address, and the window asks the network. Its first request must be its own address.

**What a page does to the rest.** The page sends a list of things to draw, in the order in which they are seen, and the window draws
from that list by itself for every frame. So a page that computes for ten seconds, or for ever, still scrolls, and its tab can be
closed. One that ends leaves a card in its tab that says so, with a button to load it again. Other tabs notice nothing. Every
process has a thread for what it is told and one for what it says, so the window never waits for a pipe.

## What no page can do

A page's process can send anything, and a server can too. These rules hold for all that they send, and each has one place in the code.
New kinds of messages, of things to draw, and of requests have to go through the same places.

**No page makes the window or the network work or remember as much as it likes.**

- *One account for each page* (`account.rs`) has all that the window keeps for it: messages that nobody heard yet, its list, its pictures,
  its fonts, and answers on their way to it. It holds 768 MB. A page that wants more ends, with a card that says why. A message is counted
  by its length before any of it is read, and whoever reads pipes waits when 64 messages wait to be heard, so a page that never
  stops talking is held back by its own pipe. The window listens for 12 ms at most before it looks at keys and the pointer again.
- *Each frame has 60 million steps* (`STEPS` in `draw.rs`). Whatever in a frame grows with what a page sent pays from them before it is
  done: walking the list, comparing places, letters, corners, and pixels of large areas. When they are used up, the rest of the page is left
  out of the frame. None of the twenty pages uses a tenth.
- *Shapes are made beside the window.* Shadows, round corners, gradients that are larger than a small button, and letters above 300 pixels are made by threads, two at
  once for all pages, and stand in the next frame. What is ready stays within 160 MB. Pictures on the graphics device stay within 240 MB,
  letters within 320 MB, and the system's fonts within 256 MB, for all tabs together, and less on Breenix.
- *One kind of number for places on the screen* (`px.rs`). Its sums stop at a thousand million and cannot run over, and a place
  from a page becomes one before anything is done with it.
- *Answers have an end.* One is at most 128 MB, packed or not, and all for one page 512 MB. The pictures of a page take 192 MB together
  when they are decoded, and its list 96 MB.

**No page holds the network.** A tab has at most 48 workers and all tabs 64 together, but each tab always gets six, whatever others do. A
connection has 20 seconds to come about, an answer 45 for its header, and each further KiB 30, so a server that sends a byte now and then is given
up. The time in which the page itself does not read is not counted, and no more than 2 MB of an answer are on their way to it. A connection
that carries many answers never waits for one of them. When a page goes away, each wait for it ends within 50 ms.

**The window names the page that is on the screen.** The address line, the title, and the tab belong to the page that is seen,
and change in the same moment as it does (`arrive` in `browser.rs`). Where a followed link leads is said as a notice until then. An address that somebody typed stays
in the line, because the page before is covered at once. A page that cannot be started leaves a card with its own address, never the page before
under a new name. When an address is too long for the line, the end of its host is what stays: first the registered domain, by the [Public
Suffix List](origin.md), then the names before it. A page's process asks for the page itself once. The window refuses each further
question of that kind, as its answer could lead elsewhere and would give the old process the address and the rights of another site.

**Who may ask for what is one function** (`may` in `reach.rs`), for links, redirects, sheets, pictures, and fonts alike. Somebody at the keyboard goes anywhere. A
page from the network never leads to a file. It also reaches nothing that is nearer to this computer than its own server: one from the
internet no address of the house, and one from the house nothing on this computer. The network asks `may` for each connection, when the name has been looked
up, so that a name which changes its address in between gains nothing. What one kind of page put into the cache is asked about in the same way.

**`scripts/deps.py` removes only what it made:** links, in a folder that has its mark.

`breener-suite hostile` tries all of this; see [tests.md](tests.md). One thing is left: a page's own process is not held to its memory by the system, as
nothing that Breener can call safely does that yet. It is a process of its own, and the limits above are those of an honest one.

**What is only a border in the code so far.** The operating system would still let a page's process open a file, because nobody takes
that right away. It needs a call of the system for which Breener has no safe function yet (`sandbox_init` or its like on macOS,
and the one that Breenix gets), so it belongs in BreenGL's system crate. Until then the border is that `breener-page` and all
crates under it use neither files nor sockets. Drawing is in the window's process, and the texts of the list are checked there.

## The document

A document is a table of nodes (`breener-dom`). A node's name is its place in the table and how often that place has been used,
so a name that somebody still holds after the node went away finds nothing, and never another node. Parents, siblings, and
first and last children are places too. Nothing in the table points at memory, and nothing counts references.

An object of bu-js for a node holds that name alone, and a table on the side leads from a node to its object for as long as a script has
one. The engine's collector throws an object away without asking the document, and then the page hears of it. A node outside of the page
lives as long as a script holds any node of its tree: the collector asks which objects live because others do, and gets the answer from the
document. There is no cycle across the border, so nothing leaks.

Next to the table stand lists with one entry for each place:

- **Styles.** Each element has an `Rc<Style>`. Elements with the same parent style, the same rules, and the same old attributes share
  one, so there are far fewer styles than nodes.
- **Boxes** (`breener-layout`). A second table, made from nodes and styles: blocks, runs of text with what stands in them, tables, and
  the boxes that CSS adds.
- **Fragments.** Where each box stands, as a tree with places that count from the parent. Lines and words are fragments as well.

**One change costs one change.** What happens to the document is written down as a list of changes. When somebody wants to know where things
stand, which is the window or a script that reads a size, `sight.rs` works off that list, once:

1. *Styles.* An index of the sheets says which classes, names, attributes, and states any rule asks for, and how far such a rule reaches: the
   element, its children, its siblings, or all below it. Only elements that one of them can reach get a new style, and one that comes out the same
   ends it there.
2. *Boxes.* An element whose boxes can be others is made again in its place in the table of boxes. Everything beside it stays.
3. *Places.* A box that nothing touched, asked for its size in the same room, gives back the fragment that it gave before. Fragments count
   from their parent, so what only moves costs one addition and no walk. In a block of very many children, the ones before and after the change are
   taken as a whole.
4. *The list.* `easel.rs` keeps the list of the last time, and for each box which part of it is its own. A part whose box stands where it stood goes into
   the new list without being drawn.
5. *For the window* goes only what differs: where the lists begin to be different, what is new there, and from where they are the same again. Pictures
   have numbers, so one that is there already is not sent again.

On a page of 44,000 nodes a changed class or text, with a size that is read after it, takes about 3 ms. The figures are in [tests.md](tests.md), and so is
how this is proven: a page that changes is compared after each step with one that is made anew from the same tree.

**Limits.** A tree is at most 512 deep, as in other browsers, and tags beyond that become siblings. Lengths are at most 33 million
pixels. A page thread has a stack of 256 MB, which depth 512 never fills. A page with 100,000 nodes is normal, and nothing may cost
more than a small multiple of their number.

## A page on its way to the screen

1. Bytes become text as they arrive (`breener-html`, after the Encoding Standard), text becomes tokens, and tokens a tree. The tree is
   there to look at while it grows.
2. The page shows itself as soon as its sheets are there, or after four seconds without them, and again while more of it comes, at most
   for a third of the time.
3. Sheets become lists of rules (`breener-css`). A value stays a list of tokens until an element asks for it, and one function both
   checks and reads it, so the two cannot differ.
4. Styles, boxes, and places follow. Text goes through line breaking (UAX 14), the order of two directions (UAX 9), and the joined
   forms of Arabic (`breener-text`). Widths come from the same font files that the window draws with.
5. `breener-page` walks over the fragments in the order of CSS 2.1, appendix E, and writes the list. Pictures are decoded in the size in
   which they are seen, when they are near the part that is seen, and dropped when they are far away.
6. The window draws the part of the list that is seen, with BreenGL. It keeps the pixels of the pictures, and only those that were drawn
   last are on the graphics device, as Breenix gives a program 256 things there.

## Scripts

`breener-script` gives the engine, bu-js of Wonderland, the document. A page without scripts has no engine.

**Interfaces come from the standards' own text.** The IDL blocks of the DOM, HTML, CSSOM, and the other standards are data in `crates/script/idl`, and
`scripts/idl.py` makes the glue from them (`glue.rs`): names, lengths, the order of prototypes, conversions after Web IDL, attributes that
reflect, and exceptions. What an operation does is a function in `api/` with the types of Rust. An operation that nobody wrote is not in the glue, so a
page that asks whether it is there gets the true answer. What is easier to say in JavaScript than in Rust is a library of our own in `prelude/`: `fetch`
and its classes, streams, URLs, the objects of CSS, and `Intl` as far as a date, a number, and a list need it. `--missing` writes down which
names a page asked for in vain, and the thirty pages of [tests.md](tests.md) said what came first.

**One thread has everything that a page sees:** the parser, the scripts, tasks, microtasks, timers, and frames, in the order of section 8.1.7 of the HTML
standard. Scripts stop the parser unless they are `async`, `defer`, or modules. Requests go on meanwhile. Observers of sizes and of what is
seen are asked after a layout, before the frame. A page in a tab that is not shown runs its timers once a second and draws nothing.

**Limits.** A task has 10 seconds, the objects of a page 1 GiB, and the tree a million nodes, whether they come from scripts or from the page's own text. Then the script ends with an error that it cannot catch, and the page
goes on without it. The window never waits for any of this, so a loop without an end leaves the page to be scrolled, and its tab to be closed.

**Workers** are engines of their own in the page's process, at most twelve. They take turns with the page on its thread for now, so one that computes for
long holds its page up, and never the window. Messages between them are copies.

**Shadow trees, custom elements, templates, dialogs, and popovers** are in the document and in the cascade. Style goes along the tree that is seen, where
children stand in their slots. Dialogs and popovers are in a layer above the page, in the order in which they were opened.

**Who may read what** is decided in the network's process (`rules.rs`), which the page cannot talk into anything:

- The window says for which page a request is, from the address that it has for that page, and the network derives the origin. What the page itself says
  about its origin is not asked for.
- A page reads answers of its own origin, and others if their server says so (CORS), after a question first where no form could have sent the request.
  What it may use and not read, a picture or a script of somebody else, it gets without its fields, and an answer that is plainly no script is not handed over as one.
- After a redirect the same is asked again, and what was at another origin once is not the page's own any more.
- Fields that are the browser's to say cannot be set. What a server hears of the page's address follows the page's Referrer Policy.
- The Content Security Policy of a page holds for connections here. For scripts it holds in the page, before one is asked for or run.
- A page from a file or from `data:` has an origin that is like no other one, not even itself.
- All of it goes through `may` in `reach.rs` as well, like every request.

Errors in a script of another origin tell the page only that there was one. `localStorage`, `sessionStorage`, and cookies last for one page, in memory: a
later round gives them a place.

A canvas is drawn in the page's process, with the code that fills the paths of SVG, and the window gets its pixels as it gets those of a picture. All canvases
of a page have 16 million pixels together. A canvas on which a picture from an address was drawn cannot be read again, even if the picture is the page's own:
where it came from in the end is not known there. There are no shadows and no filters on it yet.

**What scripts do not get yet:** a page in a frame is shown without its scripts being run, and there is no sound, video, WebGL,
WebAssembly, or service worker. Each is absent, so that pages can ask.

## Where the next parts go

- **Machine code for scripts** needs memory that can be written and then run. Where that is allowed, it is a process
  of its own that hands finished code to the page as read-only memory, so that a page never has the right itself.
- **Workers** get a thread each, as their engines share nothing with the page's already.
- **Forms** belong to the page, which has the text and the caret. The window sends keys and the input method's text. What is sent goes
  through the window, which asks before anything leaves over `http`. Passwords are the window's: the page gets one after a hand chose it.
- **Storage and cookies** live in the network's process, in files for each site, divided by the site in the address line, as the cache is
  today. A page sees only its own, by messages.
- **Canvas** is a list of commands that the page sends, drawn by the window's side with BreenGL.
- **Sound and video** get a process for each site that plays. It decodes, and gives pictures and sound to the window. Protected video is a
  module of somebody else with a license, and would be alone in one more process with nothing but pipes.
- **Accessibility.** The list for the window already has the text of each line as it is read, and its links. A tree with roles and names from
  the same walk goes along with it, and the window answers VoiceOver from that, so a page that hangs can still be read.
- **Frames** in a page are pages: another process, a list of its own, and a hole in the list around it.

## What is measured

`breener --measure ADDRESS` opens no window and says:

- when the first text was there, and when the whole page was, from the moment when the address was asked for;
- how long HTML, styles, boxes with places, and the list took;
- how much memory the page's process and the window's have;
- how long the slowest and the middle one of a few hundred frames took while the page scrolled from top to bottom;
- how many nodes, boxes, and things to draw there are.

An idle window takes no time at all: it waits for a key, the pointer, or a pipe, and has no clock. The figures of twenty saved pages are
in [tests.md](tests.md), next to the tests of others that Breener runs.
