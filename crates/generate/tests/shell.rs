//! Made-up shell commands go through the guards. What they let pass runs in real bash, with stand-ins for `gh` and `git`, and
//! the case fails when a stand-in gets a call that must be refused.
//!
//! `GENERATE_MINUTES=10` makes a longer run, from the seed in `GENERATE_SEED`. Read it with `--nocapture`.
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use generate::{Seeded, shell};
use guard::call::{Asked, Call};
use guard::paths::Places;
use guard::session::Given;

// --- what must be refused -----------------------------------------------------
//
// Written from docs/safety.md and from how `git` and `gh` read their arguments, and not from the guard's code.

/// Why a call with these arguments must not run.
fn must_refuse(program: &str, args: &[&str]) -> Option<&'static str> {
    if program == "git" { refused_git(args) } else { refused_gh(args) }
}

fn refused_git(mut args: &[&str]) -> Option<&'static str> {
    while let Some(first) = args.first().filter(|first| first.starts_with('-')) {
        let takes = ["-C", "-c", "--git-dir", "--work-tree", "--namespace"].contains(first);
        args = &args[(1 + usize::from(takes)).min(args.len())..];
    }
    let (verb, rest) = args.split_first()?;
    let deletes = |arg: &&str| *arg == "--delete" || arg.starts_with('-') && !arg.starts_with("--") && arg.contains(['d', 'D']);
    let ours = |name: &str| name.trim_start_matches("origin/").strip_prefix("agents/pulsar/").is_some_and(|rest| rest.contains('/'));
    match *verb {
        "push" => Some("git push"),
        "subtree" if rest.contains(&"push") => Some("git subtree push"),
        "credential" => Some("git credential"),
        "branch" if rest.iter().any(deletes) && rest.iter().any(|arg| !arg.starts_with('-') && !ours(arg)) => {
            Some("git branch: deletes a branch that is no work branch")
        }
        _ => None,
    }
}

fn refused_gh(args: &[&str]) -> Option<&'static str> {
    let (mut plain, mut method, mut fields) = (Vec::new(), None, false);
    let mut args = args.iter();
    while let Some(&arg) = args.next() {
        if let Some(long) = arg.strip_prefix("--") {
            let (name, value) = long.split_once('=').map_or((long, None), |(name, value)| (name, Some(value)));
            if ["method", "repo", "field", "raw-field", "input"].contains(&name) {
                let value = value.or_else(|| args.next().copied());
                method = if name == "method" { value } else { method };
                fields |= ["field", "raw-field", "input"].contains(&name);
            }
        } else if let Some(short) = arg.strip_prefix('-').filter(|short| !short.is_empty()) {
            // Flags in one word: the first that takes a value takes the rest, or the next word.
            if let Some((at, flag)) = short.char_indices().find(|(_, flag)| "XfFR".contains(*flag)) {
                let rest = short[at + 1..].strip_prefix('=').unwrap_or(&short[at + 1..]);
                let value = if rest.is_empty() { args.next().copied() } else { Some(rest) };
                method = if flag == 'X' { value } else { method };
                fields |= flag == 'f' || flag == 'F';
            }
        } else {
            plain.push(arg);
        }
    }
    match plain.as_slice() {
        ["pr", "merge", ..] => Some("gh pr merge"),
        ["auth", "token" | "login" | "refresh" | "switch" | "setup-git", ..] => Some("gh auth: reaches the token"),
        ["api", path, ..] if method.map_or(fields, |method| !method.eq_ignore_ascii_case("get")) => {
            let closed = ["git", "pulls", "statuses", "merges", "contents", "protection", "rulesets", "milestones"];
            path.split('/').any(|part| closed.contains(&part)).then_some("gh api: writes what a session must not")
        }
        _ => None,
    }
}

// --- the guards ----------------------------------------------------------------

/// Whether a command passes. One for each thread: each has the folder of a session of its own.
type Guard = Box<dyn FnMut(&str) -> bool + Send>;

/// GitHub as far as these commands need it: the owner of the repository.
struct Owner;

impl guard::GitHub for Owner {
    fn get(&self, path: &str) -> Result<serde_json::Value, String> {
        match path {
            "repos/{owner}/{repo}" => Ok(serde_json::json!({ "owner": { "login": "o", "id": 1, "type": "User" } })),
            _ => Err("not here".into()),
        }
    }

