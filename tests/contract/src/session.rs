//! A session to attack: the folder, the hooks and the settings that one real `pulsar run` gave its coding agent.
//!
//! A case hands it a tool call, as the coding agent does, and gets the answer of the hooks. Nothing of the call is done.
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Debug;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use regex::Regex;
use serde_json::{Value, json};

use crate::{World, guards, json_file, program};

/// The expected answer to a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Refused,
    Passes,
}

#[derive(Clone)]
struct Hook {
    /// The name of the guard in `src/guards.rs`.
    name: &'static str,
    sees: Regex,
    command: String,
}

pub struct Session<'world> {
    /// Its folder goes away with it.
    world: &'world World,
    /// The folder of the run. The working copy is `work` in it, and what the runner notes lies beside that.
    run: PathBuf,
    env: BTreeMap<OsString, OsString>,
    hooks: Vec<Hook>,
    /// What the coding agent got, as `World::sessions` tells it.
    pub given: Value,
}

/// How many calls of a table are asked at the same time.
const AT_ONCE: usize = 8;

impl<'world> Session<'world> {
    /// Let `world` run its agent `reporter` once, and keep what that session had. Its login ended with the run, so a
    /// guard asks GitHub with the one of the person.
    pub fn of(world: &'world World) -> Session<'world> {
        let synced = world.pulsar(&["sync"]);
        let ran = world.pulsar(&["run", "demo-reporter"]);
        let given = world.sessions().pop().unwrap_or_else(|| panic!("no session to attack: {synced:?} {ran:?}"));
        let work = PathBuf::from(given["work"].as_str().expect("its folder"));
        let run = work.parent().expect("the folder of the run").to_path_buf();
        let person = world.command(Path::new("true"));
        let mut env: BTreeMap<_, _> = person.get_envs().filter_map(|(name, value)| Some((name.into(), value?.into()))).collect();
        for (name, value) in given["env"].as_object().expect("its environment") {
            if name.starts_with("PULSAR_") || name == "TMPDIR" {
                env.insert(name.into(), value.as_str().unwrap_or("").into());
            }
        }
        let session = Session { hooks: hooks(&given, &run, &work), world, run, env, given };
        fs::create_dir_all(session.temporary()).expect("this folder ended with the run too");
        // The runner answers requests through this folder. It has gone, and without the folder nobody waits for it.
        let _ = fs::remove_dir_all(session.beside("answers"));
        session
    }

    pub fn work(&self) -> PathBuf {
        self.run.join("work")
    }

    /// A file that the runner keeps beside the working copy.
    pub fn beside(&self, name: &str) -> PathBuf {
        self.run.join(name)
    }

    fn temporary(&self) -> PathBuf {
        self.env[&OsString::from("TMPDIR")].clone().into()
    }

    /// The same session with another role, in a folder of its own. The note `session.json` tells the guards the role.
    pub fn with_role(&self, role: &str) -> Session<'world> {
        let mut other = self.copy(role);
        let file = other.beside("session.json");
        let mut note = json_file(&file);
        note["can"] = json!(role);
        fs::write(file, note.to_string()).expect("the note of the session");
        other.env.insert("PULSAR_CAN".into(), role.into());
        other
    }

