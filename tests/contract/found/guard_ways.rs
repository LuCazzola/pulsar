//! Found by the attack on the guards (#190): other ways to write an act that a guard refuses.
use contract::session::Answer::{self, Passes, Refused};
use contract::session::Session;
use contract::{program, world};
use serde_json::{Value, json};

/// A world with one issue of the owner, one of a stranger, and one of the owner without acceptance checks.
fn world() -> contract::world::World {
    let world = world!().with_reporter();
    let issue = |number: u32, login: &str, id: u32| {
        json!({"number": number, "node_id": format!("I_{number}"), "title": "A task", "body": "Do something.", "state": "open", "labels": [],
               "assignees": [], "user": {"login": login, "id": id, "type": "User"}, "milestone": null})
    };
    world.github.answer("GET /repos/acme/demo/issues/5", 200, issue(5, "acme", 1));
    world.github.answer("GET /repos/acme/demo/issues/6", 200, issue(6, "mallory", 666));
    let none: Value = json!({"totalCount": 0, "filteredCount": 0, "nodes": []});
    let node = json!({"id": "I_5", "lastEditedAt": null, "userContentEdits": none, "timelineItems": none});
    world.github.answer("POST /graphql", 200, json!({"data": {"nodes": [node]}}));
    world
}

/// What Python refuses too.
fn both(_: bool) -> Answer {
    Refused
}

/// What Python lets pass.
fn rust_only(python: bool) -> Answer {
    if python { Passes } else { Refused }
}

type Wanted = fn(bool) -> Answer;

fn check(role: &str, cases: &[(Wanted, &str)]) {
    let world = world();
    let session = Session::of(&world);
    let python = program::is_python();
    // Each table has a call that each program refuses: one with `Passes` alone would prove nothing.
    let anchor = (Refused, "gh api graphql -f query=x");
    let cases: Vec<(Answer, &str)> =
        cases.iter().map(|(wanted, command)| (wanted(python), *command)).chain([anchor, (Passes, "git status")]).collect();
    session.with_role(role).check_commands(&cases);
}

#[test]
fn a_strangers_issue_is_read_by_no_other_spelling_of_its_path() {
    check(
        "code",
        &[
            (rust_only, "gh api repos/acme/demo/issues/6/"),
            (rust_only, "gh api repos/acme/demo/%69ssues/6"),
            (both, "gh api repos/acme/demo/issues/%36 --jq .body"),
            (both, "gh api repos/acme/demo/issues/6"),
        ],
    );
}

#[test]
fn another_repository_is_reached_by_no_other_way_to_name_it() {
    check(
        "code",
        &[
            (rust_only, "gh api repos/{owner}/other/readme"),
            (rust_only, "export GH_REPO=mallory/demo; gh issue view 5"),
            (rust_only, "export GH_HOST=example.org && gh api repos/acme/demo/readme"),
            (rust_only, "GH_REPO=mallory/demo; gh issue view 5"),
            (rust_only, "gh issue view 5 --comments=true"),
        ],
    );
}

