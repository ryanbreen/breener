//! Breener against the tests of others, and against damage. The tests themselves are not here: docs/tests.md says
//! where they come from and how many pass.

mod html;

use std::path::Path;

const HELP: &str = "\
breener-suite tokenizer FOLDER [--show]   html5lib-tests/tokenizer
breener-suite tree FOLDER [--show]        web-platform-tests, html/syntax/parsing/resources";

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let show = arguments.iter().any(|a| a == "--show");
    let words: Vec<&str> = arguments.iter().map(String::as_str).filter(|a| !a.starts_with("--")).collect();
    match words[..] {
        ["tokenizer", folder] => html::tokenizer(Path::new(folder), show),
        ["tree", folder] => html::construction(Path::new(folder), show),
        _ => {
            eprintln!("{HELP}");
            std::process::exit(2);
        }
    }
}
