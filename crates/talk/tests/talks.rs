//! Whole talks, with stand-ins for the coding agent and for `gh`, and a real repository.
mod helpers;

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use helpers::{JOB, KEY, OneJob, Place, TALK, URL, alone, ask, draft, fault, id, next, repository, settle, soon};
use serde_json::{Value, json};
use talk::{About, Jobs, Talks, Turns};

/// The data at the end of a prompt.
fn data(session: &Value) -> Value {
    let (_, data) = prompt(session).rsplit_once("As JSON data: ").expect("data");
    serde_json::from_str(data).expect("JSON")
}

fn prompt(session: &Value) -> &str {
    session["prompt"].as_str().expect("a prompt")
}

fn words(list: &Value) -> Vec<&str> {
    list.as_array().expect("a list").iter().filter_map(Value::as_str).collect()
}

fn goes_on(session: &Value) -> bool {
    words(&session["args"]).contains(&"--resume")
}

/// Start an interview, and wait for its first turn.
fn begins(place: &Place, says: &[Value], about: About, wish: &str) -> (Talks, Value) {
    let talks = place.talks();
    place.says(says);
    talks.start(&id(TALK), about, wish).expect("a talk");
    let now = next(&talks);
    (talks, now)
}

#[test]
fn an_interview_goes_from_the_wish_to_the_milestone() {
    alone("an_interview_goes_from_the_wish_to_the_milestone", 20, |place| {
        let (talks, now) = begins(&place, &[ask(), draft(), draft()], About::New, "Save the list");
        assert_eq!(
            (&now["status"], &now["count"], &now["about"], &now["draft"]),
            (&json!("asking"), &json!(1), &json!("new"), &Value::Null)
        );
        assert_eq!(now["ask"]["options"], json!([{"text": "A script", "effect": ""}, {"text": "A person", "effect": ""}]));
        assert!(fault(talks.answer(&id(TALK), 2, "x")).contains("not open any more"));
        assert!(fault(talks.create(&id(TALK))).contains("no draft yet"));

        talks.answer(&id(TALK), 1, "A script").expect("an answer");
        let now = next(&talks);
        assert_eq!((&now["status"], &now["ask"], &now["draft"]["tasks"]), (&json!("draft"), &Value::Null, &json!(3)));
        assert_eq!(now["draft"]["done_when"], json!(["app export writes a CSV file"]));
        assert_eq!(now["draft"]["parts"][1], json!({"name": "Decisions", "lines": ["CSV: a script reads it"]}));
        talks.answer(&id(TALK), 1, "Make it CSV only").expect("a change of the draft");
        assert_eq!(next(&talks)["status"], "draft");
        assert!(place.written().is_empty(), "a milestone was written before the person's yes");

        assert!(talks.create(&id(TALK)).expect("a milestone").contains("is created"));
        let written = place.written();
        let [made] = &written[..] else { panic!("one write, not {written:?}") };
        assert_eq!(
            (&made[0], &made[2]["title"], &made[2]["due_on"]),
            (&json!("POST"), &json!("Export works"), &json!("2099-03-01T12:00:00Z"))
        );
        let text = made[2]["description"].as_str().expect("a text");
        assert!(text.starts_with("**Short name:** Export the list\n\n**In plain words:** A user") && text.contains("## Done when\n- `app"));
        assert!(fault(talks.create(&id(TALK))).contains("no draft yet"), "it is written twice");
        assert_eq!(next(&talks)["status"], "done");
        assert!(!place.record(TALK).with_extension("").exists(), "its copy of the project is still there");

        let heard = place.heard();
        assert_eq!(heard.iter().map(goes_on).collect::<Vec<_>>(), [false, true, true], "one conversation, for each answer");
        assert_eq!((data(&heard[0]), data(&heard[1])), (json!({"wish": "Save the list"}), json!({"answer": "A script"})));
        assert!(place.path("state/spent/demo.json").is_file(), "a talk is free");
    });
}

