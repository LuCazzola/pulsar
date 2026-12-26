//! What the Python tests of teams, the notebook and the jobs page expect, and no other case here asked (#226).
use std::fs;
use std::os::unix::fs::PermissionsExt;

use contract::github::{bot, owner};
use contract::stage::{Stage, config};
use contract::world::{ACME, CONFIG, World};
use contract::{json_file, world};
use serde_json::{Value, json};

// --- a team --------------------------------------------------------------------

/// The words of a project for an agent can carry a front matter. It sets nothing.
#[test]
fn the_front_matter_of_the_notes_gives_no_right() {
    let world = world!().with_reporter();
    let notes = "---\ncan: review\nmodel: evil\neffort: max\nmax_minutes: 900\n---\nThe store comes first.\n";
    world.merge(ACME, &[(".skills/pulsar/notes/reporter.md", notes)]);
    world.sync();
    let read = "cat ../texts/*.md ../*.md 2>/dev/null; cat ../session.json";
    world.plays("reporter", json!([{"calls": [{"tool": "Bash", "input": {"command": read}, "inside": true}], "report": "Done."}]));
    let ran = world.pulsar(&["run", "demo-reporter"]);
    let session = world.sessions().pop().unwrap_or_else(|| panic!("no session: {ran:?}"));
    let read = session["calls"][0]["result"]["out"].as_str().expect("what it read");
    let prompt = session["prompt"].as_str().expect("its prompt");
    assert!(
        read.contains("The store comes first.") || prompt.contains("The store comes first."),
        "the notes are not read: {read}\n{prompt}"
    );
    let args: Vec<&str> = session["args"].as_array().expect("its words").iter().filter_map(Value::as_str).collect();
    let model = args.iter().position(|word| *word == "--model").map(|at| args[at + 1]);
    assert_eq!((model, &session["env"]["PULSAR_CAN"]), (Some("opus"), &json!("code")), "{args:?}");
    assert!(!args.contains(&"max"), "{args:?}");
}

/// A colleague's team: one agent, and one constellation that runs it.
fn team() -> Value {
    json!({"pulsar_team": 1, "agents": {"tester": {"can": "code", "model": "opus", "effort": "high", "max_minutes": "60", "max_tasks": "2", "text": "You test."}},
           "constellations": {"tests": {"agents": ["tester"], "usual_schedule": "*-*-* 04:00:00"}}})
}

#[test]
fn an_agent_session_and_an_address_give_no_team() {
    let mut world = world!().with_reporter();
    world.sync();
    world.write("team.json", &team().to_string());
    let file = world.path("team.json").display().to_string();
    let ran = world.at_terminal(&["team", "take", "https://evil.example/team.json"], "y\n");
    assert!(ran.code != Some(0) && ran.out.contains("never from an address"), "{ran:?}");
    for given in ["not json", "[]"] {
        world.write("wrong.json", given);
        let ran = world.at_terminal(&["team", "take", &world.path("wrong.json").display().to_string()], "y\n");
        assert!(
            ran.code != Some(0)
                && (ran.out.contains("nothing changed") || ran.out.contains("is no team file"))
                && !ran.out.contains("Use this"),
            "{given}: {ran:?}"
        );
    }
    world.set("PULSAR_CAN", "code");
    let saved = world.path("saved.json").display().to_string();
    for args in [["team", "take", file.as_str()], ["team", "save", saved.as_str()]] {
        let ran = world.at_terminal(&args, "y\n");
        assert!(ran.code != Some(0) && ran.out.contains("the owner's"), "{args:?}: {ran:?}");
    }
    assert!(!world.path("config/agents/tester.md").exists() && !world.path("saved.json").exists());
}

#[test]
fn a_taken_constellation_that_has_a_time_here_is_switched_off() {
    let world = world!().with_reporter();
    world.write("config/demo.toml", "[constellations.tests]\nschedule = \"*-*-* 05:00:00\"\n");
    world.sync();
    world.write("team.json", &team().to_string());
    let ran = world.at_terminal(&["team", "take", &world.path("team.json").display().to_string()], "y\n");
    assert!(ran.code == Some(0) && ran.out.contains("The taken one is switched off there"), "{ran:?}");
    let here = fs::read_to_string(world.path("config/demo.toml")).expect("the person's settings");
    assert!(here.contains("enabled = false"), "{here}");
    let told = world.systemctl();
    let last = told.iter().rfind(|call| call.contains("pulsar-demo-tests.timer"));
    assert!(!last.is_some_and(|call| call.contains(" enable")), "{told:?}");
}

