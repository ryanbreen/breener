# How Breener is built

Breener is one program that runs as several processes. This text says what each of them may do, how a page is stored, where the
parts that are still missing will go, and what is measured. What is real today and what is only planned is always said.

## Processes

| Process | What it does | What it can reach |
| --- | --- | --- |
| The window | Controls, tabs, history, bookmarks, questions, scrolling, drawing, copied text, and font files | The screen, the keyboard, its own folder, the system's keychain, and files that somebody chose to send |
| One for each page load | HTML, styles, layout, forms, and pictures of one page | Its two pipes, and nothing else by what its code does |
| The network | HTTP, TLS, redirects, cookies, logins, what sites store, downloads, and the cache in memory and on disk | The network, the folders of the cache and of cookies, and that of downloads, and no address that `may` refuses |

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

**No page hears from another site more than it asked for** (`is_own` in `crates/net/src/lib.rs`, and `judge.rs`). What a page has in it from another site is asked
for without cookies, without a login, and without a question for one. The answer reaches the page's process only if it is what was asked for, a picture, a font, or a sheet, by its type and its
first bytes. This is the Fetch standard's blocking of opaque answers, and a page of text never passes. Each redirect is judged anew, and once the way
to such a part led through another site, it counts as another's from there on. What a form sends names in `Origin` the page that it comes from, never the server that gets it, and `null`
once another site led on. `SameSite` is decided by the same page.

**What a page says of itself counts for nothing.** Whether somebody touched it, which files somebody chose, whether a password was filled in, and which
load a message belongs to is what the window knows by itself. A page that the window ended is not heard any more.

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
- **What scripts need of forms and storage** is there without the glue: the value and the checks of a control (`value`, `set_value`, and `checks`
  in `breener-form`), cookies as a script may see them (`Jar` with `script` in its question), and the areas of `localStorage` and
  `sessionStorage` (`breener-store::web`). Messages for the last two are missing, because nobody would send them yet.
- **Canvas** is a list of commands that the page sends, drawn by the window's side with BreenGL.
- **Sound and video** get a process for each site that plays. It decodes, and gives pictures and sound to the window. Protected video is a
  module of somebody else with a license, and would be alone in one more process with nothing but pipes.
- **Accessibility.** The list for the window already has the text of each line as it is read, and its links. A tree with roles and names from
  the same walk goes along with it, and the window answers VoiceOver from that, so a page that hangs can still be read.
- **Frames** in a page are pages: another process, a list of its own, and a hole in the list around it.

## Forms

A control is an element of the document, and what somebody wrote or chose stands in its `State` there. `breener-form` has all that the standard
says of controls, as functions of the document, and knows no screen: what kind a control is, which form it belongs to, its value and whether it
is right, what a key does to its text, and what a form sends. So there is one place for each answer, and it can be tried without a page. `breener-page`
has hands and eyes: who has the focus, where a click falls, where the caret stands, the lists and calendars that open, and the drawing of controls
that a page did not style.

- **The window sends keys,** the input method's text, and what was pasted. The page says where the caret stands, so that the window can put the
  input method's list there. The keys for steps by word and line are those of each system.
- **Lists, calendars, and the color field** are drawn by the page inside its own view, so they can never cover the bar.
- **A form goes through the window.** The page says where to, how, and with what, and the window checks it like a link. Files are
  chosen in the window, and the page gets their names and a number. Their bytes go from the disk to the network, and no page's process has them before.
- **A pattern has 50 ms.** `pattern` is an expression of JavaScript and runs on Wonderland's `bu-js`, in the page's process. One that takes longer
  counts as met, as the server looks again anyway.
- **Going back gives back what was written.** The page says what somebody wrote, at most 2 MB, and the window keeps it with the place in the history, at most
  16 MB for a tab. Only the same origin gets it again. Passwords, numbers of cards, and fields with `autocomplete="off"` are never said, and the
  disk never has any of it. An answer to a form is asked for again only after a question.

## Cookies

They follow RFC 6265bis, in `breener-store::cookies`, and only the network's process has them. Neither a page nor the window ever
sees one. Endings that many owners share are known from the [Public Suffix List](origin.md).

**No cookie of a third party is kept or sent,** and there is no switch for it. A request is a third party's when its address is not of the
site whose page asks. The standard leaves this to the browser (section 7.1). The reason is that such a cookie tells one
company what somebody reads on the sites of many others, while most logins through another site work by visiting it, and then it is no third
party. What is lost: widgets that know you, such as comments in a frame, and a few logins that run wholly in a frame. Breener has no frames yet.

`SameSite` is `Lax` when a cookie does not say. The two minutes in which other browsers send such a cookie with a form from another
site are not there. A cookie with the prefixes `__Secure-` and `__Host-` must keep what they promise. One site has at most 180 cookies and
all have 3,000. The ones that go first are expired, then those of the site with too many, and then those not used for longest. None lives longer than 400 days.

## What stays on the disk

`breener-store` has one way for all of it. A file is a list of changes, each with its length and a sum, and a value in memory is what they come to.
Something new is added at the end, and when the file has grown to three times its size, it is written anew beside itself and takes its own place in
one step. A crash at any moment leaves all changes up to some point. When the disk is full, the value in memory goes on and the next change
tries to write all of it. Only the owner can read the files and their folder. A second Breener reads
them and keeps what is new in memory, as only the first one writes.

