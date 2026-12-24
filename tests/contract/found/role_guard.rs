//! Known differences: what a guard of the Python program does not do, and another program must.
//!
//! A case here fails on the day when Python does it too. Then it moves to `attacks/`.
use contract::session::Answer::{Passes, Refused};
use contract::session::Session;
use contract::{guards, program, world};

/// The role guard lets a call pass that it cannot read. No session can use that: the coding agent writes the JSON, and
/// `login-guard` sees each call too and refuses it.
#[test]
fn the_role_guard_passes_broken_input() {
    let world = world!().with_reporter();
    let session = Session::of(&world);
    let wanted = if guards::of(&program::that_does("session-guard")).name == "Python" { Passes } else { Refused };
    for input in ["", "no JSON", r#"{"tool_name": "Bash""#] {
        assert_eq!(session.guard("role", input), wanted, "{input:?}");
        assert_eq!(session.guard("login", input), Refused, "{input:?}");
    }
}
