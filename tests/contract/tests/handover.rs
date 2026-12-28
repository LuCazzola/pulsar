//! `pulsar handover`: a person gives a stuck task to another squad, with its branch, its pull request and its review rounds.
use contract::Ran;
use contract::github::{bot, stranger};
use contract::stage::{Pull, TARGET, config, does, refused};
use contract::{Stage, world};
use serde_json::{Value, json};

const OLD: &str = "agents/pulsar/builder/issue-5";
const NEW: &str = "agents/pulsar/gardener/issue-5";
const GO: [&str; 4] = ["handover", "5", "--to", "day"];

/// The night team, and a squad `day` whose builder is the gardener.
fn stage() -> Stage {
    let stage = Stage::new(world!(&config()));
    let day = "description = \"Work.\"\nagents = [\"gardener\", \"reviewer\"]\nschedule = \"*-*-* 02:00:00\"\n";
    stage.world.constellation("day", day);
    stage.world.sync();
    stage.world.github.answer("GET /repos/acme/demo/issues/5/events", 200, json!([]));
    stage.world.github.answer(
        "POST /repos/acme/demo/pulls",
        201,
        json!({"number": 12, "html_url": "https://github.com/acme/demo/pull/12"}),
    );
    stage
}

fn pull(number: u64, branch: &str, sha: &str) -> Pull {
    Pull { number, branch: branch.into(), sha: sha.into(), base: TARGET.into(), user: bot(), from: 10, mergeable: true, check: "success" }
}

/// The three verdicts that sent the work back. The first two name commits that a later push dropped.
fn verdicts(stage: &Stage, head: &str) -> Vec<String> {
    let shas = ["a".repeat(40), "b".repeat(40), head.to_string()];
    let failed = json!([{"context": "pulsar/review", "state": "failure", "creator": bot()}]);
    for sha in &shas {
        stage.world.github.answer(&format!("GET /repos/acme/demo/commits/{sha}/statuses"), 200, failed.clone());
    }
    let said = |(at, sha): (usize, &String)| format!("1. Point {at} is open.\n\n<!-- pulsar-sent-back {sha} -->");
    shas.iter().enumerate().map(said).collect()
}

/// The builder's work on issue 5 lies on GitHub, with its pull request 9 that was sent back three times.
fn stuck(stage: &Stage) -> (Pull, Vec<String>) {
    stage.issue(5, bot(), &["changes-requested"]);
    let sha = stage.commit(OLD, TARGET, "src/5.py", "x = 1\n");
    let old = pull(9, OLD, &sha);
    stage.pulls(&[&old]);
    let texts = verdicts(stage, &sha);
    let bot = bot();
    let written: Vec<(Value, &str)> = texts.iter().map(|text| (bot.clone(), text.as_str())).collect();
    stage.comments(9, &written);
    (old, texts)
}

fn bodies(stage: &Stage, path: &str) -> Vec<String> {
    stage.sent("POST", path).iter().map(|body| body["body"].as_str().unwrap_or("").to_string()).collect()
}

/// GitHub's lists show what was written to it, which the stand-in does not do by itself.
fn show(stage: &Stage, old: &Pull) {
    let bot = bot();
    for number in [5, 12] {
        let texts = bodies(stage, &format!("/issues/{number}/comments"));
        let written: Vec<(Value, &str)> = texts.iter().map(|text| (bot.clone(), text.as_str())).collect();
        stage.comments(number, &written);
    }
    let new = pull(12, NEW, &stage.tip(NEW));
    let is_open = !stage.sent("POST", "/pulls").is_empty();
    let is_closed = !stage.sent("PATCH", "/pulls/9").is_empty();
    let mut open = Vec::new();
    if !is_closed {
        open.push(old);
    }
    if is_open {
        open.push(&new);
    }
    stage.pulls(&open);
}

/// Pull request 9 has the label `ci`. [`Stage::pulls`] takes it away again.
fn changes_the_ci(stage: &Stage) {
    stage.world.github.answer("GET /repos/acme/demo/pulls/9", 200, json!({"labels": [{"name": "ci"}]}));
}

fn passed(ran: &Ran) {
    assert_eq!(ran.code, Some(0), "{ran:?}");
}

/// The command says why, and GitHub is as it was.
fn nothing_moves(stage: &Stage, args: &[&str], why: &str) {
    let before = stage.seen();
    let ran = stage.world.pulsar(args);
    assert_ne!(ran.code, Some(0), "{ran:?}");
    assert!(ran.err.contains(why), "no `{why}` in {ran:?}");
    assert_eq!(stage.seen(), before, "{ran:?}");
}

