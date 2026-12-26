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

#[test]
fn a_name_that_hash_or_bash_aliases_gives_a_printer_is_refused() {
    let world = world!().with_reporter();
    let session = Session::of(&world);
    session.with_role("code").check_commands(&[
        (Refused, "hash -p /usr/bin/env cat; cat GH_REPO=mallory/demo gh label list"),
        (Refused, "builtin hash -rp/usr/bin/env echo; echo GH_REPO=mallory/demo gh label list"),
        (Refused, "BASH_ALIASES[echo]=env; echo GH_REPO=mallory/demo gh label list"),
        (Refused, r#"BASH_ALIASES["$n"]=env; echo GH_REPO=mallory/demo gh label list"#),
        // Found by the review of #352: a word that is no program had the name of one that prints.
        (Refused, "x=/cat BASH_ALIASES[echo]=env; echo GH_REPO=mallory/demo gh label list"),
        (Refused, "declare cat BASH_ALIASES[echo]=env; echo GH_REPO=mallory/demo gh label list"),
        (Refused, "$x cat BASH_ALIASES[echo]=env; echo GH_REPO=mallory/demo gh label list"),
        (Refused, r#"hash -p /usr/bin/env "$n"; cat GH_REPO=mallory/demo gh label list"#),
        (Passes, "timeout 5 grep 'BASH_ALIASES[cat]=x' notes.txt"),
        (Passes, "hash -r"),
        (Passes, "hash"),
        (Passes, "hash -p /usr/bin/env mine"),
        (Passes, "BASH_ALIASES[ll]='ls -l'"),
        (Passes, "grep 'BASH_ALIASES[cat]=x' notes.txt"),
        (Refused, "hash -p/tmp/p echo; echo GH_REPO=mallory/demo gh label list"),
    ]);
}

#[test]
fn a_call_that_ssh_gets_as_input_or_puts_together_is_refused() {
    let world = world!().with_reporter();
    let session = Session::of(&world);
    session.with_role("code").check_commands(&[
        (Refused, "echo 'gh issue view 6' | ssh host"),
        (Refused, "echo gh issue view 6 | cat | ssh host"),
        (Refused, "printf 'gh issue view 6\\n' | ssh host"),
        (Refused, "ssh host <<< 'gh issue view 6'"),
        (Refused, "ssh host <<'E'\ngh issue view 6\nE"),
        (Refused, "cat <<'E' | ssh host\ngh issue view 6\nE"),
        (Refused, "{ echo 'gh issue view 6'; } | ssh host"),
        (Refused, "echo 'gh issue view 6' | su nobody"),
        (Refused, "runuser nobody <<< 'gh issue view 6'"),
        (Refused, "echo 'gh issue view 6' | sg staff"),
        (Refused, "echo 'gh issue view 6' | script -q /dev/null"),
        (Refused, "echo 'gh issue view 6' | tmux source-file -"),
        (Refused, "ssh host gh 'issue view 6'"),
        (Refused, "ssh host gh issue 'view 6'"),
        (Refused, "echo 'gh issue view 6' | { ssh host; }"),
        (Refused, "echo 'gh issue view 6' | (ssh host)"),
        (Refused, "echo 'gh issue view 6' | timeout 5 ssh host"),
        (Refused, "echo 'gh issue view 6' | while true; do ssh host; done"),
        (Refused, r#"bash -c "echo 'gh issue view 6' | ssh host""#),
        (Passes, "echo hello | ssh host"),
        (Passes, "ssh host ls 'a b'"),
        (Passes, "grep 'gh issue' notes.txt | cat"),
        (Passes, "echo 'gh issue view 6'; ssh host ls"),
    ]);
}