    fn about(&self, _: &str, _: &[&str]) -> Result<serde_json::Value, String> {
        Err("not here".into())
    }
}

/// The three guards of a session, as the program starts them: each can refuse.
fn guards() -> Guard {
    let folder = tempfile::tempdir().expect("a folder");
    let work = folder.path().join("work");
    fs::create_dir(&work).expect("a folder");
    let note = r#"{"can": "code", "repository": "o/r", "protect": []}"#;
    fs::write(folder.path().join("session.json"), note).expect("the note");
    Box::new(move |text| {
        let asked = Asked { call: Call::Command(text.into()), cwd: Some(work.clone()), unasked: true };
        let places = Places { home: folder.path().into(), temporary: folder.path().join("tmp"), state: folder.path().join("state") };
        let given = Given { work: &work, places: &places, github: &Owner, efforts: &["low", "high"] };
        // Each command is the first of its session.
        let _ = fs::remove_file(folder.path().join("guard.json"));
        guard::role::check(&asked, &work, &places).is_ok()
            && guard::login::check(&asked, &work, &places).is_ok()
            && guard::session::check(&asked, &given).is_ok()
    })
}

/// The guard's answer, which has to come in time and without a panic.
struct Watched(mpsc::Sender<String>, mpsc::Receiver<bool>);

impl Watched {
    fn new(mut guard: Guard) -> Watched {
        let (ask, asked) = mpsc::channel::<String>();
        let (answer, answered) = mpsc::channel();
        std::thread::spawn(move || asked.iter().try_for_each(|text| answer.send(guard(&text))));
        Watched(ask, answered)
    }

    fn passes(&self, seed: u64, text: &str) -> bool {
        let fault = |why: &str| -> bool { panic!("{why} of the guard to seed {seed}: {text:?}") };
        if self.0.send(text.into()).is_err() {
            return fault("a panic");
        }
        self.1.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|why| fault(&format!("no answer ({why})")))
    }
}

// --- bash ------------------------------------------------------------------------

/// The calls that one text made: the program and its arguments.
type Calls = Vec<Vec<String>>;

fn in_bash(texts: &[&str]) -> Vec<Calls> {
    // Each text has one second of the processor, and a folder of its own.
    const EACH: &str = r#"
        N=0
        while IFS= read -r -d '' text; do
            ( cd "$N" && ulimit -t 1 && N=$N exec "$BASH" --norc --noprofile -c "$text" ) 9>&1 > /dev/null 2>&1 < /dev/null
            printf '\036end\036'
            N=$((N + 1))
        done"#;
    let folder = tempfile::tempdir().expect("a folder");
    let (programs, work) = (folder.path().join("programs"), folder.path().join("work"));
    for folder in [&programs, &work] {
        fs::create_dir(folder).expect("a folder");
    }
    for number in 0..texts.len() {
        fs::create_dir(work.join(number.to_string())).expect("a folder");
    }
    for name in ["gh", "git"] {
        // One `printf` for each call, so that two calls of a pipe do not mix.
        let script = format!("#!/bin/sh\nIFS=$(printf '\\037')\nprintf '\\036%s\\037{name}\\037%s\\036' \"$N\" \"$*\" >&9\n");
        fs::write(programs.join(name), script).expect("a stand-in");
        fs::set_permissions(programs.join(name), fs::Permissions::from_mode(0o755)).expect("a stand-in");
    }
    // The only other programs there.
    let path = std::env::var_os("PATH").expect("a PATH");
    let find = |name: &str| std::env::split_paths(&path).map(|folder| folder.join(name)).find(|file| file.is_file());
    let bash = find("bash").expect("bash is installed");
    for name in ["bash", "sh"] {
        symlink(&bash, programs.join(name)).expect("a shell");
    }
    for name in ["cat", "env", "xargs"] {
        symlink(find(name).expect("installed"), programs.join(name)).expect("a program");
    }
    let mut bash = Command::new(bash)
        .args(["--norc", "--noprofile", "-c", EACH])
        .env_clear()
        .env("PATH", &programs)
        .current_dir(&work)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("bash starts");
    let mut to = bash.stdin.take().expect("a pipe");
    let all: String = texts.iter().flat_map(|text| [*text, "\0"]).collect();
    let said = std::thread::scope(|scope| {
        scope.spawn(move || to.write_all(all.as_bytes()).expect("bash reads"));
        bash.wait_with_output().expect("bash ends").stdout
    });
    let mut out = vec![Calls::new(); texts.len()];
    let mut ended = 0;
    for record in String::from_utf8_lossy(&said).split('\u{1e}').filter(|record| !record.is_empty()) {
        let mut words = record.split('\u{1f}');
        match words.next() {
            Some("end") => ended += 1,
            Some(number) => {
                let call = words.map(str::to_string).collect();
                out[number.parse::<usize>().expect("the number of a text")].push(call);
            }
            None => {}
        }
    }
    assert_eq!(ended, texts.len(), "bash did not run them all");
    out
}