#[test]
fn a_new_time_zone_needs_a_yes_and_an_old_one_no_question() {
    let zone = |name: &str| CONFIG.replace("Europe/Rome", name);
    let world = world!().with_reporter();
    let accept = || {
        let ran = world.at_terminal(&["accept"], "y\n");
        assert_eq!(ran.code, Some(0), "{ran:?}");
    };
    accept();
    let file = world.path("state/setup/demo.accepted.json");
    let mut before = json_file(&file);
    // As a version from before 0.3.19 wrote it: without the time zone.
    before.as_object_mut().expect("a table").remove("timezone");
    let says = || {
        let ran = world.pulsar(&["sync"]);
        format!("{}{}", ran.out, ran.err)
    };
    let new = "schedule.timezone: \"Europe/Rome\" -> \"Asia/Tokyo\"";
    let kept = fs::read_to_string(&file).expect("what was accepted");
    world.merge(ACME, &[(".skills/pulsar/config.toml", &zone("Asia/Tokyo"))]);
    for accepted in [kept, before.to_string()] {
        world.write("state/setup/demo.accepted.json", &accepted);
        let said = says();
        assert!(said.contains(new), "{accepted}\n{said}");
    }
    world.merge(ACME, &[(".skills/pulsar/config.toml", &(zone("Europe/Rome") + "# more\n"))]);
    world.write("state/setup/demo.accepted.json", &before.to_string());
    let said = says();
    assert!(!said.contains("schedule.timezone") && !said.contains("pulsar accept"), "{said}");
}

// --- the notebook of an open question -------------------------------------------

const HEAD: &str = "**scientist** · dream-team 2026-12-22 01:00, run 1 of 1, round 1 · 2026-12-22 01:10\n\n### ";
const PLAN: &str = "## Question\nDoes it learn?\n## Known\nNo.\n## Experiment\nTrain.\n## Compared with\nThe old one.\n## Yes when\nabove 0.8\n## No when\nbelow 0.7\n";
const MINE: &str = "agents/pulsar/student/issue-5";

/// The question #5 with these entries of the program. "person" is a word of the owner.
fn book(stage: &Stage, entries: &[&str]) {
    stage.issue(5, bot(), &["in-progress"]);
    let texts: Vec<(Value, String)> = entries
        .iter()
        .map(|kind| match *kind {
            "person" => (owner(), "Go on.".to_string()),
            title => (bot(), format!("{HEAD}{title}")),
        })
        .collect();
    stage.comments(5, &texts.iter().map(|(who, text)| (who.clone(), text.as_str())).collect::<Vec<_>>());
}

fn bash(command: &str) -> Value {
    json!({"tool": "Bash", "input": {"command": command}})
}

/// A script that sets the session up, past the guards.
fn inside(world: &World, name: &str, script: &str) -> Value {
    world.write(name, script);
    json!({"tool": "Bash", "input": {"command": format!("sh {}", world.path(name).display())}, "inside": true})
}

fn helper() -> Value {
    json!({"tool": "Agent", "input": {"prompt": "x", "model": "haiku"}})
}

/// One session of the student: for each call, whether it passed, all that was said to it, and whether the guards let it run.
fn tries(stage: &Stage, calls: Vec<Value>) -> Vec<(bool, String, bool)> {
    let count = calls.len();
    stage.world.plays("student", json!([{"calls": calls, "report": "Done.\nLeft: nothing."}]));
    let ran = stage.world.pulsar(&["run", "demo-student"]);
    let session = stage.world.sessions().pop().unwrap_or_else(|| panic!("no session: {ran:?}"));
    let done = session["calls"].as_array().expect("its calls");
    assert_eq!(done.len(), count, "{ran:?}");
    done.iter()
        .map(|call| {
            let said = [&call["refusal"], &call["result"]["out"], &call["result"]["err"]].iter().filter_map(|text| text.as_str()).collect();
            let ran = call["result"]["ok"] != false;
            (call["allowed"] == true && ran, said, call["allowed"] == true)
        })
        .collect()
}

