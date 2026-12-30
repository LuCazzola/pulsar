//! The way that passes: from the claim of an issue to the merge of the commit that the reviewer read.
use contract::github::{bot, owner, stranger};
use contract::stage::{Pull, TARGET, config, does, refused};
use contract::{Stage, world};
use serde_json::json;

#[test]
fn an_issue_goes_from_its_claim_to_its_merge() {
    let stage = Stage::new(world!(&config()));
    stage.issue(5, bot(), &["ready-for-agent"]);
    let mine = "agents/pulsar/builder/issue-5";
    let body = "Fixes #5: the list\n\nFor the person: The list opens faster.\n\nNo effect claimed: a rename.";
    let claims = format!("git switch -q -c {mine} --no-track origin/{TARGET} && pulsar push");
    let works = "echo 'x = 1' > list.py && git add list.py && git commit -q -m list && pulsar push";
    let said = stage.session(
        "builder",
        vec![
            does(claims),
            does("git ls-remote origin"),
            does(works),
            stage.file(".pulsar-run/pr.md", body),
            does("pulsar pull --title 'The list' --body .pulsar-run/pr.md"),
            does("git rev-parse HEAD"),
        ],
    );
    let sha = said[5].trim().to_string();
    let target = stage.tip(TARGET);
    assert!(said[1].contains(&format!("{target}\trefs/heads/{mine}")), "a claim is there before any work: {}", said[1]);
    assert!(said[1].contains("refs/pulsar/locks/"), "a claim holds the issue for other computers: {}", said[1]);
    assert!(sha != target && stage.tip(mine) == sha && stage.locks().is_empty(), "{:?}", stage.refs());
    assert_eq!(stage.sent("POST", "/pulls"), [json!({"title": "The list", "body": body, "head": mine, "base": TARGET})]);

    // GitHub opened it, and its check passed.
    stage.issue(5, bot(), &["in-review"]);
    let pull = Pull {
        number: 9,
        branch: mine.into(),
        sha: sha.clone(),
        base: TARGET.into(),
        user: bot(),
        from: 10,
        mergeable: true,
        check: "success",
    };
    stage.pulls(&[&pull]);
    let approves = "pulsar verdict 9 --approve --text .pulsar-run/say.md";
    stage
        .session("reviewer", vec![stage.reads(&sha), stage.file(".pulsar-run/say.md", "I ran the checks: 41 tests pass."), does(approves)]);
    assert_eq!(stage.sent("POST", "/issues/9/comments").len(), 1, "the reviewer says what they checked");
    let status = stage.sent("POST", &format!("/statuses/{sha}"));
    assert_eq!(status.iter().map(|one| &one["state"]).collect::<Vec<_>>(), ["success"]);
    let merges = stage.sent("PUT", "/pulls/9/merge");
    assert_eq!(merges.iter().map(|one| &one["sha"]).collect::<Vec<_>>(), [&json!(sha)], "one merge, of the commit that was read");
    assert_eq!(stage.tip(mine), "", "the merged branch is still there");
}