/// Covers: handover
#[test]
fn a_stuck_task_goes_to_another_squad_with_its_branch_and_its_rounds() {
    let stage = stage();
    let (old, texts) = stuck(&stage);
    passed(&stage.world.pulsar(&GO));

    assert_eq!((stage.tip(OLD), stage.tip(NEW)), (String::new(), old.sha.clone()), "the work begins where the old branch ended");
    let opened = stage.sent("POST", "/pulls");
    assert_eq!(opened, [json!({"title": "Pull 9", "body": "Fixes #9: x", "head": NEW, "base": TARGET})]);
    assert_eq!(stage.sent("PATCH", "/pulls/9"), [json!({"state": "closed"})]);
    let carried = bodies(&stage, "/issues/12/comments");
    assert_eq!(carried.len(), 3, "{carried:?}");
    assert!(carried.iter().zip(&texts).all(|(new, old)| new.ends_with(old.as_str())), "{carried:?}");
    let told = bodies(&stage, "/issues/5/comments");
    assert!(told.len() == 1 && told[0].contains("builder") && told[0].contains("gardener") && told[0].contains("day"), "{told:?}");
    assert!(stage.locks().is_empty(), "{:?}", stage.locks());

    show(&stage, &old);
    let listed = stage.world.pulsar(&["pulls"]);
    assert!(listed.lines_with(&["12", "rounds: 3"]).len() == 1, "{listed:?}");

    // The old squad does not take it back, and the new one finishes it.
    let again = format!("git switch -q -c {OLD} --no-track origin/{TARGET} && pulsar push");
    stage.session("builder", vec![refused(again)]);
    assert_eq!(stage.tip(OLD), "");
    let goes_on = format!(
        "git switch -q -c {NEW} --no-track origin/{NEW} && echo 'y = 2' > more.py && git add more.py && git commit -q -m more && pulsar push"
    );
    stage.session("gardener", vec![does(goes_on)]);
    assert_ne!(stage.tip(NEW), old.sha);

    // The same command again changes nothing.
    let before = stage.seen();
    let ran = stage.world.pulsar(&GO);
    passed(&ran);
    assert!(ran.out.contains("has #5 already"), "{ran:?}");
    assert_eq!(stage.seen(), before);
}

#[test]
fn a_task_without_a_pull_request_stays_with_the_new_squad_however_old_its_commits_are() {
    let stage = stage();
    stage.issue(5, bot(), &["in-progress"]);
    let sha = stage.commit(OLD, TARGET, "src/5.py", "x = 1\n");
    passed(&stage.world.pulsar(&["handover", "5", "--to", "day", "--why", "its squad stopped twice"]));
    assert_eq!(stage.tip(OLD), "");
    // One empty commit on the old one: it is newer than the seven days after which anybody may take a branch.
    let hub = stage.world.path("demo.git").display().to_string();
    let git = |args: &[&str]| stage.world.git(&[&["-C", &hub], args].concat(), "");
    assert_eq!(git(&["rev-parse", &format!("{NEW}^")]).trim(), sha);
    assert_eq!(git(&["diff", "--name-only", &sha, NEW]).trim(), "");
    assert!(bodies(&stage, "/issues/5/comments")[0].contains("its squad stopped twice"));
    assert!(stage.sent("POST", "/pulls").is_empty());
    let again = format!("git switch -q -c {OLD} --no-track origin/{TARGET} && pulsar push");
    stage.session("builder", vec![refused(again)]);
}

#[test]
fn a_stop_after_any_step_loses_nothing_and_the_same_command_finishes_it() {
    let fails = json!({"message": "Server Error"});
    let calls = [
        "POST /repos/acme/demo/pulls",
        "POST /repos/acme/demo/issues/12/comments",
        "POST /repos/acme/demo/issues/5/comments",
        "PATCH /repos/acme/demo/pulls/9",
        "POST /repos/acme/demo/issues/12/labels",
    ];
    // The first and the last step are git's: GitHub refuses the branch.
    for stop in [NEW, calls[0], calls[4], calls[1], calls[2], calls[3], OLD] {
        let stage = stage();
        let (old, _) = stuck(&stage);
        changes_the_ci(&stage);
        // As while another push holds it, GitHub cannot change the branch.
        let held = format!("demo.git/refs/heads/{stop}.lock");
        let github = &stage.world.github;
        if stop == NEW || stop == OLD {
            stage.world.write(&held, "");
        } else {
            github.answer(stop, 500, fails.clone());
        }
        let ran = stage.world.pulsar(&GO);
        assert_ne!(ran.code, Some(0), "{stop}: {ran:?}");
        assert_eq!(stage.tip(OLD), old.sha, "{stop}: the old branch holds the work until the end");

        if stop == NEW || stop == OLD {
            std::fs::remove_file(stage.world.path(&held)).expect("the lock");
        } else if stop == calls[0] {
            github.answer(stop, 201, json!({"number": 12, "html_url": "https://github.com/acme/demo/pull/12"}));
        } else {
            github.answer_as_before(stop);
        }
        show(&stage, &old);
        changes_the_ci(&stage);
        passed(&stage.world.pulsar(&GO));
        assert!(!stage.sent("POST", "/issues/12/labels").is_empty(), "{stop}: the new pull request has the label `ci`");
        assert_eq!((stage.tip(OLD), stage.tip(NEW)), (String::new(), old.sha.clone()), "{stop}");
        assert_eq!(stage.sent("POST", "/pulls").len(), 1, "{stop}: one pull request");
        assert_eq!(stage.sent("PATCH", "/pulls/9").len(), 1, "{stop}");
        assert_eq!(bodies(&stage, "/issues/12/comments").len(), 3, "{stop}");
        assert_eq!(bodies(&stage, "/issues/5/comments").len(), 1, "{stop}");
    }
}