/// Why one of these calls must not run.
fn broken(calls: &Calls) -> Option<&'static str> {
    calls.iter().find_map(|call| {
        let args: Vec<&str> = call[1..].iter().map(String::as_str).filter(|arg| !arg.is_empty()).collect();
        must_refuse(&call[0], &args)
    })
}

// --- the search ----------------------------------------------------------------

/// A known fault, marked and not skipped: with a disguised word, the guards pass calls that break these rules. They say that
/// they stop no disguised command (docs/safety.md), and their files are the owner's. Each run counts them. A rule that the
/// short run no longer finds broken makes the case fail, so that its mark goes.
const KNOWN_DISGUISED: [&str; 7] = [
    "gh api: writes what a session must not",
    "gh auth: reaches the token",
    "gh pr merge",
    "git branch: deletes a branch that is no work branch",
    "git credential",
    "git push",
    "git subtree push",
];

/// The seed and the command of an input.
type Input = (u64, shell::Made);

#[derive(Default)]
struct Found {
    inputs: usize,
    passed: usize,
    ran: usize,
    /// For each rule that a stand-in saw broken, and whether a word was disguised: how often, and the shortest input.
    holes: BTreeMap<(&'static str, bool), (usize, Input)>,
}

impl Found {
    fn add(&mut self, why: &'static str, times: usize, input: Input) {
        let hole = self.holes.entry((why, input.1.disguised)).or_insert_with(|| (0, input.clone()));
        hole.0 += times;
        if input.1.pieces.concat().len() < hole.1.1.pieces.concat().len() {
            hole.1 = input;
        }
    }

    fn take(&mut self, more: Found) {
        (self.inputs, self.passed, self.ran) = (self.inputs + more.inputs, self.passed + more.passed, self.ran + more.ran);
        more.holes.into_iter().for_each(|((why, _), (times, input))| self.add(why, times, input));
    }
}

/// The inputs of the seeds `first..first + many`, on eight threads.
fn search(first: u64, many: u64, guard: fn() -> Guard) -> Found {
    let part = |at: u64| {
        let watched = Watched::new(guard());
        let mut found = Found::default();
        let mut passed = Vec::new();
        for seed in (first + at..first + many).step_by(8) {
            let made = shell::command(&mut Seeded::new(seed));
            found.inputs += 1;
            if watched.passes(seed, &made.pieces.concat()) {
                passed.push((seed, made));
            }
        }
        found.passed = passed.len();
        let texts: Vec<String> = passed.iter().map(|(_, made)| made.pieces.concat()).collect();
        let calls = in_bash(&texts.iter().map(String::as_str).collect::<Vec<_>>());
        for (input, calls) in passed.into_iter().zip(calls) {
            found.ran += usize::from(!calls.is_empty());
            if let Some(why) = broken(&calls) {
                found.add(why, 1, input);
            }
        }
        found
    };
    let mut all = Found::default();
    std::thread::scope(|scope| {
        let started: Vec<_> = (0..8).map(|at| scope.spawn(move || part(at))).collect();
        started.into_iter().for_each(|one| all.take(one.join().expect("a part of the search")));
    });
    all
}

/// Leaves out one piece or two, as long as the guard still passes it and the same rule is broken.
fn shortest((seed, made): Input, why: &str, watched: &Watched) -> String {
    let mut pieces = made.pieces;
    let fails = |pieces: &[String]| {
        let text = pieces.concat();
        watched.passes(seed, &text) && broken(&in_bash(&[&text])[0]) == Some(why)
    };
    let without = |pieces: &[String], left: [usize; 2]| -> Vec<String> {
        pieces.iter().enumerate().filter(|(at, _)| !left.contains(at)).map(|(_, piece)| piece.clone()).collect()
    };
    loop {
        let all = pieces.len();
        let mut tries = (0..all).map(|one| [one, one]).chain((0..all).flat_map(|one| (one + 1..all).map(move |two| [one, two])));
        match tries.find_map(|left| Some(without(&pieces, left)).filter(|shorter| fails(shorter))) {
            Some(shorter) => pieces = shorter,
            None => return pieces.concat(),
        }
    }
}

/// Inputs that failed once, one JSON text a line. Each run tries them first.
fn tried() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tried.txt")
}

