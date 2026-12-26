//! Found by the review of #292 (#316): a line that gave `echo` another meaning had the guard take the words behind it for a
//! text, so a setting that points `gh` elsewhere passed.
use contract::session::Answer::{Passes, Refused};
use contract::session::Session;
use contract::world;

#[test]
fn a_function_or_an_alias_takes_the_name_of_no_printer() {
    let world = world!().with_reporter();
    let session = Session::of(&world);
    session.with_role("code").check_commands(&[
        (Refused, r#"echo() { env "$@"; }; echo GH_REPO=mallory/demo gh label list"#),
        (Refused, "alias echo=env; echo GH_REPO=mallory/demo gh label list"),
        (Refused, r#"echo() { "$@"; }; echo python3 .skills/azimuth/tools/set_state.py 9 ready-for-agent"#),
        (Refused, r#"echo() { eval "$*"; }; echo 'GH_REPO=mallory/demo gh label list'"#),
        (Refused, r#"cat() { read -r l; eval "$l"; }; echo 'GH_REPO=mallory/demo gh label list' | cat"#),
        (Refused, r#"function echo { env "$@"; }; echo GH_REPO=mallory/demo gh label list"#),
        (Refused, r#"function echo() { env "$@"; }; echo GH_REPO=mallory/demo gh label list"#),
        (Refused, r#"echo ( ) { env "$@"; }; echo GH_REPO=mallory/demo gh label list"#),
        (Refused, "builtin alias printf=env; printf GH_REPO=mallory/demo gh label list"),
        (Refused, "command alias 'echo=env'"),
        (Refused, r#"bash -c 'echo() { env "$@"; }; echo GH_REPO=mallory/demo gh label list'"#),
        (Passes, "echo GH_REPO=mallory/demo"),
        (Passes, r#"say() { echo "$@"; }; say done"#),
        (Passes, "alias ll='ls -l'"),
        (Passes, "grep 'echo()' notes.txt"),
    ]);
}
