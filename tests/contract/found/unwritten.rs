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
        // What sessions do every day.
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
        // The author of an issue is checked first, so its number stays in the command.
        (Refused, "gh api \"repos/{owner}/{repo}/issues/$n\""),
    ]);
}
