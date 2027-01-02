# How Breener is built

Breener is one program that runs as several processes. This text says what each of them may do, how a page is stored, where the
parts that are still missing will go, and what is measured. What is real today and what is only planned is always said.

## Processes

| Process | What it does | What it can reach |
| --- | --- | --- |
| The window | Controls, tabs, history, scrolling, drawing, copied text, and font files | The screen, the keyboard, files that it opens itself |
| One for each page load | HTML, styles, layout, and pictures of one page | Its two pipes, and nothing else by what its code does |
| The network | HTTP, TLS, redirects, and the cache in memory and on disk | The network and the folder of the cache, and no address that `may` refuses |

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

That is what scripts will need. An object of bu-js for a node holds the name alone, and a table on the side leads from a node to its
object for as long as the script has one. The engine's collector can throw the object away without asking the document, and the
document can drop a subtree without asking the engine, except for subtrees outside of the page, which live as long as an object
for any node in them. There is no cycle across the border, so nothing leaks.

Next to the table stand lists with one entry for each place:

- **Styles.** Each element has an `Rc<Style>`. Elements with the same parent style, the same rules, and the same old attributes share
  one, so there are far fewer styles than nodes.
- **Boxes** (`breener-layout`). A second table, made from nodes and styles: blocks, runs of text with what stands in them, tables, and
  the boxes that CSS adds.
- **Fragments.** Where each box stands, as a tree with places that count from the parent. Lines and words are fragments as well.

**One change.** Today a change makes styles, boxes, and places anew for the whole page, which takes between 3 ms and
250 ms on the twenty pages of [tests.md](tests.md) on Breenix, and only what arrives from the network, or a part that is opened, causes one. The next step has three marks on each node: *style* (its own or one below), *boxes* (its
children must be made again), and *places*. A changed class marks the elements that a rule with that class can reach, which the
cascade already knows from its index by class, name, and tag. Layout asks each box with the same room again and gets the old
fragment back; flex and grid boxes already work with such a memory (`Layout::again`), whose copies share their fragments, and blocks will. Fragments count from their
parent, so what only moves costs one addition and not a walk. The list for the window is then cut in pieces, one for each box that
scrolls or stays, and only changed ones travel.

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

## Where the next parts go

- **Scripts** run in the page's process, in bu-js, against the table of nodes. Between two scripts the page looks at the marks and lays
  out at most once. The compiler to machine code needs memory that can be written and then run. Where that is allowed, it is a process
  of its own that hands finished code to the page as read-only memory, so that a page never has the right itself.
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
