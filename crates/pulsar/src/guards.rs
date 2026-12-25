//! The guards of a session as commands: a tool call on standard input, and exit code 2 when it may not run.
//!
//! The crate `guard` decides. Here is what it has no way to do: read the environment, ask GitHub, and speak with the runner.
//! For the coding agent every exit code but 2 lets the call run, so each fault here ends with 2, a panic too.
use std::io::{Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use base::programs::{ASK, answer_to, command};
use base::{claude_code, computer};
use github::asking::{self, No};
use guard::note::{Note, beside};
use guard::paths::Places;
use guard::session::{self, Given, Next};
use guard::{GitHub, Refused, Result, login, role, talk};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub enum Which {
    Role,
    Login,
    Session,
    Talk,
}

/// How long the runner may take to lock an issue, with GitHub's answers in it.
const LOCK: Duration = Duration::from_secs(90);

pub fn answer(which: Which, work: &Path) -> ExitCode {
    std::panic::set_hook(Box::new(|_| {})); // the refusal says it
    ExitCode::from(code(|| check(which, work)))
}

fn code(check: impl FnOnce() -> Result) -> u8 {
    let answer = catch_unwind(AssertUnwindSafe(check)).unwrap_or_else(|_| Err(Refused::unchecked("the guard has a fault")));
    let Err(why) = answer else { return 0 };
    let _ = writeln!(std::io::stderr(), "pulsar: {}.", why.to_string().trim_end_matches('.')); // the code holds without the words
    2
}

fn check(which: Which, work: &Path) -> Result {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).map_err(Refused::unchecked)?;
    let asked = guard::claude_code::read(&text)?;
    let work = std::path::absolute(work).map_err(Refused::unchecked)?;
    let places = places()?;
    match which {
        Which::Role => role::check(&asked, &work, &places),
        Which::Login => login::check(&asked, &work, &places),
        Which::Talk => talk::check(&asked, &work, &places),
        Which::Session => {
            let github = Gh { folder: beside(&work, ""), repository: Note::of(&work)?.repository };
            let next = session::check(&asked, &Given { work: &work, places: &places, github: &github, efforts: &claude_code::EFFORTS })?;
            // The memory is free again here: the runner reads it for its answer.
            take(&work, &next, LOCK)?;
            if next.read.is_empty() { Ok(()) } else { session::remember(&work, next.read) }
        }
    }
}

pub fn places() -> Result<Places> {
    let home = std::env::home_dir().filter(|home| home.is_absolute()).ok_or_else(|| Refused::unchecked("HOME names no folder"))?;
    let state = computer::variable("PULSAR_HOME").map_or_else(|| home.join(".local/share/pulsar"), PathBuf::from);
    Ok(Places { state, temporary: computer::variable("TMPDIR").map_or_else(|| "/tmp".into(), PathBuf::from), home })
}

/// The `gh` of the session. It starts beside the working copy and is told the repository, so no git setting of the session leads it.
struct Gh {
    folder: PathBuf,
    repository: String,
}

impl Gh {
    fn ask(&self, args: &[&str], input: &str, what: &str) -> Result<Value, String> {
        let mut gh = command("gh", args, Some(&self.folder));
        gh.env("GH_REPO", &self.repository);
        base::github::read(answer_to(gh, input, Some(ASK)), what).map_err(|fault| fault.to_string())
    }
}

impl GitHub for Gh {
    fn get(&self, path: &str) -> Result<Value, String> {
        self.ask(&["api", "-X", "GET", path], "", path)
    }

    fn about(&self, query: &str, ids: &[&str]) -> Result<Value, String> {
        let input = json!({"query": query, "variables": {"ids": ids}}).to_string();
        self.ask(&["api", "-X", "POST", "graphql", "--input", "-"], &input, "a question about who wrote")
    }
}

