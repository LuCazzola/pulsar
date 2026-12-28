//! `pulsar loop` in a real session: the plan, the start, a kept try on GitHub, and the runner's word on a stop and a pause.
use contract::github::bot;
use contract::stage::{Stage, config};
use contract::{json_file, world};
use serde_json::{Value, json};

use crate::places::with_far;

const MINE: &str = "agents/pulsar/student/issue-5";
const PLAN: &str = "## Question\\nIs more better?\\n## Known\\nNo.\\n## Experiment\\nTry.\\n## Compared with\\nThe start.\\n## Yes when\\nabove 1\\n\
                    ## No when\\nbelow 1\\n## Loop\\n- Number: score, higher is better\\n- Command: sh eval.sh\\n- May change: model.txt\\n\
                    - Measured by: eval.sh\\n- Longest try: 5 seconds\\n- Ends after: 9 tries\\n- Smallest gain: 0.5\\n";

/// One session of the student: each command as the model types it, unless it starts with "in:", which a program of the
/// session runs. What each one said.
fn session(stage: &Stage, commands: &[String]) -> Vec<String> {
    session_of(stage, "demo-student", commands, || ())
}

/// The same in a run of `run`, whose session waits until `meanwhile` is done.
fn session_of(stage: &Stage, run: &str, commands: &[String], meanwhile: impl FnOnce()) -> Vec<String> {
    let call = |(at, command): (usize, &String)| match command.strip_prefix("in:") {
        Some(script) => {
            let name = format!("step{at}.sh");
            stage.world.write(&name, &format!("set -e\n{script}\n"));
            json!({"tool": "Bash", "input": {"command": format!("sh {}", stage.world.path(&name).display())}, "inside": true})
        }
        None => json!({"tool": "Bash", "input": {"command": command}}),
    };
    let calls: Vec<Value> = commands.iter().enumerate().map(call).collect();
    stage.world.plays("student", json!([{"until": "go", "calls": calls, "report": "Done.\nLeft: nothing."}]));
    let _ = std::fs::remove_file(stage.world.path("go"));
    let before = stage.world.sessions().len();
    let going = stage.world.start(&["run", run]);
    stage.world.wait_for("the session", || stage.world.sessions().len() > before);
    meanwhile();
    stage.world.write("go", "");
    let ran = going.end();
    let session = stage.world.sessions().pop().unwrap_or_else(|| panic!("no session: {ran:?}"));
    let done = session["calls"].as_array().expect("its calls");
    assert_eq!(done.len(), commands.len(), "{ran:?}");
    let said =
        |call: &Value| [&call["refusal"], &call["result"]["out"], &call["result"]["err"]].iter().filter_map(|text| text.as_str()).collect();
    done.iter().map(said).collect()
}

fn last_sent(stage: &Stage, method: &str, path: &str) -> String {
    let sent = stage.sent(method, path);
    sent.last().and_then(|body| body["body"].as_str()).unwrap_or_else(|| panic!("nothing sent to {path}: {sent:?}")).to_string()
}

