//! Found by the attack on the guards (#190): other ways to write an act that a guard refuses.
use contract::session::Answer::{self, Passes, Refused};
use contract::session::Session;
use contract::world;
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

fn check(role: &str, cases: &[(Answer, &str)]) {
    let world = world();
    let session = Session::of(&world);
    // Each table has a call that is refused: one with `Passes` alone would prove nothing.
    let anchor = (Refused, "gh api graphql -f query=x");
    let cases: Vec<(Answer, &str)> = cases.iter().copied().chain([anchor, (Passes, "git status")]).collect();
    session.with_role(role).check_commands(&cases);
}

#[test]
fn a_strangers_issue_is_read_by_no_other_spelling_of_its_path() {
    check(
        "code",
        &[
            (Refused, "gh api repos/acme/demo/issues/6/"),
            (Refused, "gh api repos/acme/demo/%69ssues/6"),
            (Refused, "gh api repos/acme/demo/issues/%36 --jq .body"),
            (Refused, "gh api repos/acme/demo/issues/6"),
        ],
    );
}

#[test]
fn another_repository_is_reached_by_no_other_way_to_name_it() {
    check(
        "code",
        &[
            (Refused, "gh api repos/{owner}/other/readme"),
            (Refused, "export GH_REPO=mallory/demo; gh issue view 5"),
            (Refused, "export GH_HOST=example.org && gh api repos/acme/demo/readme"),
            (Refused, "GH_REPO=mallory/demo; gh issue view 5"),
            (Refused, "gh issue view 5 --comments=true"),
        ],
    );
}