/// What a session puts into the scratch folder of its task is there for the next one, also for another agent. A link there
/// brings nothing with it, and git sees nothing of the folder.
#[test]
fn the_next_session_on_a_task_finds_its_scratch_folder() {
    let stage = Stage::new(world!(&config()));
    stage.issue(5, bot(), &["ready-for-agent"]);
    stage.world.github.answer("GET /repos/acme/demo/issues/5/events", 200, json!([]));
    let mine = "agents/pulsar/builder/issue-5";
    let claims = format!("git switch -q -c {mine} --no-track origin/{TARGET} && pulsar push");
    let works = "echo 'x = 1' > list.py && git add list.py && git commit -q -m list && pulsar push";
    let keeps = "echo measured > \"$PULSAR_SCRATCH/5/note\" && ln -s /etc/hostname \"$PULSAR_SCRATCH/5/link\" && git status --porcelain";
    let said = stage.session("builder", vec![does(claims), does(keeps), does(works), does("git rev-parse HEAD")]);
    assert!(said[0].contains("The scratch folder of #5 is ") && said[0].contains("0 kB of 2.0 GB. It is empty"), "{}", said[0]);
    assert_eq!(said[1].trim(), "", "git sees the folder");
    let sha = said[3].trim().to_string();

    let open = stage.issue(5, bot(), &["in-review"]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([open]));
    let pull = Pull {
        number: 9,
        branch: mine.into(),
        sha: sha.clone(),
        base: TARGET.into(),
        user: bot(),
        from: 10,
        mergeable: true,
        check: "success",
    };
    stage.pulls(&[&pull]);
    let finds = does("cat \"$PULSAR_SCRATCH/5/note\" && ls \"$PULSAR_SCRATCH/5\"");
    let said = stage.session("reviewer", vec![stage.reads(&sha), finds]);
    assert_eq!(said[1].trim(), "measured\nnote");

    // The task is closed, so the next start takes the folder away.
    let kept = stage.world.path("state/scratch/demo/5");
    assert!(kept.join("note").is_file(), "{}", kept.display());
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([]));
    stage.pulls(&[]);
    stage.session("builder", vec![does("true")]);
    assert!(!kept.exists(), "the folder of a closed task stays");
}

/// A folder that is not kept is said in the record, and never in the place of the report's first line: it says why a session
/// could not work.
#[test]
fn a_blocked_session_says_why_also_when_its_folder_is_not_kept() {
    let stage = Stage::new(world!(&config().replace("[limits]\n", "[limits]\nscratch_gb = 0.000001\n")));
    stage.issue(5, bot(), &["ready-for-agent"]);
    stage.world.github.answer("GET /repos/acme/demo/issues/5/events", 200, json!([]));
    let claims = format!("git switch -q -c agents/pulsar/builder/issue-5 --no-track origin/{TARGET} && pulsar push");
    let fills = "head -c 2000 /dev/zero > \"$PULSAR_SCRATCH/5/large\"";
    let call = |command: &str| json!({"tool": "Bash", "input": {"command": command}});
    stage.world.plays("builder", json!([{"calls": [call(&claims), call(fills)], "report": "blocked: gh has no login."}]));
    let ran = stage.world.pulsar(&["run", "demo-builder"]);
    let record = stage.world.runs("demo-builder").pop().expect("a record");
    let summary = record["summary"].as_str().expect("a summary");
    assert!(summary.starts_with("blocked: gh has no login.\n"), "{summary}\n{ran:?}");
    assert!(summary.contains("\nscratch folder of #5: It holds 2 kB"), "{summary}");
}

/// The record of a run has a part of a long report only. The lines of the folders are not in that cut.
#[test]
fn a_long_report_leaves_the_line_of_the_folder_in_the_record() {
    let stage = Stage::new(world!(&config().replace("[limits]\n", "[limits]\nscratch_gb = 0.000001\n")));
    stage.issue(5, bot(), &["ready-for-agent"]);
    stage.world.github.answer("GET /repos/acme/demo/issues/5/events", 200, json!([]));
    let claims = format!("git switch -q -c agents/pulsar/builder/issue-5 --no-track origin/{TARGET} && pulsar push");
    let fills = "head -c 2000 /dev/zero > \"$PULSAR_SCRATCH/5/large\"";
    let call = |command: &str| json!({"tool": "Bash", "input": {"command": command}});
    let report = format!("Built the list of #5.\n{}\nLeft: nothing.", "The checks pass on the new head. ".repeat(18));
    stage.world.plays("builder", json!([{"calls": [call(&claims), call(fills)], "report": report}]));
    let ran = stage.world.pulsar(&["run", "demo-builder"]);
    let record = stage.world.runs("demo-builder").pop().expect("a record");
    let summary = record["summary"].as_str().expect("a summary");
    assert!(summary.starts_with("Built the list of #5.\n"), "{summary}\n{ran:?}");
    assert!(summary.contains("\nscratch folder of #5: It holds 2 kB"), "{summary}");
}