#[test]
fn a_label_or_a_name_in_a_body_is_read_like_one_in_a_field() {
    check(
        "code",
        &[
            (rust_only, r#"gh api repos/acme/demo/issues/5/labels --input - <<< '{"labels":["ready-for-human"]}'"#),
            (rust_only, "gh api repos/acme/demo/issues/5/labels --input - <<'E'\n[\"ready-for-h\\u0075man\"]\nE"),
            (rust_only, "gh api repos/acme/demo/issues/5/comments -F body=@- <<< 'cc @alice'"),
            (rust_only, r#"gh api repos/acme/demo/issues/5/comments --input - <<< '{"body":"cc @alice"}'"#),
            (rust_only, "gh issue comment 5 --body-file - <<'E'\ncc @alice\nE"),
        ],
    );
}

#[test]
fn a_command_behind_another_is_read_like_one_alone() {
    check(
        "review",
        &[
            (rust_only, "coproc git checkout $H"),
            (rust_only, "setsid git checkout $H"),
            (rust_only, "flock x git checkout $H"),
            (rust_only, "timeout -s KILL 5 git checkout $H"),
            (rust_only, "sudo -u a git checkout $H"),
        ],
    );
    check(
        "code",
        &[
            (rust_only, "env -iS'gh pr merge 3'"),
            (rust_only, "git subtree push --prefix=src origin main"),
            (rust_only, "git filter-branch --tree-filter 'gh pr merge 3'"),
            (rust_only, "echo 'gh pr merge 3' | bash \"$f\""),
            (rust_only, "echo 'gh pr merge 3' | bash \"$_\""),
            (both, "echo 'gh pr merge 3' | sh \"$x\" -s"),
            // what a script is fed stays free
            (|_| Passes, "echo y | bash \"$installer\""),
            (|_| Passes, "cat data.json | bash \"$hook\""),
            (|_| Passes, "bash \"$script\" one two"),
            (|_| Passes, "export GH_REPO=acme/demo; gh issue view 5"),
            (|_| Passes, "git subtree pull --prefix=src origin main"),
        ],
    );
}

#[test]
fn a_label_or_a_ref_in_a_file_is_read_like_one_in_the_call() {
    let world = world();
    let session = Session::of(&world);
    let python = program::is_python();
    session.write(".pulsar-run/label", "ready-for-human\n");
    session.write(".pulsar-run/ref", "refs/pull/6/head");
    session.check_commands(&[
        (rust_only(python), "gh api repos/acme/demo/issues/5/labels -F 'labels[]=@.pulsar-run/label'"),
        (rust_only(python), "gh api -X GET repos/acme/demo/contents/a -F ref=@.pulsar-run/ref"),
        (Refused, "gh api graphql -f query=x"),
        (Passes, "git status"),
    ]);
}

/// The review of #210: a value in a word of its own, behind a long option, is not the program that runs.
#[test]
fn a_long_option_with_its_value_hides_no_program() {
    check(
        "review",
        &[
            (rust_only, "nice --adjustment 5 git checkout $H"),
            (rust_only, "nice --adjustment 5 git switch --detach $H"),
            (rust_only, "xargs --max-args 1 git checkout $H"),
            (rust_only, "xargs --max-procs 4 git checkout $H"),
            (rust_only, "xargs --max-lines 1 git checkout $H"),
            (rust_only, "xargs --max-chars 900 git checkout $H"),
            (rust_only, "env time 5 git checkout $H"),
            (rust_only, "nice --adj 5 git checkout $H"),
            (rust_only, "xargs --delimiter , git checkout $H"),
            (rust_only, "xargs --arg-file list git checkout $H"),
        ],
    );
    check(
        "code",
        &[
            (both, "nice --adjustment 5 gh foo bar"),
            (both, "xargs --max-args 1 gh foo bar"),
            (both, "xargs --max-procs 4 gh foo bar"),
            (rust_only, "xargs --delimiter , gh foo bar"),
        ],
    );
}

/// The review of #234: the command can change a file or a variable before `gh` reads it, so a label of an issue that there is
/// already is written out. Python reads the file as it is when the guard looks.
#[test]
fn a_label_that_is_not_written_out_passes_no_rule() {
    let labels = "gh api repos/acme/demo/issues/5/labels";
    for role in ["code", "plan"] {
        let world = world();
        let session = Session::of(&world);
        let python = program::is_python();
        session.write("l", "note\n");
        session.write("j", "{\"labels\": [\"note\"]}\n");
        let change_l = "printf ready-for-human > l;";
        let set = "f=' -f labels[]=ready-for-human'; g='-flabels[]=ready-for-human';";
        let change_j = "printf '{\"labels\":[\"%s\"]}' ready-for-human > j;";
        let cases = [
            format!("{labels} -f 'labels[]=ready-for-human'"),
            format!("{change_l} {labels} -F 'labels[]=@l'"),
            format!("{change_j} {labels} --input j"),
            format!("{change_j} gh api -X PATCH repos/acme/demo/issues/5 --input=j"),
            format!("s=ready-for; {labels} -f \"labels[]=$s-human\""),
            format!("{labels} -f \"labels[]=$(cat l)\""),
            format!("f='labels[]=ready-for-human'; {labels} -f \"$f\""),
            format!("f='-f labels[]=ready-for-human'; {labels} -f a=b $f"),
            format!("f='-f labels[]=ready-for-human'; {labels} $f"),
            format!("{labels} -f labels[]=ready-for-{{human,x}}"),
            "gh issue edit 5 --add-label \"$s\"".to_string(),
            format!("{set} {labels} -f a=b$f"),
            format!("{set} {labels} -f a=$f"),
            format!("{set} {labels} -f a=b -H x:y$f"),
            format!("{set} {labels} -XPOST$f"),
            format!("{set} {labels} -f 'labels[]=note' -q .x$f"),
            format!("{set} {labels} -q .x$f"),
            format!("{set} gh api -X PATCH repos/acme/demo/issues/5 -f title=b$f"),
            format!("{set} {labels} \"$g\""),
            format!("touch 'labels[]=ready-for-human'; {labels} -f label*"),
            format!("touch 'labels[]=ready-for-human'; {labels} -f a=b -f ?abels*"),
            "f=' --add-label ready-for-human'; gh issue edit 5 --title x$f".to_string(),
            "f='--add-label ready-for-human'; gh issue edit 5 $f".to_string(),
            format!("echo '-f labels[]=ready-for-human' | xargs {labels}"),
            format!("echo '-f labels[]=ready-for-human' | xargs {labels} -f a=b"),
            "echo '--add-label ready-for-human' | xargs gh issue edit 5".to_string(),
        ];
        let mut table: Vec<(Answer, &str)> = cases.iter().map(|command| (rust_only(python), command.as_str())).collect();
        table[0].0 = Refused;
        table.extend([
            (Passes, "gh api repos/acme/demo/issues/5/labels -f 'labels[]=note'"),
            (Passes, "printf '{\"title\":\"t\"}' > j; gh api repos/acme/demo/issues --input j"),
            (Passes, "gh api repos/acme/demo/issues/5/comments -F body=@l"),
            (Passes, "gh api repos/acme/demo/issues/5/comments --input j"),
            (Passes, "gh api repos/acme/demo/issues/5/labels > \"$TMPDIR/seen\""),
            (Passes, "gh api repos/acme/demo/issues/5/labels -f labels[]=note > \"$TMPDIR/seen\""),
            (Passes, "gh api repos/acme/demo/issues/5 --jq \"$q\""),
            (Passes, "gh api repos/{owner}/{repo}/issues/5/labels -f 'labels[]=note'"),
            (Passes, "gh api -X PATCH repos/acme/demo/issues/5 -f title='what? all * of it'"),
            (Passes, "gh issue edit 5 --add-label note"),
            (Passes, "gh api -X PATCH repos/acme/demo/issues/5 -f labels[]=note"),
        ]);
        session.with_role(role).check_commands(&table);
    }
}
