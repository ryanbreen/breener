//! Breener against the tests of others, and against damage. The tests themselves are not here: docs/tests.md says
//! where they come from and how many pass.

mod damage;
mod harness;
mod hostile;
mod html;
mod reftest;
mod twins;

use std::path::Path;

const HELP: &str = "\
breener-suite tokenizer FOLDER [--show]   html5lib-tests/tokenizer
breener-suite tree FOLDER [--show]        web-platform-tests, html/syntax/parsing/resources
breener-suite reftest ROOT OUT FOLDER...  web-platform-tests: all tests in these folders of ROOT that are compared with
                                          another page, and a line on each in the file OUT
breener-suite wpt ROOT OUT FOLDER...      web-platform-tests: all tests in these folders, or files, that use
                                          testharness.js, from scripts/wpt-server.py on this computer
breener-suite pairs ROOT OUT TEST...      tests as OUT/N-test.png and OUT/N-ref.png, with a line on each
breener-suite random COUNT [FIRST]        pages made by chance, from number FIRST on
breener-suite page NUMBER                 the text of one of them
breener-suite least NUMBER                that page cut down to what it takes to fail
breener-suite twins COUNT STEPS [FIRST]   pages that change by chance, each beside one that is made anew after every step
breener-suite twin NUMBER STEPS           one of them cut down to what it takes to fail
breener-suite show FILE                   one page from a file
breener-suite damage FOLDER COUNT         each file of a folder, damaged so many times
breener-suite deep [KIND]                 a hundred thousand tags in each other
breener-suite hostile [NAME...]           pages, servers, and processes of pages that want to end or hold the window
breener-suite hostile-pages COUNT [FIRST]     pages made by chance with extreme sizes, in a window without a screen
breener-suite hostile-messages COUNT [FIRST]  what the process of a page could say, made by chance";

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    // The window that these tests open starts its other processes as this program.
    match arguments.first().map(String::as_str) {
        Some("--page") => return hostile::be_page(),
        Some("--net") => return breener_net::serve(std::io::stdin(), std::io::stdout(), breener_net::Places::default()),
        _ => {}
    }
    let show = arguments.iter().any(|a| a == "--show");
    let words: Vec<&str> = arguments.iter().map(String::as_str).filter(|a| !a.starts_with("--")).collect();
    match words[..] {
        ["tokenizer", folder] => html::tokenizer(Path::new(folder), show),
        ["tree", folder] => html::construction(Path::new(folder), show),
        ["reftest", root, out, ref folders @ ..] => reftest::run(Path::new(root), Path::new(out), folders),
        ["wpt", root, out, ref folders @ ..] => harness::run(Path::new(root), Path::new(out), folders),
        ["pairs", root, out, ref tests @ ..] => tests.iter().enumerate().for_each(|(n, t)| reftest::pair(Path::new(root), &format!("{out}/{n}"), t)),
        ["random", count, ref first @ ..] => end(damage::pages(first.first().map_or(0, |n| number(n)), number(count))),
        ["twins", count, steps, ref first @ ..] => end(twins::all(first.first().map_or(0, |n| number(n)), number(count), number(steps))),
        ["twin", n, steps] if show => twins::say(number(n), number(steps)),
        ["twin", n, steps] => twins::least(number(n), number(steps)),
        ["page", n] => println!("{}", damage::page(number(n))),
        ["least", n] => damage::least(number(n)),
        ["show", file] => damage::one(file),
        ["damage", folder, count] => end(damage::files(Path::new(folder), number(count))),
        ["hostile", ref names @ ..] => end(hostile::known(names)),
        ["hostile-pages", count, ref first @ ..] => end(hostile::many("pages", first.first().map_or(0, |n| number(n)), number(count))),
        ["hostile-messages", count, ref first @ ..] => end(hostile::many("messages", first.first().map_or(0, |n| number(n)), number(count))),
        ["hostile-one", name] => hostile::one(name),
        ["hostile-some", kind, first, to] => hostile::some(kind, number(first), number(to)),
        ["deep", ref kind @ ..] => end(damage::deep(kind.first().copied())),
        _ => {
            eprintln!("{HELP}");
            std::process::exit(2);
        }
    }
}

fn number(text: &str) -> u64 {
    text.parse().unwrap_or(0)
}
fn end(good: bool) {
    std::process::exit(i32::from(!good));
}
