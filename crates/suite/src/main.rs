//! Breener against the tests of others, and against damage. The tests themselves are not here: docs/tests.md says
//! where they come from and how many pass.

mod html;
mod reftest;

use std::path::Path;

const HELP: &str = "\
breener-suite tokenizer FOLDER [--show]   html5lib-tests/tokenizer
breener-suite tree FOLDER [--show]        web-platform-tests, html/syntax/parsing/resources
breener-suite reftest ROOT OUT FOLDER...  web-platform-tests: all tests in these folders of ROOT that are compared with
                                          another page, and a line on each in the file OUT
breener-suite pairs ROOT OUT TEST...      tests as OUT/N-test.png and OUT/N-ref.png, with a line on each";

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let show = arguments.iter().any(|a| a == "--show");
    let words: Vec<&str> = arguments.iter().map(String::as_str).filter(|a| !a.starts_with("--")).collect();
    match words[..] {
        ["tokenizer", folder] => html::tokenizer(Path::new(folder), show),
        ["tree", folder] => html::construction(Path::new(folder), show),
        ["reftest", root, out, ref folders @ ..] => reftest::run(Path::new(root), Path::new(out), folders),
        ["pairs", root, out, ref tests @ ..] => tests.iter().enumerate().for_each(|(n, t)| reftest::pair(Path::new(root), &format!("{out}/{n}"), t)),
        _ => {
            eprintln!("{HELP}");
            std::process::exit(2);
        }
    }
}