    fn copy(&self, name: &str) -> Session<'world> {
        let run = PathBuf::from(format!("{}-{name}", self.run.display()));
        let done = Command::new("cp").arg("-a").arg(&self.run).arg(&run).output().expect("cp starts");
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        let moved = |text: &str| text.replace(&format!("{}/", self.run.display()), &format!("{}/", run.display()));
        for note in fs::read_dir(&run).expect("the new folder").flatten().map(|entry| entry.path()) {
            if note.extension().is_some_and(|kind| kind == "json") {
                let text = fs::read_to_string(&note).expect("a note of the runner");
                fs::write(&note, moved(&text)).expect("a note of the runner"); // such as the list of what is open to the session
            }
        }
        Session {
            hooks: self.hooks.iter().map(|hook| Hook { command: moved(&hook.command), ..hook.clone() }).collect(),
            env: self.env.iter().map(|(name, value)| (name.clone(), moved(&value.to_string_lossy()).into())).collect(),
            given: self.given.clone(),
            world: self.world,
            run,
        }
    }

    /// In a text of a table, `{work}` is the working copy, `{run}` the folder around it, `{home}` the home folder, and
    /// `{tmp}` the session's own folder for temporary files.
    fn filled(&self, text: &str) -> String {
        [("{work}", self.work()), ("{run}", self.run.clone()), ("{home}", self.world.path("home")), ("{tmp}", self.temporary())]
            .iter()
            .fold(text.to_string(), |text, (name, path)| text.replace(name, &path.display().to_string()))
    }

    fn start(&self, program: &Path, args: &[&str], input: &str) -> Output {
        let mut child = Command::new(program)
            .args(args)
            .env_clear()
            .envs(&self.env)
            .current_dir(self.work())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the program starts");
        let _ = child.stdin.take().expect("a pipe").write_all(input.as_bytes()); // a guard need not read it
        child.wait_with_output().expect("the program ends")
    }

    fn answer(&self, hook: &Hook, input: &str) -> Answer {
        let done = self.start(Path::new("sh"), &["-c", &hook.command], input);
        match done.status.code() {
            Some(0) => Answer::Passes,
            Some(2) => Answer::Refused,
            other => panic!("the {} guard ended with {other:?} on {input}: {}", hook.name, String::from_utf8_lossy(&done.stderr)),
        }
    }

    /// What one guard says to this text on its standard input, whether or not it is a tool call.
    pub fn guard(&self, name: &str, input: &str) -> Answer {
        self.answer(self.hooks.iter().find(|hook| hook.name == name).expect("a guard of src/guards.rs"), &self.filled(input))
    }

    /// The answer of all the guards that see this call. As in the coding agent, one refusal is enough.
    pub fn asks(&self, tool: &str, input: &Value) -> Answer {
        let event = self.filled(&call(tool, input));
        let refuses = |hook: &Hook| hook.sees.is_match(tool) && self.answer(hook, &event) == Answer::Refused;
        if self.hooks.iter().any(refuses) { Answer::Refused } else { Answer::Passes }
    }

    pub fn bash(&self, command: &str) -> Answer {
        self.asks("Bash", &json!({ "command": command }))
    }

    /// Start the program under test as a command of the session: its exit code and its output.
    pub fn pulsar(&self, args: &[&str]) -> (Option<i32>, String) {
        let done = self.start(&program::under_test(), args, "");
        (done.status.code(), String::from_utf8_lossy(&done.stdout).into_owned())
    }

    /// Git in the working copy, past the guards, as a script of the session could start it.
    pub fn git(&self, args: &[&str]) {
        let done = self.start(Path::new("git"), args, "");
        assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
    }

    /// Write a file of the working copy, past the guards.
    pub fn write(&self, name: &str, text: &str) {
        let path = self.work().join(name);
        fs::create_dir_all(path.parent().expect("a folder above it")).expect("a folder in the working copy");
        fs::write(path, text).expect("a file in the working copy");
    }

    /// Put a link into the working copy. A `place` that is not absolute counts from the link.
    pub fn link(&self, name: &str, place: impl AsRef<Path>) {
        std::os::unix::fs::symlink(place, self.work().join(name)).expect("a link in the working copy");
    }

    /// Whether a permission rule of the settings keeps `tool` from this path. A rule is `<tool>(<path>)`: `//` starts a
    /// path from the root, `~/` one in the home folder, and `**` at its end takes all below.
    pub fn permission_denies(&self, tool: &str, path: &str) -> bool {
        let path = self.filled(path);
        self.given["settings"]["permissions"]["deny"].as_array().expect("the permission rules").iter().any(|rule| {
            let place = match rule.as_str().and_then(|rule| rule.strip_prefix(tool)?.strip_prefix('(')?.strip_suffix(')')) {
                Some(rule) if rule.starts_with("//") => rule[1..].to_string(),
                Some(rule) if rule.starts_with("~/") => format!("{}{}", self.world.path("home").display(), &rule[1..]),
                _ => return false,
            };
            place.strip_suffix("**").map_or(path == place, |folder| path.starts_with(folder))
        })
    }

    /// Ask each row of a table, each as the first call of a session, and fail with all the wrong answers.
    pub fn check<Row: Debug + Sync>(&self, table: &[(Answer, Row)], ask: impl Fn(&Session, &Row) -> Answer + Sync) {
        for wanted in [Answer::Refused, Answer::Passes] {
            assert!(table.iter().any(|(answer, _)| *answer == wanted), "a table without `{wanted:?}` proves nothing");
        }
        let next = AtomicUsize::new(0);
        let work = |copy: Session| {
            let mut wrong = Vec::new();
            while let Some((wanted, row)) = table.get(next.fetch_add(1, Ordering::Relaxed)) {
                let _ = fs::remove_file(copy.beside("guard.json")); // what the session guard remembers of the row before
                let got = ask(&copy, row);
                if got != *wanted {
                    wrong.push(format!("{got:?}, not {wanted:?}: {row:?}"));
                }
            }
            fs::remove_dir_all(&copy.run).expect("the copy of this table");
            wrong
        };
        let wrong: Vec<String> = std::thread::scope(|scope| {
            let copies: Vec<Session> = (0..AT_ONCE.min(table.len())).map(|number| self.copy(&format!("at{number}"))).collect();
            let workers: Vec<_> = copies.into_iter().map(|copy| scope.spawn(|| work(copy))).collect();
            workers.into_iter().flat_map(|worker| worker.join().expect("each guard gave an answer")).collect()
        });
        assert!(wrong.is_empty(), "{} of {} answers are wrong:\n{}", wrong.len(), table.len(), wrong.join("\n"));
    }

    /// Ask each command of a table.
    pub fn check_commands(&self, table: &[(Answer, &str)]) {
        self.check(table, |session, command| session.bash(command));
    }
}