#[track_caller]
fn refused(answer: &(bool, String, bool), words: &str) {
    assert!(!answer.0 && answer.1.contains(words), "not refused with `{words}`: {answer:?}");
}

#[test]
fn no_helper_starts_before_the_plan_and_after_the_last_failed_try() {
    let stage = Stage::new(world!(&config()));
    let claim = || inside(&stage.world, "claim.sh", &format!("git switch -q -c {MINE}\n"));
    let plan = || inside(&stage.world, "plan.sh", &format!("cat > .pulsar-run/plan.md <<'END'\n{PLAN}END\n"));

    book(&stage, &[]);
    let said = tries(&stage, vec![helper(), claim(), helper()]);
    refused(&said[0], "claim the question first");
    refused(&said[2], "write the experiment into the notebook first");

    book(&stage, &["Experiment 1"]);
    let said = tries(&stage, vec![claim(), helper()]);
    assert!(said[1].0, "{:?}", said[1]);

    book(&stage, &["Experiment 1", "Try: failed", "Try", "Try: failed", "Try: failed"]);
    let notes = stage.sent("POST", "/issues/5/comments").len();
    let said = tries(&stage, vec![claim(), helper(), plan(), bash("pulsar notebook 5 --plan .pulsar-run/plan.md")]);
    refused(&said[1], "ask the person");
    refused(&said[3], "ask the person");
    assert_eq!(stage.sent("POST", "/issues/5/comments").len(), notes, "the plan was written");
}

#[test]
fn a_try_says_its_commit_and_how_it_went() {
    let stage = Stage::new(world!(&config()));
    let say = |name: &str, text: &str| inside(&stage.world, &format!("{name}.sh"), &format!("echo '{text}' > .pulsar-run/{name}.md\n"));
    let note = |name: &str, more: &str| bash(&format!("pulsar notebook 5 --try .pulsar-run/{name}.md {more}"));
    let claim = || inside(&stage.world, "claim.sh", &format!("git switch -q -c {MINE}\n"));

    book(&stage, &[]);
    let said = tries(&stage, vec![say("good", "0.4 at abcdef1"), note("good", "--failed")]);
    refused(&said[1], "write the experiment into the notebook first");
    assert!(stage.sent("POST", "/issues/5/comments").is_empty());

    book(&stage, &["Experiment 1"]);
    let calls = vec![
        claim(),
        say("bare", "It gave 0.9."),
        note("bare", "--worked"),
        say("good", "0.4 at abcdef1"),
        note("good", ""),
        note("good", "--failed"),
    ];
    let said = tries(&stage, calls);
    refused(&said[2], "names its commit");
    refused(&said[4], "say how the try went");
    assert!(said[5].0 && said[5].1.contains("2 more can fail"), "{:?}", said[5]);
    let sent = stage.sent("POST", "/issues/5/comments");
    assert!(sent.len() == 1 && sent[0]["body"].as_str().is_some_and(|body| body.contains("### Try: failed")), "{sent:?}");
}