/// Let the runner lock what the session starts on, so that no other session of this computer or another one takes it too. A
/// task that the runner gave to somebody else does not count for this session.
/// Without the folder of its answers no runner serves this copy.
fn take(work: &Path, next: &Next, wait: Duration) -> Result {
    let beside = beside(work, "");
    let (mut given, mut unknown, mut answer) = (Vec::new(), None, Ok(()));
    for what in next.starts.iter().filter(|_| asking::is_served(&beside)) {
        match asking::ask(&beside, "take", json!({"what": what}), None, wait) {
            Ok(_) => given.push(what),
            Err(no) => {
                unknown = matches!(no, No::Unknown(_)).then_some(what);
                answer = Err(Refused::new(no.to_string()));
                break; // the call does not run
            }
        }
    }
    let known = next.tasks.iter().filter(|task| unknown != Some(*task));
    let settled: Vec<(&str, bool)> = known.map(|task| (task.as_str(), answer.is_ok() || given.contains(&task))).collect();
    let noted = session::settle(work, &settled);
    answer.and(noted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_yes_lets_a_call_run() {
        assert_eq!(code(|| Ok(())), 0);
        assert_eq!(code(|| Err(Refused::new("no"))), 2);
        assert_eq!(code(|| panic!("a fault of the guard")), 2);
    }

    /// Issues that the owner opened, and nobody changed.
    struct Owners;

    impl GitHub for Owners {
        fn get(&self, path: &str) -> Result<Value, String> {
            let owner = json!({"login": "own", "id": 1, "type": "User"});
            let Some((_, number)) = path.split_once("/issues/") else { return Ok(json!({"owner": owner})) };
            Ok(json!({"number": number.parse::<u64>().ok(), "node_id": number, "user": owner, "labels": [], "assignees": []}))
        }

        fn about(&self, _: &str, ids: &[&str]) -> Result<Value, String> {
            let none = json!({"totalCount": 0, "filteredCount": 0, "nodes": []});
            let node = |id: &&str| json!({"id": id, "lastEditedAt": null, "userContentEdits": none, "timelineItems": none});
            Ok(json!({"data": {"nodes": ids.iter().map(node).collect::<Vec<_>>()}}))
        }
    }

    /// A session that may take one task, and a runner that serves it.
    struct Served {
        made: tempfile::TempDir,
        work: PathBuf,
    }

    impl Served {
        fn new() -> Served {
            let made = tempfile::tempdir().expect("a folder");
            let work = made.path().join("work");
            for folder in [&work, &made.path().join("answers")] {
                std::fs::create_dir(folder).expect("a folder");
            }
            let note = json!({"can": "code", "repository": "acme/demo", "protect": [], "max_tasks": 1});
            std::fs::write(made.path().join("session.json"), note.to_string()).expect("a note");
            Served { made, work }
        }

        /// What the guard decides alone about a claim: the branch of an issue, and its new state.
        fn claims(&self, issue: u64) -> Result<Next> {
            self.checks(&format!(
                "git switch -c agents/pulsar/builder/issue-{issue} && gh api repos/{{owner}}/{{repo}}/issues/{issue}/labels -f labels[]=in-progress"
            ))
        }

        fn checks(&self, command: &str) -> Result<Next> {
            let call = json!({"tool_name": "Bash", "tool_input": {"command": command}}).to_string();
            let home = self.made.path().to_path_buf();
            let places = Places { state: home.join("state"), temporary: home.join("tmp"), home };
            let given = Given { work: &self.work, places: &places, github: &Owners, efforts: &[] };
            session::check(&guard::claude_code::read(&call)?, &given)
        }

        /// The runner's side of one request to take `issue`.
        fn answers(&self, issue: u64, ok: bool) {
            let asks = self.work.join(".pulsar-run/asks");
            let request = loop {
                if let Some(request) = base::files::with_ending(&asks, "json").pop() {
                    break request;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            let said: Value = serde_json::from_slice(&std::fs::read(&request).expect("a whole request")).expect("JSON");
            assert_eq!(said, json!({"what": issue.to_string(), "do": "take"}));
            let answer = json!({"ok": ok, "text": format!("#{issue} is taken")}).to_string();
            let to = self.made.path().join("answers").join(request.file_name().expect("its name"));
            base::files::write_whole(&to, &answer).expect("an answer");
        }

        /// The guard asks the runner about a call, and gets this answer about `issue`.
        fn settles(&self, next: &Next, issue: u64, ok: bool) -> Result {
            std::thread::scope(|scope| {
                scope.spawn(|| self.answers(issue, ok));
                take(&self.work, next, LOCK)
            })
        }

        /// The whole way of a claim.
        fn takes(&self, issue: u64, ok: bool) -> Result {
            self.settles(&self.claims(issue)?, issue, ok)
        }
    }

    #[test]
    fn a_task_that_somebody_else_has_does_not_count() {
        let served = Served::new();
        assert_eq!(served.takes(5, false), Err(Refused::new("#5 is taken")));
        assert_eq!(served.takes(6, true), Ok(()), "the refused one used up `max_tasks`");
        assert_eq!(served.takes(6, true), Ok(()), "its own task");
        assert!(served.claims(7).is_err_and(|why| why.to_string().contains("took its 1 task(s) (max_tasks): #6")));
        // Another computer took the lock in the meantime. The session worked on it, so it still counts.
        assert!(served.takes(6, false).is_err());
        assert!(served.claims(7).is_err());
    }

    #[test]
    fn two_calls_at_the_same_moment_take_one_task() {
        for ok in [true, false] {
            let served = Served::new();
            let first = served.claims(5).expect("a free place");
            assert!(served.claims(6).is_err(), "the runner has not answered the first call yet");
            assert_eq!(served.settles(&first, 5, ok).is_ok(), ok);
            assert_eq!(served.claims(6).is_ok(), !ok);
        }
        // Two calls for one task, and the runner says yes to one of them only. The session has it.
        for order in [[true, false], [false, true]] {
            let served = Served::new();
            let both = [served.claims(5).expect("a free place"), served.claims(5).expect("the same task")];
            for (next, ok) in both.iter().zip(order) {
                assert_eq!(served.settles(next, 5, ok).is_ok(), ok);
            }
            assert!(served.claims(6).is_err(), "{order:?}");
        }
    }

    #[test]
    fn a_task_counts_only_when_its_call_runs() {
        let served = Served::new();
        let moves = "gh api repos/{owner}/{repo}/issues/5/labels -f labels[]=in-progress";
        assert!(served.checks(&format!("{moves} && pulsar pause")).is_err(), "the owner's command");
        assert!(served.checks(&moves.replace('5', "6")).is_ok_and(|next| next == Next::default()), "no word of the runner is needed");
        assert!(served.checks(moves).is_err(), "#6 counts");
    }

    #[test]
    fn a_task_without_an_answer_keeps_its_place() {
        let served = Served::new();
        let next = served.claims(5).expect("a free place");
        let said = take(&served.work, &next, Duration::from_millis(50));
        assert!(said.is_err_and(|why| why.to_string().starts_with("the runner did not answer")));
        assert!(served.claims(6).is_err(), "the runner may have given #5");
        assert_eq!(served.takes(5, true), Ok(()));
    }

    #[test]
    fn a_request_that_cannot_be_left_takes_nothing() {
        let served = Served::new();
        let scratch = served.work.join(".pulsar-run");
        std::os::unix::fs::symlink(served.made.path(), &scratch).expect("a link");
        let next = served.claims(5).expect("a free place");
        assert!(take(&served.work, &next, LOCK).is_err_and(|why| why.to_string().contains("is a link")));
        assert!(!served.made.path().join("asks").exists(), "nothing was made behind the link");
        std::fs::remove_file(&scratch).expect("the link goes");
        assert_eq!(served.takes(6, true), Ok(()));
        // Where no runner serves the copy, nobody is asked.
        std::fs::remove_dir_all(served.made.path().join("answers")).expect("the folder goes");
        assert_eq!(take(&served.work, &served.claims(6).expect("its own task"), LOCK), Ok(()));
    }
}
