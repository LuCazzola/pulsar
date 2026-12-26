//! A call to GitHub with a word that the guard cannot see: the word can be a state, a repository or an option that the rules
//! refuse when it is written out (#238).
use contract::session::Answer::{Passes, Refused};
use contract::session::Session;
use contract::world::CONFIG;
use contract::{program, world};
use serde_json::json;

#[test]
fn a_word_that_decides_is_written_out() {
    let world = world!(CONFIG).with_reporter();
    let issue = json!({"number": 5, "node_id": "I_5", "title": "A task", "body": "x", "state": "open", "labels": [],
        "assignees": [], "milestone": null,
        "user": {"login": format!("{}[bot]", contract::github::APP), "id": 4242, "type": "Bot"}});
    let pull = json!({"number": 9, "node_id": "I_5", "title": "x", "body": "x", "state": "open", "user": issue["user"],
        "head": {"ref": "agents/pulsar/builder/issue-5", "repo": {"id": 10}},
        "base": {"ref": "agents/pulsar/main", "repo": {"id": 10}}});
    world.github.answer("GET /repos/acme/demo/issues/5", 200, issue);
    world.github.answer("GET /repos/acme/demo/pulls/9", 200, pull);
    let about = json!({"id": "I_5", "lastEditedAt": null, "userContentEdits": {"totalCount": 0, "nodes": []},
        "timelineItems": {"filteredCount": 0, "nodes": []}});
    world.github.answer("POST /graphql", 200, json!({"data": {"nodes": [about]}}));
    let session = Session::of(&world);
    session.write("c.md", "done");
    // GitHub runs this suite on the Python program too, which lets these pass.
    let rust_only = if program::is_python() { Passes } else { Refused };
    session.check_commands(&[
        // The forms that the reviews of #234 left open.
        (rust_only, "s=ready-for-human; python3 .skills/azimuth/tools/set_state.py 5 $s"),
        (rust_only, "python3 .skills/azimuth/tools/edit_ticket.py 5 --state $s"),
        (rust_only, "gh api repos/acme/demo/commits -q .x$more"),
        (rust_only, "gh api repos/$r/issues/5"),
        (rust_only, "find -files0-from l -exec gh api repos/acme/demo/issues/5/labels -f {} \\;"),
        // More of the same kind.
        (rust_only, "python3 .skills/azimuth/tools/set_state.py 5 \"$s\""),
        (rust_only, "python3 .skills/azimuth/tools/set_state.py 5 blocked --blocked-by $m"),
        (rust_only, "python3 .skills/azimuth/tools/set_state.py 5 blocked --comment $text"),
        (rust_only, "python3 .skills/azimuth/tools/set_state.py 5 blocked --comment \"$@\""),
        (rust_only, "python3 .skills/azimuth/tools/edit_ticket.py 5 --tier \"$t\""),
        (rust_only, "gh api \"repos/$r/milestones\""),
        (Refused, "gh api \"repos/{owner}/{repo}/$p\""),
        (rust_only, "gh api repos/acme/demo/milestones/$n"),
        (rust_only, "gh api repos/acme/demo/milestones \"$x\""),
        (rust_only, "gh api repos/acme/demo/milestones -H \"$h\""),
        (rust_only, "gh api repos/acme/demo/milestones --jq \"${q[@]}\""),
        (rust_only, "gh api repos/acme/demo/milestones --jq=.a$more"),
        (rust_only, "gh api repos/acme/demo/issues -f title=x -f \"$f\""),
        (rust_only, "gh api repos/acme/demo/issues -f title=x --input \"$f\""),
        (rust_only, "gh api repos/acme/demo/issues -f title=x -F body=\"$text\""),
        (rust_only, "gh issue create --title x --body y --label \"$l\""),
        (rust_only, "gh issue create --title x --label --body \"$l\""),
        (rust_only, "gh issue create --title x --body $text"),
        (rust_only, "gh issue comment 5 -b done $more"),
        (rust_only, "gh issue comment 5 -b done -R \"$r\""),
        (rust_only, "gh issue close 5 --reason \"$why\""),
        (rust_only, "gh pr comment 9 $x"),
        (rust_only, "gh pr view 9 --json \"$f\""),
        (rust_only, "gh label list \"$x\""),
        (rust_only, "GH_REPO=$r gh api repos/{owner}/{repo}/milestones"),
        (rust_only, "export GH_REPO=\"$r\"; gh label list"),
        (rust_only, "echo x | xargs gh label list"),
        (rust_only, "find . -name x -exec gh api repos/acme/demo/milestones/{} \\;"),
        (rust_only, "bash -c 'gh api repos/acme/demo/commits -q .x$more'"),
        // The review of #250: an option of Python with a value of its own.
        (rust_only, "python3 -W ignore .skills/azimuth/tools/set_state.py 5 \"$s\""),
        (rust_only, "python3 -X dev .skills/azimuth/tools/edit_ticket.py 5 --state \"$s\""),
        // A wrapper between `find` and `gh`.
        (rust_only, "find -files0-from l -exec env gh api repos/acme/demo/issues/5/labels -f {} \\;"),
        (rust_only, "find -files0-from l -exec timeout 5 gh api repos/acme/demo/commits {} +"),
        // A `?` that a file name can make a part of the number.
        (rust_only, "gh api repos/acme/demo/issues/5?"),
        (rust_only, "gh api repos/acme/demo/pulls/9?"),
        // Words in front of `gh` that set where it goes.
        (rust_only, "env \"$x\" gh label list"),
        (rust_only, "env $x gh label list"),
        (rust_only, "env -S \"$x\" gh label list"),
        (rust_only, "env \"$x\" bash -c 'gh label list'"),
        (rust_only, "$x gh label list"),
        (rust_only, "find . -name x -exec env \"$x\" gh label list \\;"),
        (rust_only, "GH_REPO=\"$r\" bash -c 'gh label list'"),
        (rust_only, "GH_REPO+=\"$r\" gh label list"),
        (rust_only, "GH_REPO+=mallory/demo gh label list"),
        (rust_only, "export \"$x\"; gh label list"),
        (rust_only, "command export GH_REPO=\"$r\"; gh label list"),
        (rust_only, "f() { local -x GH_REPO=\"$r\"; gh label list; }; f"),
        // The second review of #250: the name that `find` or `xargs` puts into the text of a shell.
        (rust_only, "find ready-for-human -exec sh -c 'python3 .skills/azimuth/tools/set_state.py 5 {}' \\;"),
        (rust_only, "find -files0-from l -exec sh -c 'gh api repos/acme/demo/issues/5/labels -f {}' \\;"),
        (rust_only, "find . -exec sh -c 'gh issue edit 5 --add-label {}' \\;"),
        (rust_only, "find . -exec sh -c 'gh issue create --title x --body y --label {}' \\;"),
        (rust_only, "xargs -a l -I{} sh -c 'python3 .skills/azimuth/tools/set_state.py 5 {}'"),
        (rust_only, "echo 'ready-for-human' | xargs -I{} sh -c 'python3 .skills/azimuth/tools/set_state.py 5 {}'"),
        (rust_only, "echo x | xargs -I% sh -c 'gh api repos/acme/demo/commits %'"),
        (rust_only, "echo x | xargs -I % sh -c 'gh api repos/acme/demo/commits %'"),
        (rust_only, "echo x | xargs --replace=NAME bash -c 'gh label list NAME'"),
        (rust_only, "echo x | xargs -i flock l -c 'gh label list {}'"),
        // A `gh` behind a wrapper that the guard does not know.
        (rust_only, "unshare -r gh issue create --title x --body y --label \"$l\""),
        (rust_only, "prlimit --nofile=9 gh issue create --title x --body y --label \"$l\""),
        (rust_only, "setpriv --no-new-privs gh issue create --title x --body y --label \"$l\""),
        (rust_only, "setarch -R gh issue create --title x --body y --label \"$l\""),
        (rust_only, "choom -n 0 -- gh issue create --title x --body y --label \"$l\""),
        (rust_only, "chrt -o 0 gh issue create --title x --body y --label \"$l\""),
        (rust_only, "xvfb-run gh issue create --title x --body y --label \"$l\""),
        // The name of a script, and the words in front of it.
        (rust_only, "python3 .skills/azimuth/tools/set_stat?.py 5 ready-for-human"),
        (rust_only, "python3 .skills/azimuth/tools/\"$f\" 5 ready-for-human"),
        (rust_only, "env \"$x\" python3 .skills/azimuth/tools/set_state.py 5 blocked"),
        (rust_only, "python3 \"$x\" .skills/azimuth/tools/set_state.py 5 blocked"),
        // More forms of the second review's classes.
        (rust_only, r##"echo x | xargs -0I{} sh -c 'gh label list {}'"##),
        (rust_only, r##"echo x | xargs -rIR sh -c 'gh label list R'"##),
        (rust_only, r##"echo x | xargs --repl=R sh -c 'gh label list R'"##),
        (rust_only, r##"find . -exec env -S 'gh label list {}' \;"##),
        (rust_only, r##"find . -exec sh -c 'cd /tmp;gh label list {}' \;"##),
        (rust_only, r##"echo x | parallel "gh label list {}""##),
        (rust_only, r##"echo x | parallel gh label list"##),
        (rust_only, r##"find . -exec bash -c "python3 .skills/azimuth/tools/set_state.py 5 {}" \;"##),
        (rust_only, r##"unshare -r bash -c 'gh issue create --title x --body y --label "$l"'"##),
        (rust_only, r##"unshare -r gh api repos/$r/issues/5"##),
        (rust_only, r##"unshare -r env "$x" gh label list"##),
        (rust_only, r##"unshare -r env GH_REPO="$r" gh label list"##),
        (rust_only, r##"find . -exec unshare -r gh label list {} \;"##),
        (rust_only, r##"find . -exec grep -q x {} \; -exec unshare gh label list "$x" \;"##),
        (rust_only, r##"setsid -f gh label list "$x""##),
        (rust_only, r##"if true; then unshare -r gh label list "$x"; fi"##),
        (rust_only, r##"python3 .skills/azimuth/./tools/"$f" 5 blocked"##),
        (rust_only, r##"unshare -r python3 .skills/azimuth/tools/set_state.py 5 "$s""##),
        (rust_only, r##"grep x f | unshare -r gh label list "$x""##),
        // What sessions do every day.
        (Passes, "grep \"$p\" .skills/azimuth/tools/set_state.py"),
        (Passes, "ls .skills/azimuth/tools/*.py"),
        (Passes, "git grep -n gh \"$dir\""),
        (Passes, "find . -name gh -newer \"$f\""),
        (Passes, "find . -name x -exec sh -c 'echo \"$1\"' sh {} \\;"),
        (Passes, "echo x | xargs -I{} sh -c 'echo {}'"),
        (Passes, "gh issue close 5 --comment \"$text\""),
        (Passes, "gh issue comment 5 --body \"$text\""),
        (Passes, "gh issue comment 5 -b \"$(cat c.md)\""),
        (Passes, "gh issue comment 5 --body-file \"$f\""),
        (Passes, "gh pr comment 9 --body=\"$text\""),
        (Passes, "gh api repos/acme/demo/issues/5/comments -f body=\"$text\""),
        (Passes, "gh api repos/acme/demo/issues/5/comments -F body=@c.md"),
        (Passes, "gh api repos/acme/demo/milestones --jq \"$q\""),
        (Passes, "gh api \"repos/{owner}/{repo}/milestones/$n\""),
        (Passes, "for n in 1 2 3; do gh api \"repos/{owner}/{repo}/milestones/$n\"; done"),
        (Passes, "python3 .skills/azimuth/tools/set_state.py 5 blocked --blocked-by 6 --comment \"$text\""),
        (Passes, "gh label list > \"$out\""),
        (Passes, "grep -r gh \"$dir\""),
        (Passes, "gh api repos/acme/demo/contents/a?ref=main"),
        (Passes, "timeout \"$t\" bash -c 'gh label list'"),
        (Passes, "GH_PAGER=\"$p\" gh label list"),
        (Passes, "x=$y gh label list"),
        (Passes, "env A=\"$b\" gh label list"),
        (Passes, "export PATH=\"$PATH:x\"; gh label list"),
        (Passes, "f() { local n=\"$1\"; gh label list; }; f"),
        (Passes, "echo \"GH_REPO=$GH_REPO\""),
        (Passes, "export TOOL_DIR=\"$d/gh\"; gh label list"),
        // The author of an issue is checked first, so its number stays in the command.
        (Refused, "gh api \"repos/{owner}/{repo}/issues/$n\""),
    ]);
}