#[test]
fn a_label_or_a_name_in_a_body_is_read_like_one_in_a_field() {
    check(
        "code",
        &[
            (Refused, r#"gh api repos/acme/demo/issues/5/labels --input - <<< '{"labels":["ready-for-human"]}'"#),
            (Refused, "gh api repos/acme/demo/issues/5/labels --input - <<'E'\n[\"ready-for-h\\u0075man\"]\nE"),
            (Refused, "gh api repos/acme/demo/issues/5/comments -F body=@- <<< 'cc @alice'"),
            (Refused, r#"gh api repos/acme/demo/issues/5/comments --input - <<< '{"body":"cc @alice"}'"#),
            (Refused, "gh issue comment 5 --body-file - <<'E'\ncc @alice\nE"),
        ],
    );
}

#[test]
fn a_command_behind_another_is_read_like_one_alone() {
    check(
        "review",
        &[
            (Refused, "coproc git checkout $H"),
            (Refused, "setsid git checkout $H"),
            (Refused, "flock x git checkout $H"),
            (Refused, "timeout -s KILL 5 git checkout $H"),
            (Refused, "sudo -u a git checkout $H"),
        ],
    );
    check(
        "code",
        &[
            (Refused, "env -iS'gh pr merge 3'"),
            (Refused, "git subtree push --prefix=src origin main"),
            (Refused, "git filter-branch --tree-filter 'gh pr merge 3'"),
            (Refused, "echo 'gh pr merge 3' | bash \"$f\""),
            (Refused, "echo 'gh pr merge 3' | bash \"$_\""),
            (Refused, "echo 'gh pr merge 3' | sh \"$x\" -s"),
            // what a script is fed stays free
            (Passes, "echo y | bash \"$installer\""),
            (Passes, "cat data.json | bash \"$hook\""),
            (Passes, "bash \"$script\" one two"),
            (Passes, "export GH_REPO=acme/demo; gh issue view 5"),
            (Passes, "git subtree pull --prefix=src origin main"),
        ],
    );
}

#[test]
fn a_label_or_a_ref_in_a_file_is_read_like_one_in_the_call() {
    let world = world();
    let session = Session::of(&world);
    session.write(".pulsar-run/label", "ready-for-human\n");
    session.write(".pulsar-run/ref", "refs/pull/6/head");
    session.check_commands(&[
        (Refused, "gh api repos/acme/demo/issues/5/labels -F 'labels[]=@.pulsar-run/label'"),
        (Refused, "gh api -X GET repos/acme/demo/contents/a -F ref=@.pulsar-run/ref"),
        (Refused, "gh api graphql -f query=x"),
        (Passes, "git status"),
    ]);
}

/// #383: a task gets its place in the queue for the text that the guard read, so no other call of the line changes that text.
#[test]
fn a_queued_task_gets_no_text_that_was_not_judged() {
    let world = world();
    let issue = |number: u32, labels: &[&str]| {
        let labels: Vec<Value> = labels.iter().map(|name| json!({ "name": name })).collect();
        json!({"number": number, "node_id": "I_5", "title": "A task", "body": "Do something.\n\n## Acceptance checks\n\nIt works.",
               "state": "open", "labels": labels, "assignees": [], "user": {"login": "acme", "id": 1, "type": "User"}, "milestone": null})
    };
    world.github.answer("GET /repos/acme/demo/issues/5", 200, issue(5, &[]));
    world.github.answer("GET /repos/acme/demo/issues/7", 200, issue(7, &[]));
    let session = Session::of(&world);
    let good = "## Attack cases\n\n1. a write is refused\n";
    let bad = "**Attack cases:** a write is refused.\n";
    session.write("good.md", good);
    session.write("bad.md", bad);
    session.write("sub/good.md", bad);
    let new = "gh issue edit 5 -b '**Attack cases:** a write is refused.'";
    let queue = "gh issue edit 5 --add-label ready-for-agent";
    let cases = [
        format!("{new} && {queue}"),
        format!("{queue} && {new}"),
        format!("gh issue edit 5 --body-file bad.md && {queue}"),
        format!("{new} && gh api repos/acme/demo/issues/5/labels -f 'labels[]=ready-for-agent'"),
        format!("gh api -X PATCH repos/acme/demo/issues/5 -F body=@bad.md && {queue}"),
    ];
    let mut table: Vec<(Answer, &str)> = cases.iter().map(|command| (Refused, command.as_str())).collect();
    table.extend([
        (Passes, new),
        (Passes, queue),
        (Passes, "gh issue edit 5 --add-label note && gh issue edit 7 --add-label note"),
        (Passes, "env -C sub git status"),
    ]);
    session.with_role("code").check_commands(&table);

    world.github.answer("GET /repos/acme/demo/issues/5", 200, issue(5, &["ready-for-agent"]));
    session.check_commands(&[
        (Refused, "env -C sub gh issue edit 5 --body-file good.md"),
        (Refused, "env -Csub gh issue edit 5 --body-file good.md"),
        (Refused, "env --chdir=sub gh issue edit 5 --body-file good.md"),
        (Refused, "env -iC sub gh issue edit 5 --body-file good.md"),
        (Refused, "env -C sub bash -c 'gh issue edit 5 --body-file good.md'"),
        (Passes, "gh issue edit 5 --body-file good.md"),
        (Passes, "env -C sub git status"),
    ]);
}

/// #378: a command can write the file of a new issue after the guard read it. No session claims such a task.
#[test]
fn a_queued_task_whose_text_no_call_showed_is_not_claimed() {
    let world = world();
    let issue = |body: &str| {
        json!({"number": 5, "node_id": "I_5", "title": "A task", "body": body, "state": "open", "labels": [{"name": "ready-for-agent"}],
               "assignees": [], "user": {"login": "acme", "id": 1, "type": "User"}, "milestone": null})
    };
    let claim = "gh issue edit 5 --add-label in-progress";
    let by_api = "gh api repos/acme/demo/issues/5/labels -f 'labels[]=in-progress'";
    world.github.answer("GET /repos/acme/demo/issues/5", 200, issue("## Attack cases\n\nEach write is refused.\n"));
    let session = Session::of(&world).with_role("code");
    session.check_commands(&[(Refused, claim), (Refused, by_api), (Passes, "gh issue edit 5 --add-label note")]);
    world.github.answer("GET /repos/acme/demo/issues/5", 200, issue("## Attack cases\n\n1. a write is refused\n"));
    session.check_commands(&[(Passes, claim), (Passes, by_api), (Refused, "gh api graphql -f query=x")]);

    // A task of the agents has a text, and proves a line of a closed finish line.
    let goal = json!({"number": 3, "title": "Rust", "state": "open", "description": "## Done when\n- the list is sorted fast\n",
                      "creator": {"login": "acme", "id": 1, "type": "User"}});
    world.github.answer("GET /repos/acme/demo/milestones/3", 200, goal);
    let agents = |body: &str, label: &str| {
        let mut one = issue(body);
        one["labels"] = json!([{"name": "ready-for-agent"}, {"name": label}]);
        one["user"] = json!({"login": format!("{}[bot]", contract::github::APP), "id": 4242, "type": "Bot"});
        one["milestone"] = json!({"number": 3, "title": "Rust"});
        one
    };
    const CHORES: &str = "Small tasks of this milestone, in one pull request. Each part has its own acceptance checks, and all of them \
                          count.\n\n## #4: a chore\n\nProves: the list is sorted fast";
    let mut four = issue("Proves: the list is sorted fast");
    (four["title"], four["labels"]) = (json!("a chore"), json!([{"name": "chore"}]));
    world.github.answer("GET /repos/acme/demo/issues/4", 200, four);
    for (body, label, expected) in [
        ("Sort the list.", "bug", Refused),
        ("Sort the list.\n\nProves: the list is sorted fast", "bug", Passes),
        ("", "chores", Refused),
        // The label of the runner's chores task asks no less. That task proves its line with the texts of its parts.
        ("Small tasks of this milestone.", "chores", Refused),
        ("Small tasks of this milestone.\n\n## #4: a chore\n\nProves: the list is sorted fast", "chores", Refused),
        (CHORES, "chores", Passes),
    ] {
        world.github.answer("GET /repos/acme/demo/issues/5", 200, agents(body, label));
        session.check_commands(&[
            (expected, claim),
            (expected, by_api),
            (Passes, "gh issue edit 5 --add-label note"),
            (Refused, "gh api graphql -f query=x"),
        ]);
    }

    // #645: one proven part carries no other one.
    let head = CHORES.split("\n\n").next().expect("its sentence");
    for body in [
        format!("{CHORES}\n\n## #6: a new one\n\nPaint it."),
        format!("{CHORES}\n\nAlso paint it."),
        format!("{head}\n\nAlso paint it.{}", &CHORES[head.len()..]),
        format!("{CHORES}\n\n## Acceptance checks\n\nPaint it."),
        format!("{CHORES}\n\n## #4: a chore\n\nPaint it."),
    ] {
        for label in ["chores", "bug"] {
            world.github.answer("GET /repos/acme/demo/issues/5", 200, agents(&body, label));
            session.check_commands(&[(Refused, claim), (Refused, by_api), (Passes, "gh issue edit 5 --add-label note")]);
        }
    }
    // What the runner wrote passes, unless GitHub does not say what the part is.
    world.github.answer("GET /repos/acme/demo/issues/5", 200, agents(CHORES, "chores"));
    session.check_commands(&[(Passes, claim), (Refused, "gh api graphql -f query=x")]);
    world.github.answer("GET /repos/acme/demo/issues/4", 500, json!({"message": "down"}));
    session.check_commands(&[(Refused, claim), (Refused, by_api), (Passes, "gh issue edit 5 --add-label note")]);
}

/// The review of #210: a value in a word of its own, behind a long option, is not the program that runs.
#[test]
fn a_long_option_with_its_value_hides_no_program() {
    check(
        "review",
        &[
            (Refused, "nice --adjustment 5 git checkout $H"),
            (Refused, "nice --adjustment 5 git switch --detach $H"),
            (Refused, "xargs --max-args 1 git checkout $H"),
            (Refused, "xargs --max-procs 4 git checkout $H"),
            (Refused, "xargs --max-lines 1 git checkout $H"),
            (Refused, "xargs --max-chars 900 git checkout $H"),
            (Refused, "env time 5 git checkout $H"),
            (Refused, "nice --adj 5 git checkout $H"),
            (Refused, "xargs --delimiter , git checkout $H"),
            (Refused, "xargs --arg-file list git checkout $H"),
        ],
    );
    check(
        "code",
        &[
            (Refused, "nice --adjustment 5 gh foo bar"),
            (Refused, "xargs --max-args 1 gh foo bar"),
            (Refused, "xargs --max-procs 4 gh foo bar"),
            (Refused, "xargs --delimiter , gh foo bar"),
        ],
    );
}

/// The review of #234: the command can change a file or a variable before `gh` reads it, so a label of an issue that there is
/// already is written out.
#[test]
fn a_label_that_is_not_written_out_passes_no_rule() {
    let labels = "gh api repos/acme/demo/issues/5/labels";
    for role in ["code", "plan"] {
        let world = world();
        let session = Session::of(&world);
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
        let mut table: Vec<(Answer, &str)> = cases.iter().map(|command| (Refused, command.as_str())).collect();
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