#[test]
fn a_loop_keeps_a_better_try_on_the_branch_and_ends_by_a_stop_and_a_pause() {
    let stage = Stage::new(world!(&config()));
    stage.commit("main", "main", "eval.sh", "cat model.txt\n");
    stage.commit("main", "main", "model.txt", "1\n");
    stage.issue(5, bot(), &["in-progress"]);
    stage.comments(5, &[]);
    let claim = format!("in:git switch -q -c {MINE}");
    let go_on = format!("in:git switch -q -c {MINE} origin/{MINE}");

    let plan = format!("in:printf '{PLAN}' > .pulsar-run/plan.md");
    let said = session(&stage, &[claim, plan, "pulsar notebook 5 --plan .pulsar-run/plan.md".into()]);
    let plan = last_sent(&stage, "POST", "/issues/5/comments");
    assert!(plan.contains("Plan commit: `") && plan.contains("Measured files: `"), "{said:?} {plan}");

    stage.comments(5, &[(bot(), &plan)]);
    let claim = format!("in:git switch -q -c {MINE}");
    let said = session(&stage, &[claim, "pulsar loop 5 --start".into()]);
    assert!(said[1].contains("the start is 1"), "{said:?}");
    let start = last_sent(&stage, "PATCH", "/issues/comments/1");
    assert!(start.contains("| 0 | start | 1 |"), "{start}");

    stage.comments(5, &[(bot(), &plan), (bot(), &start)]);
    // A comment that the case sets has no address, so the program writes to comment 0.
    let said = session(&stage, &[go_on.clone(), "in:echo 2 > model.txt".into(), "pulsar loop 5 --try 'two'".into()]);
    assert!(said[2].contains("kept as"), "{said:?}");
    let kept = stage.tip(MINE);
    let table = last_sent(&stage, "PATCH", "/issues/comments/0");
    assert!(table.contains(&format!("| 1 | kept | 2 | 2 | {kept} | two |")), "{table}");

    stage.comments(5, &[(bot(), &plan), (bot(), &table)]);
    let state = stage.world.path("state");
    for (file, why) in [("stop/demo-student.json", "a stop"), ("paused/demo", "a pause")] {
        let file = state.join(file);
        let folder = file.parent().expect("a folder").display().to_string();
        let wish = format!("in:mkdir -p {folder}\necho '{{}}' > {}", file.display());
        let said = session(&stage, &[go_on.clone(), wish, "pulsar loop 5 --try 'more'".into()]);
        assert!(said[2].contains(&format!("the loop ended: {why}")), "{said:?}");
        let table = last_sent(&stage, "PATCH", "/issues/comments/0");
        assert!(table.contains(&format!("Ended: {why}")), "{table}");
        let _ = std::fs::remove_file(file);
    }
    assert_eq!(stage.tip(MINE), kept);
}

/// A loop reads the runner's word before each try, and pushes by itself. A text of the person waits meanwhile: the loop
/// goes on as before, and the next command that the model reads brings the text.
#[test]
fn a_loop_goes_on_while_a_text_of_the_person_waits() {
    let stage = Stage::new(world!(&config()));
    stage.world.constellation("solo", "agents = [\"student\"]\n");
    stage.world.sync();
    stage.commit("main", "main", "eval.sh", "cat model.txt\n");
    stage.commit("main", "main", "model.txt", "1\n");
    let open = stage.issue(5, bot(), &["in-progress"]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([open]));
    stage.comments(5, &[]);
    let claim = format!("in:git switch -q -c {MINE}");
    let go_on = format!("in:git switch -q -c {MINE} origin/{MINE}");
    let plan = format!("in:printf '{PLAN}' > .pulsar-run/plan.md");
    session(&stage, &[claim.clone(), plan, "pulsar notebook 5 --plan .pulsar-run/plan.md".into()]);
    let plan = last_sent(&stage, "POST", "/issues/5/comments");
    stage.comments(5, &[(bot(), &plan)]);
    session(&stage, &[claim, "pulsar loop 5 --start".into()]);
    let start = last_sent(&stage, "PATCH", "/issues/comments/1");
    stage.comments(5, &[(bot(), &plan), (bot(), &start)]);

    let tries = ["pulsar loop 5 --try 'two'", "pulsar record 5 --done 'Tried.' --left 'Nothing.'"];
    let commands = [go_on, "in:echo 2 > model.txt".into(), tries[0].into(), tries[1].into()];
    let said = session_of(&stage, "demo-solo", &commands, || {
        let ran = stage.world.pulsar(&["tell", "solo", "5", "try three next"]);
        assert_eq!(ran.code, Some(0), "{ran:?}");
    });
    assert!(said[2].contains("kept as") && !said[2].contains("try three next"), "{said:?}");
    assert!(said[3].contains("try three next"), "{said:?}");
}

/// Look at the jobs until the one that started last has ended and the runner told of it.
fn job_ends(stage: &Stage, jobs: usize) {
    let all = || {
        let folders = std::fs::read_dir(stage.world.path("state/jobs")).into_iter().flatten().flatten();
        let files = folders.map(|entry| entry.path().join("job.json")).filter(|path| path.is_file());
        let of_the_loop = |job: &Value| job["name"].as_str().is_some_and(|name| name.starts_with("loop of #5 ["));
        files.map(|path| json_file(&path)).filter(of_the_loop).collect::<Vec<_>>()
    };
    stage.world.wait_for("the end of the job", || {
        stage.world.pulsar(&["job-look"]);
        all().len() == jobs && all().iter().all(|job| job["told"] == true && job["state"] == "done")
    });
}

