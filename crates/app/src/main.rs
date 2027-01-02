//! Breener, a web browser.
//!
//! Without a word it opens its window. `breener ADDRESS` opens a page in it. `--picture FILE ADDRESS` and
//! `--measure ADDRESS` open none.
#![forbid(unsafe_code)]

use breener::browser::Options;
use breener::{child, picture, script, window};
use std::path::PathBuf;

const HELP: &str = "breener [ADDRESS...]
breener [--picture FILE] [--middle FILE] [--measure] ADDRESS

  --picture FILE   write the top of the page to a PNG file, and open no window
  --middle FILE    the same for its middle
  --measure        say how long it took, and what scrolling costs
  --size WxH       the size of the page that is seen, 1280x800 unless said
  --scale N        how many pixels of the screen one of the page has
  --scroll Y       how far down the picture is
  --dark           as if the system were dark
  --script FILE    do with the window what the file says, and open none
  --cache DIR      keep files from the network here
  --own DIR        keep cookies, history, bookmarks, and open tabs here
  --downloads DIR  save files here
  --save DIR       write down every file as it came from the network
  --saved DIR      take files from such a directory alone, or only what is there with --save DIR";

fn main() {
    let mut options = Options::default();
    let mut job = picture::Job { url: String::new(), top: None, middle: None, size: (1280, 800), scale: 1.0, dark: false, measure: false, scroll: None };
    let mut addresses = Vec::new();
    let mut net = false;
    let mut script = None;
    let mut all = std::env::args().skip(1);
    while let Some(a) = all.next() {
        let mut value = || all.next().unwrap_or_default();
        match a.as_str() {
            "--page" => return child::be_page(),
            "--net" => net = true,
            "--script" => script = Some(value()),
            "--cache" => options.cache = Some(PathBuf::from(value())),
            "--own" => options.own = Some(PathBuf::from(value())),
            "--downloads" => options.downloads = Some(PathBuf::from(value())),
            "--save" => options.save = Some(PathBuf::from(value())),
            "--saved" => options.saved = Some(PathBuf::from(value())),
            "--picture" => job.top = Some(PathBuf::from(value())),
            "--middle" => job.middle = Some(PathBuf::from(value())),
            "--measure" => job.measure = true,
            "--dark" => job.dark = true,
            "--scale" => job.scale = value().parse().unwrap_or(1.0),
            "--scroll" => job.scroll = value().parse().ok(),
            "--size" => {
                let text = value();
                if let Some((w, h)) = text.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))) {
                    job.size = (w, h);
                }
            }
            "--help" => return println!("{HELP}"),
            _ if a.starts_with("--") => {
                eprintln!("breener: there is no {a}\n{HELP}");
                std::process::exit(2);
            }
            _ => addresses.push(a),
        }
    }
    if net {
        let places = breener_net::Places { cache: options.cache, own: options.own, downloads: options.downloads, save: options.save, saved: options.saved };
        return breener_net::serve(std::io::stdin(), std::io::stdout(), places);
    }
    if job.top.is_some() || job.middle.is_some() || job.measure {
        job.url = addresses.pop().unwrap_or_default();
        if let Err(e) = picture::run(&job, options) {
            eprintln!("breener: {e}");
            std::process::exit(1);
        }
        return;
    }
    if options.cache.is_none() {
        options.cache = cache();
    }
    let done = match script {
        Some(path) => script::run(&path, options, &addresses),
        None => {
            // A script or a picture is nobody's visit, so only the window on a screen has these by itself.
            options.own = options.own.or_else(own);
            options.downloads = options.downloads.or_else(|| Some(home()?.join("Downloads")));
            window::run(options, &addresses)
        }
    };
    if let Err(e) = done {
        eprintln!("breener: {e}");
        std::process::exit(1);
    }
}

/// Where files from the network are kept for the next time.
fn cache() -> Option<PathBuf> {
    let home = home()?;
    Some(if cfg!(target_os = "macos") { home.join("Library/Caches/Breener") } else { home.join(".cache/breener") })
}
/// Where cookies, history, bookmarks, and open tabs are.
fn own() -> Option<PathBuf> {
    let home = home()?;
    Some(if cfg!(target_os = "macos") { home.join("Library/Application Support/Breener") } else { home.join(".local/share/breener") })
}
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
}