/// In the first half of its time a session takes a next task. The one before needs its pull request first, and the branch of a
/// rework has one already.
#[test]
fn a_next_task_waits_for_the_pull_request_of_the_one_before() {
    let stage = Stage::new(world!(&config()));
    for number in [5, 6, 8] {
        stage.issue(number, bot(), &["ready-for-agent"]);
    }
    let new = |number: u32| format!("git switch -q -c agents/pulsar/builder/issue-{number} --no-track origin/{TARGET}");
    let claims = |number: u32| format!("{} && pulsar push", new(number));
    stage.session("builder", vec![does(claims(5)), refused(new(6))]);
    let call = stage.world.sessions().pop().expect("a session")["calls"][1].clone();
    assert!(call["refusal"].as_str().is_some_and(|why| why.contains("#5 has no pull request yet")), "{call:#}");

    let rework = stage.work(7);
    stage.issue(7, bot(), &["changes-requested"]);
    stage.pulls(&[&rework]);
    let goes_on = format!("git switch -q -c {0} --no-track origin/{0}", rework.branch);
    let pushes = "echo 'x = 2' > list.py && git add list.py && git commit -q -m list && pulsar push";
    stage.session("builder", vec![does(goes_on), does(pushes), does(new(8))]);
}

/// Each form of a push, in one session: what it says, what reaches GitHub, and what stays in the folder of the requests.
#[test]
fn each_form_of_a_push_says_and_does_what_it_should() {
    let stage = Stage::new(world!(&config()));
    let branch = "agents/pulsar/builder/first";
    let forms = stage.script(&format!(
        r#"push() {{
  echo "== push $*"
  pulsar push "$@" 2>&1 && echo passed || echo refused
  known=$(git rev-parse -q --verify origin/{branch})
  there=$(git ls-remote origin refs/heads/{branch} | cut -f1)
  [ "$known" = "$there" ] && echo 'origin is known as it is'
  [ "$there" = "$(git rev-parse -q --verify {branch})" ] && echo 'origin has the branch'
  ls .pulsar-run/asks
}}
git switch -q --no-track -c {branch} origin/{TARGET}
push --dry-run
push
echo 1 > first.txt && git add first.txt && git commit -q -m one
push --dry-run
push
push {branch}
git commit -q --amend -m another
push
push --force
push agents/pulsar/builder/nowhere
push --dry-run agents/pulsar/builder/nowhere
git switch -q --detach
push
"#
    ));
    let said = stage.session("builder", vec![does(forms)]);
    let commit = regex::Regex::new("[0-9a-f]{10,40}").expect("a pattern");
    let said = commit.replace_all(&said[0].replace("first", "<name>"), "<commit>").into_owned();

    let went: Vec<(&str, &str)> = said.split("== ").skip(1).filter_map(|one| one.split_once('\n')).collect();
    let (known, whole) = ("origin is known as it is", "origin has the branch");
    let wanted: [(&str, &[&str]); 10] = [
        ("push --dry-run", &["could go to GitHub", "passed", known]),
        ("push", &["is at <commit> on GitHub", "passed", known, whole]),
        ("push --dry-run", &["could go to GitHub", "passed", known]),
        ("push", &["is at <commit> on GitHub", "passed", known, whole]),
        ("push agents/pulsar/builder/<name>", &["is at <commit> on GitHub", "passed", known, whole]),
        ("push", &["use `pulsar push --force`", "refused", known]),
        ("push --force", &["is at <commit> on GitHub", "passed", known, whole]),
        ("push agents/pulsar/builder/nowhere", &["there is no branch agents/pulsar/builder/nowhere here", "refused", known, whole]),
        ("push --dry-run agents/pulsar/builder/nowhere", &["could go to GitHub", "passed", known, whole]),
        ("push", &["no branch is checked out here: write `pulsar push <branch>`", "refused", known, whole]),
    ];
    assert_eq!(went.len(), wanted.len(), "{said}");
    for ((form, said), (wanted, lines)) in went.iter().zip(wanted) {
        // One line for each, so nothing is left in the folder of the requests.
        assert_eq!((form.trim_end(), said.lines().count()), (wanted, lines.len()), "{said}");
        assert!(said.lines().zip(lines).all(|(line, wanted)| line.contains(wanted)), "{form}: {said}");
    }
}