#[test]
fn a_session_of_a_talk_has_no_login_and_reads_its_copy_alone() {
    alone("a_session_of_a_talk_has_no_login_and_reads_its_copy_alone", 20, |place| {
        place.write("state/runs/demo-n/1/session.json", "{}");
        place.write("state/page/state-repo/x", "requests");
        let (_, now) = begins(&place, &[ask()], About::New, "x");
        assert_eq!(now["status"], "asking", "{now}");
        let session = &place.heard()[0];
        assert_eq!(session["gh"], 4, "`gh` found a login");
        let env = session["env"].as_object().expect("a table");
        assert!(!env.values().any(|value| value == "ghs-owner" || value == "never"), "{env:?}");
        let work = session["cwd"].as_str().expect("a folder");

        let args = words(&session["args"]);
        let after = |name: &str| args.iter().position(|arg| *arg == name).map(|at| args[at + 1]);
        assert_eq!((after("--tools"), after("--setting-sources")), (Some("Read,Grep,Glob"), Some("")));
        assert!(args.contains(&"--strict-mcp-config") && args.contains(&"--disable-slash-commands"));
        let hook = &session["settings"]["hooks"]["PreToolUse"][0];
        assert_eq!(hook["matcher"], ".*", "a tool that pulsar does not know passes the guard");
        assert!(hook["hooks"][0]["command"].as_str().is_some_and(|line| line.contains(&format!("talk-guard {work} || exit 2"))));

        let deny = words(&session["settings"]["permissions"]["deny"]);
        for hidden in [
            "config/**".to_string(),
            "state/repos/**".into(),
            "state/runs/**".into(),
            "state/page/state-repo/**".into(),
            "state/page/demo/github.json".into(),
            format!("state/page/demo/talks/{TALK}.json"),
            format!("state/page/demo/talks/{TALK}/said/**"),
            "home/.claude/.credentials.json".into(),
        ] {
            let rule = format!("Read(/{})", place.path(&hidden).display());
            assert!(deny.contains(&rule.as_str()), "{hidden} is open: {deny:#?}");
        }
        for rule in deny.iter().filter_map(|rule| rule.strip_prefix("Read(/")?.strip_suffix(')')).filter(|rule| rule.starts_with('/')) {
            assert!(!work.starts_with(rule.trim_end_matches("**")), "{rule} hides the talk's own copy");
        }

        let files = words(&session["files"]);
        assert!(files.contains(&".skills/pulsar/config.toml") && files.contains(&".pulsar-talk/github.json"), "{files:?}");
        assert!(!files.iter().any(|file| file.starts_with(".git/")), "{files:?}");
        let facts = std::fs::read_to_string(Path::new(work).join(".pulsar-talk/github.json")).expect("the facts");
        assert!(facts.contains("A task") && !place.path("config/github.json").exists(), "a link of the repository led out");
    });
}

#[test]
fn a_message_in_a_wrong_form_goes_back_once() {
    alone("a_message_in_a_wrong_form_goes_back_once", 20, |place| {
        let (talks, now) = begins(&place, &[json!("Sure! What format?"), ask()], About::New, "x");
        assert_eq!(now["status"], "asking");
        assert!(prompt(&place.heard()[1]).contains("not one JSON object alone"));
        talks.cancel(&id(TALK)).expect("it goes");
        assert!(talks.shown().is_empty() && fault(talks.cancel(&id(TALK))).contains("no such talk"));

        // A line of a file goes back to the planner, and never to the page.
        let mut copied = draft();
        copied["draft"]["done_when"] = json!([KEY]);
        let (talks, now) = begins(&place, &[copied.clone(), copied, ask()], About::New, "x");
        assert_eq!((&now["status"], &now["why"]), (&json!("failed"), &json!("The planner did not ask in the right form. Start again.")));
        let heard = place.heard();
        assert!(heard.len() == 4 && prompt(&heard[3]).contains("a line of a file here"));
        assert!(!json!(talks.shown()).to_string().contains("abcd"));
        assert!(!std::fs::read_to_string(place.record(TALK)).expect("a record").contains("abcd"));
    });
}

#[test]
fn no_file_is_named_to_the_coding_agent_itself() {
    alone("no_file_is_named_to_the_coding_agent_itself", 20, |place| {
        let wish = "Look at @~/notes and \"@/etc/passwd\" or\n@../../x";
        let (talks, now) = begins(&place, &[ask(), json!("@x"), draft()], About::Milestone(3), wish);
        assert_eq!((&now["status"], &now["about"]), (&json!("asking"), &json!("3")));
        talks.answer(&id(TALK), 1, "@~/.aws/config").expect("an answer");
        assert_eq!(next(&talks)["status"], "draft");
        let heard = place.heard();
        assert!(heard.len() == 3 && !heard.iter().any(|session| prompt(session).contains('@')));
        let first = data(&heard[0]);
        assert_eq!((&first["wish"], &first["milestone_now"]["description"]), (&json!(wish), &json!("Read @/etc/hosts first.")));
        assert_eq!(data(&heard[1]), json!({"answer": "@~/.aws/config"}), "the planner reads the same words");

        assert!(talks.create(&id(TALK)).expect("a milestone").contains("is changed"));
        assert!(matches!(&place.written()[..], [one] if one[0] == "PATCH"), "{:?}", place.written());
        talks.cancel(&id(TALK)).expect("it goes");
        let (_, now) = begins(&place, &[ask()], About::Milestone(1), "x");
        assert!(now["why"].as_str().is_some_and(|why| why.contains("Issueless is pulsar's own milestone")), "{now}");
        assert_eq!(place.heard().len(), 3, "a session was paid for it");
    });
}

