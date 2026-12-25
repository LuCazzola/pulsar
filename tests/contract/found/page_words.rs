//! Found by the attack on the control page (#183): a key of a request is named in its refusal, and `status` printed the line
//! of that refusal as it was. So a thief of the page's token could write control sequences to the person's terminal.
//!
//! Known difference: Python prints them still.
use contract::page::Page;
use contract::{program, world};
use serde_json::json;

/// The last requests in `requests.log`, and what `status` shows of them.
fn logged_and_shown(page: &Page) -> [String; 2] {
    let status = page.pulsar(&["status"]);
    assert_eq!(status.code, Some(0), "{status:?}");
    let log = std::fs::read_to_string(page.home("page/demo/requests.log")).expect("the log");
    [log, status.out]
}

/// Signs that a terminal obeys, or that hide or turn what it shows.
fn obeyed(text: &str) -> Vec<char> {
    text.chars().filter(|sign| *sign != '\n' && (sign.is_control() || matches!(sign, '\u{202a}'..='\u{202e}'))).collect()
}

#[test]
fn a_request_cannot_write_to_the_persons_terminal() {
    let world = &mut world!();
    world.with_work();
    let page = world.with_page();
    page.look();
    // The key is the first of the wrong ones, so the refusal names it.
    let odd = page.asks("pause", json!({"\u{1b}[2J\u{1b}]0;é\u{7}\u{9b}31m\u{202e}": 1}));
    page.look();
    assert!(matches!(page.result(&odd), Some((false, _))), "{:?}", page.result(&odd));
    let [log, shown] = logged_and_shown(&page);
    assert!(shown.contains("wrong keys"), "the refusal is not shown: {shown}");
    if program::that_does("status") == program::python() {
        assert!(!obeyed(&shown).is_empty(), "Python does not print them any more: move this case");
        return;
    }
    assert_eq!((obeyed(&log), obeyed(&shown)), (Vec::new(), Vec::new()), "{log:?}\n{shown:?}");
    assert!(shown.contains("é"), "a letter that is no sign for a terminal stays: {shown}");
}

/// A line that the Python program or an older version wrote stays in the file, and `status` still shows it.
#[test]
fn a_line_that_was_written_before_is_shown_harmless() {
    let world = &mut world!();
    world.with_work();
    let page = world.with_page();
    page.look();
    page.world.write("state/page/demo/requests.log", "2026-12-24T10:00:00Z  acme  unknown  refused  Old é\u{1b}[2J\u{202e}.\n");
    let [_, shown] = logged_and_shown(&page);
    assert!(shown.contains("Old é"), "the line is not shown: {shown}");
    if program::that_does("status") != program::python() {
        assert_eq!(obeyed(&shown), Vec::new(), "{shown:?}");
    }
}