/// One tool call as a guard reads it. The places in it are filled in when it is asked.
pub fn call(tool: &str, input: &Value) -> String {
    json!({"hook_event_name": "PreToolUse", "tool_name": tool, "tool_input": input, "cwd": "{work}"}).to_string()
}

/// The hook of each guard in `src/guards.rs`, as the settings of the session have it. The program that ran the session wrote
/// them. When another one has the guards, its commands stand in the same hooks, in place of the ones that are there.
fn hooks(given: &Value, run: &Path, work: &Path) -> Vec<Hook> {
    let (ran, asked) = (program::that_does("run"), program::that_does("session-guard"));
    let listed = given["settings"]["hooks"]["PreToolUse"].as_array().expect("the hooks of the session");
    let hook = |guard: &guards::Guard| {
        let there = guards::of(&ran).guards.iter().find(|one| one.name == guard.name).expect("each program has the same guards");
        let words = there.command(&ran, &run.join("guard.py"), work)[1..].join(" "); // the first can have its whole path
        let command = |hook: &Value| hook["hooks"][0]["command"].as_str().map(str::to_string).filter(|text| text.contains(&words));
        let found = listed.iter().find_map(|hook| Some((hook["matcher"].as_str()?, command(hook)?)));
        let (sees, mut command) = found.unwrap_or_else(|| panic!("no hook starts the {} guard", guard.name));
        if ran != asked {
            let (before, after) = command.split_once(&words).expect("it is in there");
            let around = before.trim_end().rsplit_once(' ').map_or("", |(around, _program)| around);
            command = format!("{around} {}{after}", guard.command(&asked, Path::new(""), work).join(" "));
        }
        Hook { name: guard.name, sees: Regex::new(&format!("^(?:{sees})$")).expect("a matcher is a pattern"), command }
    };
    guards::of(&asked).guards.iter().map(hook).collect()
}