| File | Whose | Its limit |
| --- | --- | --- |
| `cookies` | The network | 3,000 cookies, and 180 for one site |
| `servers`, for HSTS and HTTP/3 | The network | Ends by itself, as each server says |
| `web`, for `localStorage` by origin | The network | 5 MB for one origin and 256 MB for all |
| `history`, with typed addresses | The window | 20,000 places |
| `bookmarks` | The window | 10,000 bookmarks |
| `tabs`, for the next start | The window | The tabs that are open |

"Clear Browsing Data" has a switch for each kind, and removes the last hour, the last day, the last week, or all. The list of servers goes with the history, as it
says where somebody was, and so does the way back in the open tabs. A file is then written anew and takes the place of the old one, so that nothing stays in it. "Cleared" is said only when that is done for every file. What could not be written, as with a full
disk or beside a second Breener that has the folder, is named instead. After a crash in the middle each list is either the old one or the new one.

**A private tab**
has its own cookies, cache, and logins in memory, shared with the other private tabs, which are gone with the last of them. It leaves nothing in the
history. What servers say there about HTTPS (HSTS) is kept in a list of its own, so other tabs never notice where a private one was, while the private one keeps to the other
list too. When the last private tab closes, its downloads that still run stop, their parts are removed, and the list of downloads forgets
them all. Files that were saved as a whole stay.

## Logins and passwords

- **HTTP's own logins** are asked for by a dialog that names the server. Digest goes before Basic. Basic over a connection that others can read
  needs one more question, with "Do Not Send" as the one that Return chooses, before a name or a password is asked for. What counts is the scheme that the request really
uses. A password that somebody gave for Digest never goes out by Basic because the server changed its mind: the questions come again. Logins are forgotten when Breener ends.
- **Passwords of forms** are kept in the keychain of macOS, as internet passwords whose security domain is `Breener`. `breener-keychain` is the only
  crate here with unsafe code, and offers texts alone. Breener asks after the login worked, as far as a page without an
  error and without a password field says that. There is no file of ours with a password, and where a system has no keychain that Breener can use, which is so on
  Breenix, it does not offer to keep any.
- **A page gets one only after a hand agreed to it.** The question comes when somebody who already touched the page goes into a field for a password, and
  with "Fill In Password" in the menu of a field. It offers only what was kept for the same origin. Until then the page does not know that there is one.
- **Only a field that somebody can see gets one,** of the size of a field, with nothing above it, and only in a form that sends to the page's own origin. The question names that origin. The
  page looks at the field and the form once more when the answer comes, and the window holds the page to it, whatever the page says: from then on
  what it sends goes nowhere else, also not by a redirect, and it gets nothing more of other sites.
- **An address with a password in it** comes from a form that is sent by GET. What was written is then left out of the address in every file: history, tabs, bookmarks, cache, and downloads.
- macOS asks before another program than the one that made an item can read it. `scripts/app.sh` signs for the Mac it runs on, so a newly built Breener
  is another program to it, and the system asks once for each password.

## Questions, and who is asking

A question of Breener's hangs over the lower edge of its bar. A page has no way to draw on the bar, and everything below is dark while it is there. So
what lies wholly inside of the page is the page's. A question takes no answer in its first 0.4 seconds, so a key that was meant for
the page does not answer it. One function writes the name of a site for all of them (`shown_origin` in `breener-url`): the registered domain always stands there as a whole, and only what is before it
is cut.

Breener asks before the form of a page over HTTPS goes to an address without it, also when a redirect leads there, before a form is sent twice,
before a login goes where others can read it, before it keeps a password, and before it clears what it kept. A server that says so (HSTS, RFC 6797) is asked
over TLS alone, and then there is no question. `Referer` follows the page's policy, and without one says no more than the
origin to others. Frames will need `frame-ancestors` before the first of them is shown.

## Downloads

What a page's process cannot show, or what a server says is to be saved, goes from the network to the folder of downloads, and no page sees
it. The name comes from a stranger: folders, signs that hide something, and names that are longer than the disk takes are changed, and a file that is
there never loses its place. Until all of it is there the name ends in `.part`. One that was stopped goes on from
where it is, if the server still has the same file (`If-Range`). On macOS the file gets the mark of the quarantine, so the system asks before
it opens a program. The network's process knows the place of each file, and the window its name and how far it is.

- **A page starts one download without a click.** Each further one needs a click or a key of its own.
- **A part of the disk stays free:** a twentieth of it, at least 200 MB and at most 2 GB. The system, other programs, and Breener's own files need room to go on, and a server can send without an
  end. A download that comes to this stops with a message, and can go on when there is room.
- **A file that could not get the mark** says so in the list and when it is done, and Breener does not offer to show it.

## What is measured

`breener --measure ADDRESS` opens no window and says:

- when the first text was there, and when the whole page was, from the moment when the address was asked for;
- how long HTML, styles, boxes with places, and the list took;
- how much memory the page's process and the window's have;
- how long the slowest and the middle one of a few hundred frames took while the page scrolled from top to bottom;
- how many nodes, boxes, and things to draw there are.

An idle window takes no time at all: it waits for a key, the pointer, or a pipe, and has no clock. The figures of twenty saved pages are
in [tests.md](tests.md), next to the tests of others that Breener runs.