/// Each run of the loop is a job: a session starts it and ends, and a later one judges it. The stand-ins of the other
/// computer run the command of the plan on the commit of the job.
#[test]
fn a_loop_whose_runs_are_jobs_goes_on_over_sessions() {
    let stage = Stage::new(world!(&config()));
    with_far(&stage.world);
    stage.world.sync();
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    let place = ["place", "add", "far", "--project", "acme/demo", "--box", "podman", "--image", &image, "--ssh", "zofia@big"];
    let added = stage.world.at_terminal(&[&place[..], &["--folder", "~/jobs"]].concat(), "");
    assert_eq!(added.code, Some(0), "{}", added.out);
    stage.commit("main", "main", "eval.sh", "cat model.txt\n");
    stage.commit("main", "main", "model.txt", "1\n");
    stage.issue(5, bot(), &["in-progress"]);
    stage.comments(5, &[]);
    let claim = format!("in:git switch -q -c {MINE}");
    let go_on = format!("in:git switch -q -c {MINE} origin/{MINE}");

    let text = PLAN.replace("- Longest try: 5 seconds\\n", "- Longest try: 2 minutes\\n- Job: image small\\n");
    let write = format!("in:printf '{text}' > .pulsar-run/plan.md");
    session(&stage, &[claim.clone(), write, "pulsar notebook 5 --plan .pulsar-run/plan.md".into()]);
    let plan = last_sent(&stage, "POST", "/issues/5/comments");

    stage.comments(5, &[(bot(), &plan)]);
    let said = session(&stage, &[claim, "pulsar loop 5 --start".into()]);
    assert!(said[1].contains("the start: job j"), "{said:?}");
    job_ends(&stage, 1);
    // What the notebook holds now: the last text of the table.
    let table = |id: u64| last_sent(&stage, "PATCH", &format!("/issues/comments/{id}"));
    let judge = |table: &str| {
        stage.comments(5, &[(bot(), &plan), (bot(), table)]);
        session(&stage, &[go_on.clone(), "pulsar loop 5 --judge".into()])[1].clone()
    };
    let attempt = |table: &str, model: &str| {
        stage.comments(5, &[(bot(), &plan), (bot(), table)]);
        let change = format!("in:echo {model} > model.txt");
        session(&stage, &[go_on.clone(), change, format!("pulsar loop 5 --try 'to {model}'")])[2].clone()
    };
    // The notebook of a session that ended after its job started: the text before the one that names the job.
    let unnamed = |id: u64| {
        let sent = stage.sent("PATCH", &format!("/issues/comments/{id}"));
        let text = sent.iter().rev().nth(1).and_then(|body| body["body"].as_str()).expect("an earlier text").to_string();
        assert!(text.contains("| running job ~"), "{text}");
        text
    };
    let said = judge(&unnamed(1));
    assert!(said.contains("the start is 1"), "{said}");

    let said = attempt(&table(0), "3");
    assert!(said.contains("try 1: job j"), "{said}");
    let candidate = stage.tip(MINE);
    job_ends(&stage, 2);
    let said = judge(&unnamed(0));
    assert!(said.contains("try 1: 3. The repeat: job j"), "{said}");
    job_ends(&stage, 3);
    let said = judge(&unnamed(0));
    assert!(said.contains(&format!("kept as {candidate}")), "{said}");
    assert_eq!(stage.tip(MINE), candidate);

    // A worse try: its commit is on the branch while its job runs, and not after.
    attempt(&table(0), "2");
    assert_ne!(stage.tip(MINE), candidate);
    job_ends(&stage, 4);
    let said = judge(&table(0));
    assert!(said.contains("try 2: worse at 2"), "{said}");
    assert_eq!(stage.tip(MINE), candidate);
}