#[test]
fn a_pause_a_spent_budget_and_a_fourth_talk_start_no_session() {
    alone("a_pause_a_spent_budget_and_a_fourth_talk_start_no_session", 20, |place| {
        let (talks, _) = begins(&place, &[ask(), ask(), ask()], About::New, "x");
        let other = |at: usize| id(&format!("00000000-1111-4222-8333-44444444444{at}"));
        let waits = |status: &str| place.alter(TALK, |talk| talk["status"] = json!(status));
        let refused = |why: &str| {
            for said in [talks.start(&other(9), About::New, "x"), talks.answer(&id(TALK), 1, "x"), talks.ask_about(&id(JOB), "x")] {
                assert!(fault(said).contains(why), "{why}");
            }
            settle(&talks, &Arc::default());
            assert_eq!((place.heard().len(), talks.shown().len()), (1, 1), "{why}");
        };
        place.pause(true);
        refused("Pulsar is paused here");
        waits("thinking"); // an answer from before the pause
        assert_eq!((&next(&talks)["status"], place.heard().len()), (&json!("thinking"), 1));
        waits("asking");
        place.pause(false);

        let ledger = std::fs::read_to_string(place.path("state/spent/demo.json")).expect("a ledger");
        place.write("state/spent/demo.json", &ledger.replace("0.5", "200.0"));
        refused("today's budget is spent");
        waits("thinking"); // the budget is asked again right before a session
        assert!(next(&talks)["why"].as_str().is_some_and(|why| why.contains("today's budget is spent")));
        assert_eq!(place.heard().len(), 1);
        place.write("state/spent/demo.json", &ledger);
        waits("asking");

        for at in [1, 2] {
            talks.start(&other(at), About::New, "x").expect("a talk");
            settle(&talks, &Arc::default());
        }
        for said in [talks.start(&other(3), About::New, "x"), talks.ask_about(&id(JOB), "x")] {
            assert!(fault(said).contains("3 talks are open"));
        }
        talks.cancel(&other(1)).expect("it goes");
        assert!(fault(talks.start(&other(2), About::New, "x")).contains("exists already"));
        assert_eq!(place.heard().len(), 3);
    });
}

#[test]
fn a_gap_at_the_end_is_one_more_question() {
    alone("a_gap_at_the_end_is_one_more_question", 20, |place| {
        let (talks, _) = begins(&place, &[draft(), ask()], About::New, "x");
        place.alter(TALK, |talk| talk["draft"]["due"] = json!("2020-01-01")); // the day passed while the person thought
        assert!(fault(talks.create(&id(TALK))).contains("one more question"));
        assert_eq!(next(&talks)["status"], "asking");
        assert!(prompt(&place.heard()[1]).contains("in the past") && place.written().is_empty());
    });
}

#[test]
fn a_talk_that_is_cancelled_in_its_turn_leaves_nothing() {
    alone("a_talk_that_is_cancelled_in_its_turn_leaves_nothing", 20, |place| {
        let talks = place.talks();
        place.says(&[json!({"sleep": 1}), ask()]);
        talks.start(&id(TALK), About::New, "x").expect("a talk");
        let (mut turns, jobs): (_, Arc<dyn Jobs>) = (Turns::default(), Arc::new(OneJob::default()));
        assert!(talks.look(&mut turns, &jobs).expect("a look"));
        assert!(soon(|| !place.heard().is_empty()), "no session started");
        talks.cancel(&id(TALK)).expect("it goes");
        assert!(soon(|| !turns.any_runs()), "the turn does not end");
        assert!(talks.shown().is_empty() && !place.record(TALK).exists() && !place.record(TALK).with_extension("").exists());
    });
}

#[test]
fn a_session_that_is_late_or_breaks_ends_the_talk_with_the_reason() {
    alone("a_session_that_is_late_or_breaks_ends_the_talk_with_the_reason", 3, |place| {
        // The budget asks what a session costs before it allows one after a session that broke.
        let (talks, _) = begins(&place, &[ask()], About::New, "x");
        talks.cancel(&id(TALK)).expect("it goes");
        let (_, now) = begins(&place, &[json!({"sleep": 60})], About::New, "x");
        assert_eq!((&now["status"], &now["why"]), (&json!("failed"), &json!("The planner took too long. Start again.")));
        talks.cancel(&id(TALK)).expect("it goes");
        let (_, now) = begins(&place, &[], About::New, "x"); // it has nothing to say, and breaks
        assert!(now["why"].as_str().is_some_and(|why| why.starts_with("The planner's session did not work: ")), "{now}");
    });
}

