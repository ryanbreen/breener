# Breener beside Safari and Chrome

One command shows the same pages in Breener, Safari, and Chrome on macOS, and says how far apart they are: how they look, how long they take, and how
much they need. These are the only three, and macOS is the only system.

## Use

    scripts/compare.py --saved DIR            # all pages, the times, and the memory
    scripts/compare.py --saved DIR PAGE...    # only how these pages look, in some seconds
    scripts/compare.py --set-up               # after the virtual machine was put back to its clean state

- It builds Breener as a stripped release, brings it into a virtual machine with macOS, runs there, and puts `report.html` in `target/compare`, or where
  `--out` says. Nothing opens on the Mac that it is called from. `--machine` names the command that leads the machine, and what that has to do is at the
  top of the script.
- `--saved` has a folder for each page, as `breener --save FOLDER ADDRESS` makes it. These pages are of others and not in this repository. Our own small
  ones are in `crates/compare/pages`, and each shows one thing.
- `--keep` puts the figures in `docs/compare`, a file for each run with its commit. The next report lays itself beside the last of them.
- `--here` runs it on the Mac itself. It opens windows there for about half an hour, needs Safari closed, and leaves the starts of the programs out. It
  takes Chrome with an empty profile, and Safari in a session of its driver, so neither sees what belongs to anybody. Safari wants `safaridriver --enable` once.
- `breener-compare --help` has the rest: which parts, how many rounds, how many windows of a page, and a server that answers late.

Only the application of Chrome is used, and never a profile. Scripts are off in all three, because Breener has none yet.

## Read

- **Done** means that a page in Breener is no farther from the nearer of the two others than they are from each other. That distance is the **yardstick**.
  Nobody has to come nearer than they do.
- **Off** is the mean of two shares: of the boxes and lines that are wrong by themselves, and of the points that differ. What was only moved by
  something above it is not wrong by itself.
- **The list** has the first wrong elements of all pages, grouped by what they have in common. What is at its top moves the most. A cause is listed only if
  Breener differs there from both others.
- **The pages** are below it, the worst first, each with the pictures of all three and with what differs.
- **The times** are medians with the middle half below them. All three take turns, so what else the computer does is there for each of them. In a
  virtual machine the graphics are virtual too: such times are good to compare the three, and do not say what a real Mac does.

`figures.json` has the same for a program, and `report.json` has every cause.

## What to know about the measure

- Safari and Chrome show colors as the screen has them, and Breener's pictures have them as they are in the page. The tool reads from a page with all
  colors what became of them in each, and puts Breener's through the same before it compares.
- A letter that is smoothed in another way is no difference. A point counts only when its color is clearly another one than all those beside it in the other
  picture.
- Lines of `sub` and `sup` are as high here as the rendering section of the HTML standard says, `line-height: normal`, and neither of the others does that.
  So `line-heights` and `text-look` of our own pages are not done, and stay so.
- The bars for scrolling, which the others lay over a page for a moment, can be in a picture, and a loop of a picture that moves can be at another place.

## Is the measure right?

`breener-compare --pair A,B` lays one page beside another in the same browser, each opened anew, and says what moved.

- The article of Wikipedia about the Roman Empire, with 33,138 boxes and lines, beside itself: nothing moved in any of the three. In one of three times
  a bar for scrolling was still in Safari's picture, 0.02 percent of its points.
- The same article with the upper margin of one paragraph 3 pixels larger: in each of the three about 28,600 boxes and lines moved, and the tool names
  one element, this paragraph, with 3 pixels.
- All 87 pages twice, with two states of Breener between which nothing changed but the place of empty boxes: 75 have the same figures to the last digit. Ten
  differ by at most 0.05 percent. In the other two Safari had some things at another place the second time, which moved their
  distance by 0.7 and 0.5 percent.
- A time has the middle half of its rounds beside it, and on a busy Mac that is wide. A difference that is smaller than it says nothing.