/// The runner writes `Unblocked:` when it frees an issue. That ends the block: a person who holds the issue again by hand
/// names no blocker, and it stays held. A new line about blockers counts again, and a stranger's `Unblocked:` is nothing.
#[test]
fn a_block_that_a_person_sets_again_by_hand_is_not_released() {
    let stage = Stage::new(world!(&config()));
    let held: Vec<_> = (5..=7).map(|number| stage.issue(number, bot(), &["blocked"])).collect();
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!(held));
    let mut blocker = stage.issue(1, bot(), &[]);
    blocker["state"] = json!("closed");
    stage.world.github.answer("GET /repos/acme/demo/issues/1", 200, blocker);
    let (waits, freed) = ("Blocked by #1. Was: ready-for-agent.", "Unblocked: #1 closed.");
    stage.comments(5, &[(bot(), waits), (bot(), freed), (owner(), "Hold this one for now.")]);
    stage.comments(6, &[(bot(), waits), (bot(), freed), (owner(), waits)]);
    stage.comments(7, &[(bot(), waits), (stranger(), freed)]);
    let ran = stage.world.pulsar(&["unblock"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let moved = |number: u64| stage.sent("PATCH", &format!("/issues/{number}")).len();
    assert_eq!((moved(5), moved(6), moved(7)), (0, 1, 1), "{ran:?}");
}

/// A blocked issue whose blocker cannot be read is named with the reason. One that waits for an open issue or a job is not.
#[test]
fn unblock_names_each_blocked_issue_whose_blocker_it_cannot_read() {
    let stage = Stage::new(world!(&config()));
    let held: Vec<_> = (5..=9).map(|number| stage.issue(number, bot(), &["blocked"])).collect();
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!(held));
    stage.world.github.answer("GET /repos/acme/demo/issues/1", 200, stage.issue(1, bot(), &[]));
    let (waits, freed) = ("Blocked by #1. Was: ready-for-agent.", "Unblocked: #1 closed.");
    stage.comments(5, &[(owner(), "- **Blocked by:** #1")]);
    stage.comments(6, &[(bot(), waits), (bot(), freed), (owner(), "Hold this one for now.")]);
    stage.comments(7, &[(stranger(), waits)]);
    stage.comments(8, &[(bot(), waits)]);
    stage.comments(9, &[(bot(), "Blocked by job ab12. Was: in-progress.")]);
    let ran = stage.world.pulsar(&["unblock"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let named: Vec<&str> = ran.out.lines().filter(|line| line.contains("stays blocked")).collect();
    assert_eq!(named.len(), 3, "{ran:?}");
    for (line, number) in named.iter().zip(5..) {
        assert!(line.contains(&format!("#{number} ")) && line.contains("Blocked by #<n>. Was: ready-for-agent."), "{line}");
    }
    assert!((5..=9).all(|number| stage.sent("PATCH", &format!("/issues/{number}")).is_empty()), "{ran:?}");
}

/// The reviewer takes only a commit without a decision. So work that was sent back does not go to review as it is, and an
/// answer in words brings an empty commit, which the reviewer then takes.
#[test]
fn work_that_was_sent_back_goes_to_review_again_with_a_new_commit_only() {
    let stage = Stage::new(world!(&config()));
    let pull = stage.work(5);
    stage.pulls(&[&pull]);
    let sends_back = "pulsar verdict 5 --send-back --text .pulsar-run/say.md";
    // The pull request merges cleanly, so no reason spares it its round.
    let spared = format!("{sends_back} --reason conflict");
    let said = [stage.reads(&pull.sha), stage.file(".pulsar-run/say.md", "The list is empty."), refused(spared), does(sends_back)];
    stage.session("reviewer", said.into());
    // The fake GitHub does not list what was posted, so the case hands it back.
    let posted = stage.world.github.requests().into_iter();
    let mut posted = posted.filter(|call| call.method == "POST" && call.path == "/repos/acme/demo/issues/5/comments");
    let verdict = posted.next_back().expect("its comment").body;
    stage.comments(5, &[(bot(), verdict["body"].as_str().expect("its text"))]);
    let read = stage.session("builder", vec![does("pulsar pulls")]);
    assert!(read[0].contains("review: failure, rounds: 1, checks"), "the builder counts by hand: {}", read[0]);

    let open = stage.issue(5, bot(), &["changes-requested"]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([open]));
    let moves = ["gh api repos/acme/demo/issues/5/labels -f 'labels[]=in-review'", "gh issue edit 5 --add-label in-review"];
    let branch = &pull.branch;
    let answers = format!("git switch -q -c {branch} origin/{branch} && git commit -q --allow-empty -m 'The list is right' && pulsar push");
    stage.session("builder", vec![refused(moves[0]), refused(moves[1]), does(answers)]);
    let next = stage.tip(branch);
    assert_ne!(next, pull.sha, "the empty commit is not on GitHub");

    // GitHub shows the new commit as the head.
    stage.pulls(&[&Pull { sha: next.clone(), ..pull }]);
    let said = stage.session("builder", vec![does(moves[0]), does("pulsar pulls")]);
    let line = format!("#5     an agent's, review: none, checks: success, head {next}");
    assert!(said[1].contains(&line), "nobody would review it: {}", said[1]);
}

/// Covers: `board`
#[test]
fn a_planner_sees_the_board_and_a_builder_does_not() {
    let stage = Stage::new(world!(&config()));
    let open = stage.issue(5, bot(), &["ready-for-agent"]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([open]));
    stage.world.github.answer("GET /repos/acme/demo/milestones", 200, json!([]));
    stage.world.github.answer("GET /repos/acme/demo/git/matching-refs/heads/agents/pulsar/", 200, json!([]));
    stage.pulls(&[]);
    let read = stage.session("planner", vec![does("pulsar board"), does("pulsar board --json")]);
    assert!(read[0].contains("#5 [ready-for-agent]") && !read[0].contains("NOT COMPLETE"), "{}", read[0]);
    assert!(read[1].contains("\"number\": 5"), "{}", read[1]);
    assert!(read[0].contains("Who struggles") && read[0].contains("are not told to a session"), "{}", read[0]);
    // Nothing of this computer: no folder, and no name of the constellation that has the agents.
    let folder = stage.world.path("").display().to_string();
    for said in &read {
        assert!(!said.contains(folder.trim_end_matches('/')) && !said.contains("night"), "{said}");
    }
    let refused = stage.session("builder", vec![does("pulsar board 2>&1 || true")]);
    assert!(refused[0].contains("is for a person and for a planner session") && !refused[0].contains("#5 ["), "{}", refused[0]);
}

#[test]
fn a_session_finds_a_line_in_the_log_of_a_run_that_passed() {
    let stage = Stage::new(world!(&config()));
    let run = json!({"id": 5, "event": "push", "status": "completed", "conclusion": "success", "path": ".github/workflows/tests.yml",
                     "head_branch": "main", "head_sha": "a", "created_at": "2026-12-24T01:00:00Z", "actor": owner(), "repository": {"id": 10},
                     "head_repository": {"id": 10}});
    let github = &stage.world.github;
    github.answer("GET /repos/acme/demo/actions/runs/5", 200, run);
    github.answer(
        "GET /repos/acme/demo/actions/runs/5/jobs",
        200,
        json!({"total_count": 1, "jobs": [{"id": 7, "name": "gate", "status": "completed", "conclusion": "success"}]}),
    );
    github.answer("GET /repos/acme/demo/actions/jobs/7/logs", 200, json!("the page draws in 0.4 s"));
    let said = stage.session(
        "builder",
        vec![does("pulsar runs --log 5 --find 'PAGE draws'"), does("pulsar runs --log 5"), refused("pulsar runs --find draws")],
    );
    assert!(said[0].contains("=== gate") && said[0].contains("0.4 s"), "{}", said[0]);
    assert!(said[1].contains("--find"), "{}", said[1]);
}