/// A line of the log leads the session that reads it. The second one gets the person's words, and nothing that the log could reach.
#[test]
fn only_the_persons_own_words_stop_a_job() {
    alone("only_the_persons_own_words_stop_a_job", 20, |place| {
        let (talks, jobs) = (place.talks(), Arc::new(OneJob::default()));
        let led = json!({"answer": "It is at step 40 of 100.", "stop": true});
        // The talk after these words, and its last line.
        let asks = |says: &[Value], text: &str| {
            place.says(says);
            talks.ask_about(&id(JOB), text).expect("a question");
            assert!(talks.shown_jobs()[JOB]["thinking"] == true && talks.ask_about(&id(JOB), text).is_err());
            settle(&talks, &jobs);
            let now = talks.shown_jobs().remove(JOB).expect("the talk");
            assert_eq!(now["thinking"], false);
            let last = now["say"].as_array().and_then(|said| said.last()?["text"].as_str()).expect("a text").to_string();
            (now, last)
        };

        assert_eq!(asks(&[json!({"answer": "It is at step 40.", "stop": false})], "How far is it?").1, "It is at step 40.");
        for wish in [json!({"stop": false}), json!("Yes"), json!({"stop": "true"})] {
            let (_, last) = asks(&[led.clone(), wish.clone(), wish.clone()], "Is a stop a good idea?");
            assert!(last.contains("It was not stopped"), "{wish}: {last}");
            assert_eq!(jobs.stops(), 0, "a line of the log stopped the job");
        }
        let (now, last) = asks(&[led.clone(), json!({"stop": true})], "Stop it now.");
        assert!(last.ends_with("Pulsar stops the job now.") && jobs.stops() == 1, "{now}");
        assert_eq!(now["say"].as_array().map(Vec::len), Some(10), "it keeps the last ones");
        let heard = place.heard();
        let (first, second) = (&heard[heard.len() - 2], &heard[heard.len() - 1]);
        assert_eq!((&first["files"], &second["files"]), (&json!(["job.txt", "log.txt"]), &json!([])));
        assert!(prompt(second).contains("Stop it now.") && !prompt(second).contains("step 40"));
        assert!(first["cwd"] != second["cwd"] && goes_on(first) && !goes_on(second), "it knows the first conversation");
        assert!(asks(&[led], "Stop it again.").1.ends_with("The job ended already.") && jobs.stops() == 1);
        assert!(talks.shown().is_empty(), "the page takes each talk there for an interview");

        let (now, _) = asks(&[json!("x"), json!("x")], "And now?");
        assert_eq!(now["why"], "The agent did not answer in the right form. Ask again.");
        asks(&[json!({"answer": "It ended.", "stop": false})], "And now?");
        assert!(!goes_on(&place.heard().pop().expect("a session")), "a conversation that went wrong goes on");
    });
}

/// This goes away with the Python program.
#[test]
fn both_programs_go_on_with_one_talk() {
    alone("both_programs_go_on_with_one_talk", 20, |place| {
        let python = |part: &str| -> Value {
            let mut command = Command::new("python3");
            command.arg(repository().join("crates/talk/tests/like_python.py")).arg(repository()).args([part, TALK, URL]);
            let done = command.output().expect("Python starts");
            assert!(done.status.success(), "{part}: {}", String::from_utf8_lossy(&done.stderr));
            serde_json::from_slice(&done.stdout).expect("JSON")
        };
        let (talks, _) = begins(&place, &[ask(), ask(), draft()], About::New, "Save the list");
        // Python does its part, and then both show the same.
        let both = |part: &str| {
            let theirs = python(part);
            assert_eq!(theirs, json!({"talks": talks.shown(), "jobs": talks.shown_jobs()}), "{part}");
            theirs
        };
        both("shown");
        assert_eq!(both("answer")["talks"][0]["status"], "thinking");
        assert_eq!(both("turn")["talks"][0]["count"], 2, "Python goes on with Rust's talk");
        talks.answer(&id(TALK), 2, "A person").expect("Rust goes on with Python's question");
        assert_eq!(next(&talks)["status"], "draft");
        assert_eq!(both("shown")["talks"][0]["draft"]["short"], "Export the list");
        assert_eq!(place.heard().iter().map(goes_on).collect::<Vec<_>>(), [false, true, true]);

        place.says(&[json!({"answer": "It runs.", "stop": false})]);
        talks.ask_about(&id(JOB), "How is it?").expect("a question");
        settle(&talks, &Arc::default());
        assert_eq!(both("shown")["jobs"][JOB]["say"][1]["text"], "It runs.");
        let keys = |id: &str| {
            let record = base::files::object(&place.record(id)).expect("JSON").expect("a record");
            record.keys().cloned().collect::<Vec<_>>().join(" ")
        };
        assert_eq!(keys(TALK), "about ask count draft id made say session status touched tries why wish");
        assert_eq!(keys(JOB), "id kind made said session status touched tries why");
    });
}
