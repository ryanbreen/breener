//! Pages with scripts in them, without the picture.

use breener_html::{Parser, Stop};
use breener_script::{Engine, Pause, World};
use std::rc::Rc;

/// Read a page as its process does, and run its scripts.
fn page(text: &str) -> Engine {
    let w = Rc::new(World::new());
    let mut e = Engine::new(w.clone());
    let errors = w.console.borrow().join("\n");
    assert_eq!(errors, "");
    w.scripts.borrow_mut().parsing = true;
    let mut p = Parser::new(true);
    let swap = |p: &mut Parser| std::mem::swap(p.document_mut(), &mut *w.doc.borrow_mut());
    swap(&mut p);
    swap(&mut p);
    p.add(text);
    p.add_end();
    loop {
        let stop = p.go();
        swap(&mut p);
        match stop {
            Stop::Script(n) => assert_eq!(e.parser_script(n), Pause::Go),
            Stop::More => panic!("the text is all there"),
            Stop::End => break,
        }
        swap(&mut p);
    }
    e.parsed();
    e
}
fn says(e: &mut Engine, text: &str) -> String {
    e.run("test", text).unwrap_or_else(|e| e)
}

#[test]
fn a_script_changes_a_text_on_a_click() {
    let mut e = page("<!DOCTYPE html><p id=p>old</p><button onclick='p.textContent = \"new \" + event.type'>x</button><script>var n = document.querySelectorAll('p').length</script>");
    assert_eq!(says(&mut e, "document.querySelector('button').click(); n + document.getElementById('p').outerHTML"), "1<p id=\"p\">new click</p>");
    assert_eq!(e.w.console.borrow().join("\n"), "");
}