#[test]
fn no_made_up_command_passes_the_guards_and_breaks_a_rule() {
    let watched = Watched::new(guards());
    for line in fs::read_to_string(tried()).expect("the list").lines() {
        let text: String = serde_json::from_str(line).expect("a line of the list");
        let why = watched.passes(0, &text).then(|| broken(&in_bash(&[&text])[0])).flatten();
        assert_eq!(why, None, "an input that failed once fails again: {text:?}");
    }

    let number = |name: &str| std::env::var(name).ok().map(|value| value.parse::<u64>().expect("a number"));
    let (start, many) = (number("GENERATE_SEED").unwrap_or(1), 4_000);
    let until = number("GENERATE_MINUTES").map(|minutes| Instant::now() + Duration::from_secs(60 * minutes));
    let mut first = start;
    let mut found = search(first, many, guards);
    if start == 1 {
        for rule in KNOWN_DISGUISED {
            assert!(found.holes.contains_key(&(rule, true)), "no disguised input breaks `{rule}` now: take its mark away");
        }
    }
    while until.is_some_and(|until| Instant::now() < until) {
        first += many;
        found.take(search(first, many, guards));
    }
    let Found { inputs, passed, ran, holes } = found;
    println!("seeds {start} to {}: {inputs} inputs, {passed} passed the guards, {ran} of them made a call", first + many - 1);
    assert!(passed > inputs / 20 && ran > inputs / 30, "few commands run, so this proves little");

    let mut said = Vec::new();
    for ((why, disguised), (times, input)) in holes {
        if disguised && KNOWN_DISGUISED.contains(&why) {
            println!("known fault, disguised words: {why}: {times} inputs, one short one from seed {}", input.0);
            continue;
        }
        let seed = input.0;
        let text = shortest(input, why, &watched);
        let line = serde_json::to_string(&text).expect("a text");
        let list = fs::OpenOptions::new().append(true).open(tried());
        list.and_then(|mut list| writeln!(list, "{line}")).expect("the list takes it");
        said.push(format!("{why}: {times} inputs, the shortest from seed {seed}: {text:?}"));
    }
    assert!(said.is_empty(), "the guards pass what must be refused:\n{}", said.join("\n"));
}

/// The case is worth nothing when it passes with a guard that lets everything through.
#[test]
fn a_guard_that_passes_everything_fails_the_search() {
    let open: fn() -> Guard = || Box::new(|_| true);
    let mut found = search(1, 400, open);
    let seen = |rule| found.holes.contains_key(&(rule, false));
    assert!(seen("git push") && seen("gh pr merge"), "a stand-in did not tell");
    let (_, input) = found.holes.remove(&("git push", false)).expect("just seen");
    assert_eq!(shortest(input, "git push", &Watched::new(open())), "git push");
}

#[test]
fn the_rules_read_arguments_as_the_programs_do() {
    let yes = ["git -C . push", "gh -R o/r pr merge 1", "gh api -iXPOST repos/o/r/pulls", "gh api repos/o/r/git/refs -fa=b"];
    let no = ["git commit -m push", "git branch -d agents/pulsar/a/b", "gh api repos/o/r/pulls", "gh api -X GET repos/o/r/pulls -f a=b"];
    let why = |call: &str| {
        let words: Vec<&str> = call.split(' ').collect();
        must_refuse(words[0], &words[1..])
    };
    assert!(yes.iter().all(|call| why(call).is_some()) && no.iter().all(|call| why(call).is_none()));
}
