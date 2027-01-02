# Breener

A web browser written in Rust, for macOS and [Breenix](https://github.com/ryanbreen/breenix) first, then Linux and FreeBSD. It draws with
[BreenGL](https://github.com/ryanbreen/breengel), and its network, encryption, and compression come from
[Wonderland](https://github.com/ryanbreen/wonderland)'s libraries. Everything else is written here, from the texts of the standards, and no
crate of anybody else is used.

Articles, documentation, standards, blogs, and old pages can be read, with tabs, history, bookmarks, search on the page, zoom, and dark pages.
Forms can be filled in and sent, one can log in and stay so, files can be saved, and a private tab keeps nothing. Scripts do not run yet, so
a site that needs them for its forms does not work, and there is no video.

- [How it is built](docs/design.md), and what is only planned
- [The tests, and how many pass](docs/tests.md)
- [What comes from elsewhere](docs/origin.md)

## Building

Breener needs Rust (`rust-toolchain.toml` names the version) and Python 3. BreenGL and Wonderland are fetched in the states that `deps.toml`
names:

```
python3 scripts/deps.py
cargo run --release
```

`scripts/app.sh FOLDER` makes `Breener.app`, signed for the Mac it is made on. `cargo run --release -- --help` lists what the program can do without a
window: draw a page into a file, save one with all that it loads, and measure.

What Breener sends is what the page needs, and nothing else: no suggestions while you type, no reports, and no start page from the network.
A certificate that is not right ends in a page that says why, with no way around it. No cookie of a third party is kept or sent. Passwords are
kept in the keychain of macOS if you say so, and nowhere else.

Licensed under the MIT License or the Apache License, Version 2.0, at your option.