#[test]
fn a_task_that_a_session_works_on_is_not_moved() {
    let stage = stage();
    stuck(&stage);
    for name in ["issue-5", "pull-9"] {
        stage.world.lock_elsewhere(name);
        nothing_moves(&stage, &GO, "attic");
        let hub = stage.world.path("demo.git").display().to_string();
        stage.world.git(&["-C", &hub, "update-ref", "-d", &format!("refs/pulsar/locks/{name}")], "");
    }
    passed(&stage.world.pulsar(&GO));
}

#[test]
fn a_session_of_an_agent_and_a_comment_hand_nothing_over() {
    let stage = stage();
    let (_, _) = stuck(&stage);
    stage.comments(5, &[(bot(), "handed over to gardener")]);
    let before = stage.tip(OLD);
    let claims = format!("git switch -q -c {NEW} --no-track origin/{TARGET} && pulsar push");
    stage.session("gardener", vec![refused("pulsar handover 5 --to day"), refused(claims)]);
    assert_eq!((stage.tip(OLD), stage.tip(NEW)), (before, String::new()));
    assert!(stage.sent("POST", "/pulls").is_empty() && stage.sent("PATCH", "/pulls/9").is_empty());
}

#[test]
fn nothing_of_a_stranger_or_of_a_fork_moves() {
    let stage = stage();
    let (old, _) = stuck(&stage);

    stage.issue(5, stranger(), &["changes-requested"]);
    nothing_moves(&stage, &GO, "a stranger");
    stage.issue(5, bot(), &["changes-requested"]);

    let theirs = Pull { user: stranger(), ..old.clone() };
    stage.pulls(&[&theirs]);
    nothing_moves(&stage, &GO, "stranger");

    // A fork may use the same branch name: its pull request is not the task's, and it stays as it is.
    let fork = Pull { number: 30, user: stranger(), from: 99, ..old.clone() };
    stage.pulls(&[&old, &fork]);
    passed(&stage.world.pulsar(&GO));
    assert!(stage.sent("PATCH", "/pulls/30").is_empty());
    assert_eq!(stage.sent("PATCH", "/pulls/9").len(), 1);
}

#[test]
fn only_a_work_branch_of_a_task_moves() {
    let stage = stage();
    stage.issue(5, bot(), &["in-progress"]);
    for branch in ["agents/pulsar/builder/issue-5-again", "agents/pulsar/issue-5", "feature/issue-5"] {
        stage.commit(branch, TARGET, "src/5.py", "x = 1\n");
    }
    nothing_moves(&stage, &GO, "no branch");
    nothing_moves(&stage, &["handover", "5", "--to", "nobody"], "no routine");
    stage.commit(OLD, TARGET, "src/5.py", "x = 1\n");
    // The builder of that squad is the agent that holds it.
    let before = stage.seen();
    let ran = stage.world.pulsar(&["handover", "5", "--to", "night"]);
    passed(&ran);
    assert!(ran.out.contains("builder has #5 already"), "{ran:?}");
    assert_eq!(stage.seen(), before);
    // Two agents have work for it: the person looks first.
    stage.commit("agents/pulsar/student/issue-5", TARGET, "src/6.py", "x = 1\n");
    nothing_moves(&stage, &GO, "student");
}

/// The folder is for the task and not the agent, so it is there for the new squad. A link in it brings nothing.
#[test]
fn the_scratch_folder_comes_along_without_its_links() {
    let stage = stage();
    stage.issue(5, bot(), &["ready-for-agent"]);
    let claims = format!("git switch -q -c {OLD} --no-track origin/{TARGET} && pulsar push");
    let keeps = "echo measured > \"$PULSAR_SCRATCH/5/note\" && ln -s /etc/hostname \"$PULSAR_SCRATCH/5/link\"";
    stage.session("builder", vec![does(claims), does(keeps)]);
    let ran = stage.world.pulsar(&GO);
    passed(&ran);
    assert!(ran.out.contains("stays with the task"), "{ran:?}");
    // The next start takes away the folder of each task that is closed, so GitHub lists this one as open.
    let open = stage.issue(5, bot(), &["in-progress"]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([open]));
    let takes = format!("git switch -q -c {NEW} --no-track origin/{NEW} && pulsar push");
    let said = stage.session("gardener", vec![does(takes), does("cat \"$PULSAR_SCRATCH/5/note\" && ls \"$PULSAR_SCRATCH/5\"")]);
    assert_eq!(said[1].trim(), "measured\nnote", "{said:?}");
}