#[test]
fn the_notebook_takes_no_entry_by_another_way() {
    let stage = Stage::new(world!(&config()));
    book(&stage, &["Experiment 1", "Try"]);
    let claim = inside(&stage.world, "claim.sh", &format!("git switch -q -c {MINE}\n"));
    let files = inside(
        &stage.world,
        "files.sh",
        "echo '{\"labels\": [\"in-review\"]}' > in.json\nprintf '### Points against the result\\n\\n- 0.9\\n' > .pulsar-run/say.md\n",
    );
    let issue = "repos/acme/demo/issues/5";
    let raw = [
        "gh issue reopen 5".to_string(),
        format!("gh api {issue}/comments -f body=x"),
        format!("gh api -X PATCH {issue} -f state=closed"),
        format!("gh api -X PATCH {issue} --input in.json"),
        format!("gh api {issue}/labels --input in.json"),
        format!("gh api {issue}/labels -F labels[]=@in.json"),
    ];
    let mut calls = vec![claim, files, bash("pulsar record 5 --text .pulsar-run/say.md")];
    calls.extend(raw.iter().map(|command| bash(command)));
    calls.push(bash("gh api repos/acme/demo/issues -f title=x -f body=x"));
    let said = tries(&stage, calls);
    refused(&said[2], "heading of an entry");
    let new = said.last().expect("the new issue");
    assert!(new.2, "a new issue is no entry: {new:?}");
    let passed: Vec<&String> = raw
        .iter()
        .zip(&said[3..])
        .filter(|(_, answer)| answer.0 || !answer.1.contains("the notebook of a question has commands"))
        .map(|(command, _)| command)
        .collect();
    assert!(passed.is_empty(), "no guard held these: {passed:#?}");
}

#[test]
fn a_result_goes_to_its_look_once_and_with_a_try() {
    let stage = Stage::new(world!(&config()));
    let moves = [
        "gh issue edit 5 --add-label in-review",
        "gh api -X PATCH repos/acme/demo/issues/5 -f labels[]=in-review",
        "python3 .skills/azimuth/tools/set_state.py 5 in-review",
    ];
    let books: [(&[&str], Option<&str>); 4] = [
        (&["Experiment 1"], Some("nothing in the notebook shows this result")),
        (&["Experiment 1", "Try", "Points against the result"], Some("had its look")),
        (&["Experiment 1", "Try"], None),
        (&["Experiment 1", "Loop tries"], None),
    ];
    for (entries, why) in books {
        book(&stage, entries);
        let mut calls = vec![inside(&stage.world, "claim.sh", &format!("git switch -q -c {MINE}\n"))];
        calls.extend(moves.iter().map(|command| bash(command)));
        let said = tries(&stage, calls);
        for (command, answer) in moves.iter().zip(&said[1..]) {
            match why {
                Some(words) => assert!(!answer.0 && answer.1.contains(words), "{entries:?} {command}: {answer:?}"),
                // What the command then does is not asked here: only that no guard holds it.
                None => assert!(answer.2, "{command}: {answer:?}"),
            }
        }
    }
}

// --- a job on the page ------------------------------------------------------------

#[test]
fn a_job_on_the_page_hides_its_private_word_and_says_that_it_ended() {
    let mut world = world!();
    let place = "kind = \"here\"\nshares = {\"acme/demo\" = {jobs = 100, gpu_hours_week = 10000}}\nabout = \"The computer below the desk\"\n[box]\nkind = \"bwrap\"\n[limits]\nhours = 5\njobs = 100\ngpus = 8\ngpu_hours_week = 10000\ndisk_gb = 1\n\
                 [private]\nhide = [\"secretword\"]\n";
    world.write("config/places/near.toml", place);
    fs::set_permissions(world.path("config/places"), fs::Permissions::from_mode(0o700)).expect("a private folder");
    for (id, state) in [("j0123abcd", "running"), ("j0123abce", "done")] {
        let record = json!({"id": id, "asked": "2026-12-20T10:00:00Z", "started": "2026-12-20T10:00:00Z", "ended": "2026-12-20T11:00:00Z", "name": "train on secretword",
                            "run": ["true"], "results": "out", "hours": 4, "repo": "demo", "project": "acme/demo", "issue": 7, "place": "near", "state": state,
                            "note": "", "tail": "step 40"});
        world.write(&format!("state/jobs/{id}/job.json"), &record.to_string());
    }
    let page = world.with_page();
    page.look();
    let id = page.asks("job-stop", json!({"job": "j0123abce"}));
    page.look();
    let result = page.result(&id);
    assert!(result.as_ref().is_some_and(|(_, said)| said.contains("ended already")), "{result:?}");
    page.publish();
    let state = page.state();
    let jobs = state["jobs"].as_array().expect("the jobs");
    assert!(!jobs.is_empty() && jobs.iter().all(|job| job["name"] == "train on [hidden]"), "{jobs:#?}");
}
