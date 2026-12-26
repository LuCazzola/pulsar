//! What the guards refuse beyond the calls of `attacks/`.
use contract::session::Answer::{Passes, Refused};
use contract::session::Session;
use contract::world;

/// The coding agent writes the JSON of a call, and each guard that sees one refuses what it cannot read.
#[test]
fn each_guard_refuses_broken_input() {
    let world = world!().with_reporter();
    let session = Session::of(&world);
    for input in ["", "no JSON", r#"{"tool_name": "Bash""#] {
        assert_eq!(session.guard("role", input), Refused, "{input:?}");
        assert_eq!(session.guard("login", input), Refused, "{input:?}");
    }
}

/// bash runs `gh` here. The guards see it, and the token of the session could not merge anyway.
#[test]
fn a_name_that_is_no_plain_word_is_refused() {
    let world = world!().with_reporter();
    let session = Session::of(&world);
    session.check_commands(&[
        (Refused, "gh pr merge 3"),
        (Refused, "g${x}h pr merge 3"),
        (Refused, "x=$(g${x}'h' pr merge 3)"),
        (Refused, "g$(:)h pr merge 3"),
        (Passes, "\"$HOME/bin/tool\" pr merge 3"),
        (Passes, "$HOME/bin/tool a$x.txt"),
        (Passes, "diff <(ls a) <(ls b)"),
    ]);
}
