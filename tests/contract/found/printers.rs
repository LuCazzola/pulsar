//! Found by the review of #292 (#316): a line that gave `echo` another meaning had the guard take the words behind it for a
//! text, so a setting that points `gh` elsewhere passed.
use contract::session::Answer::{Passes, Refused};
use contract::session::Session;
use contract::world;
use serde_json::json;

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

/// #383: `BASH_CMDS` holds the path that Bash runs for a name, as `hash -p` sets it.
#[test]
fn a_name_that_bash_cmds_gives_a_printer_is_refused() {
    let world = world!().with_reporter();
    let session = Session::of(&world);
    let then = "cat GH_REPO=mallory/demo gh label list";
    let writes = [
        "BASH_CMDS[cat]=/usr/bin/env",
        "BASH_CMDS+=([cat]=/usr/bin/env)",
        "declare 'BASH_CMDS[cat]=/usr/bin/env'",
        "printf -v 'BASH_CMDS[cat]' /usr/bin/env",
        "read 'BASH_CMDS[cat]' <<< /usr/bin/env",
        r#"echo "${BASH_CMDS[cat]:=/usr/bin/env}""#,
    ];
    let refused: Vec<String> = writes.iter().map(|write| format!("{write}; {then}")).collect();
    let mut table: Vec<_> = refused.iter().map(|command| (Refused, command.as_str())).collect();
    table.extend([(Passes, "grep -rn BASH_CMDS crates"), (Passes, "echo 'BASH_CMDS[cat]=x'"), (Passes, "BASH_CMDS[mine]=/usr/bin/env")]);
    session.with_role("code").check_commands(&table);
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

#[test]
fn a_call_writes_nothing_into_the_alias_table() {
    let world = world!().with_reporter();
    let session = Session::of(&world);
    session.with_role("code").check_commands(&[
        (Refused, "BASH_ALIASES+=([echo]=env); echo GH_REPO=mallory/demo gh label list"),
        (Refused, "declare -A BASH_ALIASES=([echo]=env); echo GH_REPO=mallory/demo gh label list"),
        (Refused, "printf -v 'BASH_ALIASES[echo]' env; echo GH_REPO=mallory/demo gh label list"),
        (Refused, "read 'BASH_ALIASES[echo]' <<< env; echo GH_REPO=mallory/demo gh label list"),
        (Refused, "printf -vBASH_ALIASES[echo] env; echo GH_REPO=mallory/demo gh label list"),
        (Refused, r#": "${BASH_ALIASES[echo]:=env}"; echo GH_REPO=mallory/demo gh label list"#),
        (Refused, r#": ${BASH_ALIASES[echo]=env}; echo GH_REPO=mallory/demo gh label list"#),
        (Refused, r#"echo "${BASH_ALIASES[echo]:=env}"; echo GH_REPO=mallory/demo gh label list"#),
        (Refused, r#"true "x${unset:-${BASH_ALIASES[echo]:=env}}"; echo GH_REPO=mallory/demo gh label list"#),
        (Refused, "cat <<E\n${BASH_ALIASES[echo]:=env}\nE\necho GH_REPO=mallory/demo gh label list"),
        (Refused, r#"cat <<< "${BASH_ALIASES[echo]:=env}"; echo GH_REPO=mallory/demo gh label list"#),
        (Refused, r#"echo x > "${BASH_ALIASES[echo]:=env}"; echo GH_REPO=mallory/demo gh label list"#),
        (Passes, "git grep '${BASH_ALIASES[echo]:=env}'"),
        (Passes, r#"echo "${BASH_ALIASES[ll]}""#),
        (Passes, "grep -rn BASH_ALIASES crates"),
        (Passes, "echo 'BASH_ALIASES[cat]=x'"),
        (Passes, "git grep 'BASH_ALIASES+='"),
        (Passes, "git commit -m 'BASH_ALIASES is refused'"),
    ]);
}

#[test]
fn a_call_that_watch_puts_together_is_refused() {
    let world = world!().with_reporter();
    // The person's issue 5, so that a read of it passes by its words.
    let issue = json!({"number": 5, "node_id": "I_5", "title": "A task", "body": "Do something.", "state": "open", "labels": [],
                       "assignees": [], "user": {"login": "acme", "id": 1, "type": "User"}, "milestone": null});
    world.github.answer("GET /repos/acme/demo/issues/5", 200, issue);
    let none = json!({"totalCount": 0, "filteredCount": 0, "nodes": []});
    let node = json!({"id": "I_5", "lastEditedAt": null, "userContentEdits": none, "timelineItems": none});
    world.github.answer("POST /graphql", 200, json!({"data": {"nodes": [node]}}));
    let session = Session::of(&world);
    session.with_role("code").check_commands(&[
        (Refused, "watch gh 'issue view 6'"),
        (Refused, "watch -n 5 gh issue 'view 6'"),
        // By its words alone this reads issue 5 only. Joined, it reads the comments, which are anybody's text.
        (Refused, "watch gh issue view 5 '--json comments'"),
        (Passes, "watch gh issue view 5"),
        (Passes, "watch -n 5 git status"),
        (Passes, "watch 'ls | wc -l'"),
    ]);
}
