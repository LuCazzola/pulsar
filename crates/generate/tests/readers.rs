//! Generated input goes to each reader of data that a stranger, an agent or a thief of the token can write. Each case fails
//! on a panic, a read that does not end, another value at a second read, or too much memory. `READERS` names them all.
//! The local app is tried from outside, in `tests/contract/tests/app_repositories.rs`.
//!
//! `GENERATE_MINUTES=10` makes a longer run, from the seed in `GENERATE_SEED`. Read it with `--nocapture`.
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use base::Computer;
use base::systemd::Systemd;
use contract::GitHub;
use contract::github::{CLIENT_ID, key};
use desk::hands::Environment;
use desk::{Hands, Locks, Moment, Name};
use generate::hostile::{Case, Read};
use github::api::Api;
use jiff::Timestamp;
use jiff::civil::date;
use serde_json::{Value, json};

/// How many inputs the short run makes for a reader of bytes in memory, and for one that reads a file.
const MEMORY_INPUTS: u64 = 3_000;
const FILE_INPUTS: u64 = 600;
const PROJECT: &str = "https://github.com/acme/demo.git";

fn here(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn case(name: &str, goods: &[&str], inputs: u64, read: impl FnMut(&[u8]) -> Read + Send + 'static) {
    let goods = goods.iter().map(|good| good.as_bytes().to_vec()).collect();
    let (tried, last) = (here("tests/hostile.txt"), Path::new(env!("CARGO_TARGET_TMPDIR")));
    Case { name, goods, tried: &tried, last, inputs }.run(read);
}

fn words(input: &[u8]) -> Option<&str> {
    std::str::from_utf8(input).ok()
}

fn json_in(input: &[u8]) -> Option<Value> {
    serde_json::from_slice(input).ok()
}

/// A computer in a folder of its own, for a reader of the state or of the settings.
fn computer() -> (tempfile::TempDir, Computer) {
    let folder = tempfile::tempdir().expect("a folder");
    let at = folder.path();
    let timer = Systemd { units: at.join("units"), live: false };
    let computer = Computer::at(at, at.join("state"), at.join("config"), timer, vec![]);
    (folder, computer)
}

/// A reader of one file of a computer: each input becomes that file.
fn of_file(name: &str, goods: &[&str], at: impl Fn(&Computer) -> PathBuf, read: impl Fn(&Computer) -> Read + Send + 'static) {
    let (folder, computer) = computer();
    let file = at(&computer);
    // As pulsar makes them, whatever this computer gives a new file: the file of a place is taken only when it is private.
    let around = file.parent().expect("its folder");
    fs::create_dir_all(around).expect("the folder");
    fs::write(&file, "").expect("the file");
    fs::set_permissions(around, Permissions::from_mode(0o700)).expect("the rights of the folder");
    fs::set_permissions(&file, Permissions::from_mode(0o600)).expect("the rights of the file");
    case(name, goods, FILE_INPUTS, move |input| {
        let _keep = &folder;
        fs::write(&file, input).expect("the file");
        read(&computer)
    });
}

// --- requests of the page -------------------------------------------------------

const ID: &str = "0b5f3d9a-1111-2222-3333-444455556666";
const MADE: &str = "2026-03-01T10:00:00Z";

/// One request of each kind, as the page sends it.
fn requests_of_the_page() -> Vec<String> {
    let since = "2026-03-01T09:00:00Z";
    let talk = "0b5f3d9a-1111-2222-3333-444455556667";
    let all = [
        json!({"do": "pause"}),
        json!({"do": "resume"}),
        json!({"do": "run-once", "constellation": "dev-squad"}),
        json!({"do": "stop", "constellation": "dev-squad"}),
        json!({"do": "stop-round", "constellation": "dev-squad"}),
        json!({"do": "stop-undo", "constellation": "dev-squad"}),
        json!({"do": "constellation-agents", "constellation": "mine", "agents": []}),
        json!({"do": "constellation-remove", "constellation": "mine"}),
        json!({"do": "constellation-back", "constellation": "mine"}),
        json!({"do": "milestone-close", "number": 4}),
        json!({"do": "talk-start", "talk": talk, "about": "new", "wish": "a goal"}),
        json!({"do": "talk-create", "talk": talk}),
        json!({"do": "talk-cancel", "talk": talk}),
        json!({"do": "job-stop", "job": "j0123abcd"}),
        json!({"do": "job-ask", "job": "j0123abcd", "text": "why?"}),
        json!({"do": "answer", "ask": "issue-7", "value": "yes", "head": "0123456789abcdef0123456789abcdef01234567"}),
        json!({"do": "set", "constellation": "dev-squad", "agent": "builder", "key": "max_tasks", "value": 3}),
        json!({"do": "set", "constellation": "dev-squad", "agent": null, "key": "on", "value": true}),
        json!({"do": "restless", "constellation": "dev-squad", "until": since, "prefer": null}),
        json!({"do": "another", "constellation": "dev-squad", "until": since, "prefer": 3, "after": since}),
        json!({"do": "copy-stop", "constellation": "dev-squad", "started": since, "undo": false}),
        json!({"do": "restless-stay", "constellation": "dev-squad", "until": since, "prefer": null}),
        json!({"do": "restless-task", "constellation": "dev-squad", "task": 437, "until": since}),
        json!({"do": "team", "agents": ["builder", "reviewer"], "task": 437, "until": since}),
        json!({"do": "constellation-add", "constellation": "mine", "does": "it builds", "schedule": "", "agents": ["builder"]}),
        json!({"do": "task-line", "number": 4, "mark": ""}),
        json!({"do": "rank", "order": [[1, 2], [3]]}),
        json!({"do": "milestone-due", "number": 4, "due": "2026-04-01"}),
        json!({"do": "milestone-way", "number": 4, "branch": "", "next": "", "ask": "never"}),
        json!({"do": "talk-answer", "talk": talk, "count": 1, "value": "the second"}),
        json!({"do": "ask-about", "item": "pull-9", "text": "why?", "at": 2.5}),
        json!({"do": "take-back", "number": 9, "reason": "it is too slow"}),
        json!({"do": "supervisor-off", "started": since}),
        json!({"do": "line-back", "line": "o7-8"}),
        json!({"do": "news-close", "news": "refused", "since": since, "device": "a1b2c3d4a1b2c3d4"}),
        json!({"do": "messages", "on": true, "quiet": "22:00-07:00"}),
        json!({"do": "write-to-watch", "text": "how is it going?"}),
        json!({"do": "advice-back", "number": 7, "head": "0123456789abcdef0123456789abcdef01234567"}),
    ];
    let whole = |mut one: Value| {
        for (key, value) in [("v", json!(1)), ("id", json!(ID)), ("made", json!(MADE))] {
            one[key] = value;
        }
        one.to_string()
    };
    all.into_iter().map(whole).collect()
}

fn request_of_the_page() {
    let id = requests::shape::Id::of(ID).expect("an id");
    let now: Timestamp = MADE.parse().expect("a time");
    let goods = requests_of_the_page();
    // The keys of each kind, as a whole request of it has them. So the goods hold one of every kind.
    let mut known: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for good in &goods {
        let given: serde_json::Map<String, Value> = serde_json::from_str(good).expect("a request");
        let keys = given.keys().cloned().chain(["device".to_string()]);
        known.entry(given["do"].as_str().expect("its kind").to_string()).or_default().extend(keys);
    }
    let all: BTreeSet<String> = requests::shape::kinds().map(String::from).collect();
    assert_eq!(known.keys().cloned().collect::<BTreeSet<_>>(), all, "each kind of request needs a good one here");
    let goods: Vec<&str> = goods.iter().map(String::as_str).collect();
    case("page-request", &goods, MEMORY_INPUTS, move |input| {
        let request = requests::Request::read(input, &id, now, now).ok()?;
        let given = json_in(input).expect("a request that was read is JSON");
        let odd: Vec<&String> = given.as_object().expect("an object").keys().filter(|key| !known[request.kind].contains(*key)).collect();
        assert!(odd.is_empty(), "a request of `{}` was read with the keys {odd:?}", request.kind);
        Some(format!("{request:?}"))
    });
}

// --- sealed files ---------------------------------------------------------------

/// No changed byte opens, and no other bytes do.
fn sealed(what: &'static str) {
    let keys = page::secret::Secret::new().expect("a secret").keys();
    let other = page::secret::Secret::new().expect("a secret").keys();
    let seal = |keys: &page::secret::Keys| match what {
        "state" => keys.seal_state("here", b"{\"state\": 1}"),
        "request" => keys.seal_request("here", ID, b"{\"do\": \"pause\"}"),
        _ => keys.seal_picture("here", "a.png", b"picture"),
    };
    let open = move |keys: &page::secret::Keys, file: &[u8]| match what {
        "state" => keys.open_state("here", file),
        "request" => keys.open_request("here", ID, file),
        _ => keys.open_picture("here", "a.png", file),
    };
    let file = seal(&keys).expect("sealed");
    assert!(open(&keys, &file).is_some(), "{what} does not open");
    assert_eq!(open(&other, &file), None, "{what} opens with another secret");
    for at in 0..file.len() {
        for bit in [1, 0x80] {
            let mut changed = file.clone();
            changed[at] ^= bit;
            assert_eq!(open(&keys, &changed), None, "{what} opens with byte {at} changed");
        }
    }
    let goods = vec![file.clone()];
    let (tried, last) = (here("tests/hostile.txt"), Path::new(env!("CARGO_TARGET_TMPDIR")));
    Case { name: &format!("sealed-{what}"), goods, tried: &tried, last, inputs: MEMORY_INPUTS }.run(move |input| {
        let opened = open(&keys, input);
        assert!(input == file || opened.is_none(), "another file than the sealed one opens");
        opened.map(|bytes| format!("{bytes:?}"))
    });
}

fn sealed_state() {
    sealed("state");
}

fn sealed_request() {
    sealed("request");
}

fn sealed_picture() {
    sealed("picture");
}

fn typed_code() {
    let code = page::secret::Secret::new().expect("a secret").code();
    case("typed-code", &[&code], MEMORY_INPUTS, |input| page::secret::Secret::from_code(words(input)?).map(|secret| secret.code()));
}

// --- state files of this computer --------------------------------------------------

fn routine_file() {
    let good = r#"{"id": "demo-builder", "repo": "demo", "url": "git@github.com:acme/demo.git", "agent": "builder", "can": "code", "schedule": "", "max_tasks": 2}"#;
    of_file(
        "routine",
        &[good],
        |computer| base::routines::path_of(computer, "demo-builder"),
        |computer| base::routines::load(computer, "demo-builder").ok().map(|routine| format!("{:?}", routine.0)),
    );
}

fn local_file() {
    let good = "copies = 2\n[agents.builder]\nmodel = \"opus\"\nmax_tasks = 3\n[constellations.dev-squad]\norder = [\"builder\"]\n[constellations.dev-squad.agents.builder]\neffort = \"high\"\n";
    of_file(
        "local-settings",
        &[good],
        |computer| base::local::path(computer, "demo"),
        |computer| base::local::read(computer, "demo").ok().map(|local| format!("{local:?}")),
    );
}

fn run_record() {
    let good = r#"{"outcome": "success", "started": "2026-03-01T10:00:00+01:00", "ended": "2026-03-01T11:00:00+01:00", "cost_usd": 1.5}"#;
    let run = |computer: &Computer| base::runs::folder(computer, "demo-builder").join("20260301-100000");
    of_file(
        "run-record",
        &[good],
        move |computer| run(computer).join("meta.json"),
        move |computer| base::runs::record(&run(computer)).ok().flatten().map(|record| format!("{:?}", record.table())),
    );
}

fn run_wish() {
    of_file(
        "run-wish",
        &[r#"{"after": "round"}"#],
        |computer| base::runs::wish_path(computer, "demo-builder"),
        |computer| base::runs::wish(computer, "demo-builder").ok().flatten().map(|after| format!("{after:?}")),
    );
}

fn trouble_note() {
    let note = r#"{"build": {"text": "no state", "since": "2026-03-01T10:00:00Z", "until": "2999-01-01T00:00:00Z"}}"#;
    of_file(
        "trouble-note",
        &[note],
        |computer| computer.state.join("page/demo/trouble.json"),
        |computer| {
            let noted = base::trouble::noted(computer, "demo");
            (!noted.is_empty()).then(|| format!("{noted:?} {}", base::trouble::under(computer, "demo", "build")))
        },
    );
}

/// What the person told the squads, in the runner's own state.
fn told_book() {
    let book = r#"{"last": 1, "all": [{"id": "t1", "squad": "night", "task": 5, "text": "one", "has": ["a"], "back": false}]}"#;
    of_file(
        "told-book",
        &[book],
        |computer| computer.state.join("told/demo.json"),
        |computer| {
            base::told::add(computer, "demo", "night", 5, "two").ok()?;
            base::told::hear(computer, "demo", "night", "b", false).ok().map(|lines| format!("{lines:?}"))
        },
    );
}

// --- records of jobs ------------------------------------------------------------

fn job_record() {
    let good = r#"{"id": "j0123abcd", "asked": "2026-03-01T10:00:00Z", "name": "train", "run": ["python", "train.py"], "hours": 2.0, "results": "out", "issue": 5}"#;
    of_file(
        "job-record",
        &[good],
        |computer| jobs::store::folder(computer).join("j0123abcd/job.json"),
        |computer| jobs::store::read(computer, "j0123abcd").ok().flatten().map(|job| format!("{job:?}")),
    );
}

fn job_wanted() {
    let wanted = r#"{"name": "train", "run": ["python", "train.py"], "hours": 2, "results": "out/", "progress": "step {n}/{of}", "issue": 5, "sha": "0123456789abcdef0123456789abcdef01234567"}"#;
    case("job-wanted", &[wanted], MEMORY_INPUTS, |input| {
        jobs::asked::Wanted::read(&json_in(input)?).ok().map(|wanted| format!("{wanted:?}"))
    });
}

fn job_act() {
    case("job-act", &[r#"{"act": "log", "id": "j0123abcd"}"#, r#"{"act": "places"}"#], MEMORY_INPUTS, |input| {
        jobs::asked::Act::read(&json_in(input)?).ok().map(|act| format!("{act:?}"))
    });
}

// --- settings --------------------------------------------------------------------

fn settings() {
    let config = "version = \"0.4.0\"\n[checks]\nrust = \"cargo test\"\n[protect]\npaths = [\"a\", \"b/\"]\n[budget]\nrun_usd = 25\n";
    case("settings", &[config], MEMORY_INPUTS, |input| base::tables::parse(words(input)?).ok().map(|table| format!("{table:?}")));
}

fn constellation_file() {
    let squad = "description = \"Build.\"\nfirst = [\"planner\"]\nmax_rounds = 3\nschedule = \"*-*-* 01:00:00\"\n[branches.build]\nagents = [\"builder\", \"reviewer\"]\n";
    let known: Vec<String> = ["planner", "builder", "reviewer"].map(String::from).into();
    case("constellation", &[squad], MEMORY_INPUTS, move |input| {
        let source = base::team::Source { place: "the file".into(), text: words(input)?.to_string() };
        base::team::Constellation::read(&source, &known, &[], &[]).ok().map(|one| format!("{one:?}"))
    });
}

fn agent_file() {
    let agent = "---\nname: builder\ncan: code\nmax_tasks: 3 # a wish\n---\nBuild one task.\n";
    case("agent", &[agent], MEMORY_INPUTS, |input| Some(format!("{:?}", base::team::parse_agent(words(input)?))));
}

fn team_file() {
    let team = r#"{"pulsar_team": 1, "agents": {"mine": {"can": "code", "model": "opus", "effort": "high", "max_minutes": "60", "max_tasks": "1", "text": "Build."}}, "constellations": {"own": {"agents": ["mine"]}}, "methods": {"short": "Do it."}}"#;
    let file = |computer: &Computer| computer.home.join("team.json");
    of_file("team", &[team], file, move |computer| {
        let team = base::teamfile::Team::read(file(computer).to_str()?).ok()?;
        Some(team.in_plain_words())
    });
}

fn place_file() {
    let good = "kind = \"ssh\"\nprojects = [\"acme/demo\"]\n[private]\nssh = \"gpu\"\nfolder = \"~/jobs\"\n[box]\nkind = \"bwrap\"\nnetwork = false\n[limits]\njobs = 1\nhours = 24\ngpus = 0\ngpu_hours_week = 0\ndisk_gb = 50\n";
    let name = || jobs::place::Nickname::new("far").expect("a name");
    of_file(
        "place",
        &[good],
        move |computer| jobs::place::file_of(computer, &name()),
        move |computer| jobs::place::Place::read(computer, &name()).ok().map(|place| format!("{} {:?}", place.digest(), place.shares())),
    );
}

/// Its notes and its report are words of an agent.
fn supervisor_note() {
    let good = r#"{"started": 1, "ends": 2, "ended": 2, "notes": ["the gardener is idle"], "report": {"decided": "a", "waiting": "b", "wrong": "c"}, "seen": "{\"board\": {\"missing\": []}}"}"#;
    let file = |computer: &Computer| computer.state.join("supervisor").join("demo.json");
    of_file("supervisor", &[good], file, |computer| {
        base::supervisor::Watch::of(computer, "demo").ok().flatten().map(|watch| format!("{watch:?} {}", watch.seen_board()))
    });
}

// --- answers of GitHub -----------------------------------------------------------

fn github_issue() {
    let issue = r#"{"number": 7, "node_id": "I_1", "title": "A task", "body": "Do it.", "user": {"login": "o", "id": 1, "type": "User"}, "state": "open", "labels": [{"name": "idea"}], "milestone": {"number": 1, "title": "Goal"}, "comments": 2}"#;
    case("github-issue", &[issue], MEMORY_INPUTS, |input| {
        github::data::read::<github::data::Issue>(json_in(input)?, "issues/7").ok().map(|issue| format!("{issue:?}"))
    });
}

fn milestone_text() {
    let goal = "# It starts in two minutes\nDue: 2026-04-01\n\n## Outcome\nA person starts it in two minutes.\n\n## Scope\n- the start\n\n## Not in scope\n- the rest\n\n## Done when\n- [ ] a case shows it\n";
    case("milestone-text", &[goal, "# Goal\nDue: none\nBranch: agents/pulsar/x\nRank: 1\n"], MEMORY_INPUTS, |input| {
        let text = words(input)?;
        let way = github::way::Way::of_text(text, "main").ok();
        let read = github::milestones::Milestone::read(text, date(2026, 3, 1)).ok();
        (way.is_some() || read.is_some()).then(|| format!("{way:?} {read:?}"))
    });
}

fn blocks_of_comments() {
    let block = "A question.\n<!-- pulsar-ask {\"kind\": \"choice\", \"title\": \"Which?\"} -->\n";
    case("comment-block", &[block], MEMORY_INPUTS, |input| {
        github::blocks::read::<Value>("ask", words(input)?).map(|value| value.to_string())
    });
}

// --- locks on GitHub --------------------------------------------------------------

/// Each input costs some calls of git, so a lock gets fewer than a reader of bytes.
const LOCK_INPUTS: u64 = 40;

/// The message of a lock is anybody's text, of any bytes. It is read as `Locks::held` does it: from a repository that stands
/// for GitHub. Each lock is shown, by a short line of plain characters.
fn lock_on_github() {
    let folder = tempfile::tempdir().expect("a folder");
    let at = folder.path().to_path_buf();
    let bare = at.join("github.git");
    let settings = format!("[url \"{}\"]\n\tinsteadOf = {PROJECT}\n", bare.display());
    fs::write(at.join("gitconfig"), settings).expect("a file");
    fs::create_dir(&bare).expect("a folder");
    let git = |folder: &Path, args: &[&str], input: &[u8]| {
        let mut git = Command::new("git");
        git.args(args).current_dir(folder);
        let said = base::programs::answer_to(git, input, Some(60));
        assert!(said.ok, "git {args:?}: {}", said.err);
        said.text()
    };
    git(&bare, &["init", "-q", "--bare", "."], b"");
    let tree = git(&bare, &["hash-object", "-t", "tree", "-w", "/dev/null"], b"");
    for (file, text) in [("demo.app.env", format!("CLIENT_ID={CLIENT_ID}\n")), ("demo.app.pem", key().0.clone())] {
        base::files::write_whole(&at.join("config").join(file), &text).expect("a file");
    }
    let timer = Systemd { units: at.join("units"), live: false };
    let computer = Computer::at(&at, at.join("state"), at.join("config"), timer, vec![]);
    let server = GitHub::start();
    let env = [("PATH", std::env::var("PATH").expect("a PATH")), ("HOME", at.display().to_string())]
        .into_iter()
        .chain([("GIT_CONFIG_GLOBAL", at.join("gitconfig").display().to_string()), ("GIT_CONFIG_NOSYSTEM", "1".into())]);
    let env = Environment::of(env.map(|(name, value)| (name.into(), value.into())));
    let hands = Hands::with(&computer, "demo", PROJECT, Api::at(&server.url()), env).expect("a token");
    let good =
        r#"{"owner": "0123456789abcdef/demo-builder", "computer": "far", "at": "2026-03-01T10:00:00Z", "sign": "0123", "person": "o"}"#;
    case("lock", &[good], LOCK_INPUTS, move |message| {
        let _keep = (&folder, &server);
        // A commit by hand: `git commit-tree` takes no message with a zero byte, and somebody else can write one.
        let head = format!("tree {tree}\nauthor x <x@x> 0 +0000\ncommitter x <x@x> 0 +0000\n\n");
        let commit = [head.as_bytes(), message].concat();
        let sign = git(&bare, &["hash-object", "-t", "commit", "-w", "--literally", "--stdin"], &commit);
        git(&bare, &["update-ref", "refs/pulsar/locks/issue-1", &sign], b"");
        let locks = Locks::with_clock(&computer, "demo", "demo-reader", || Ok(Moment { wall: 0.0, running: 0.0, start: "first".into() }));
        let held = locks.expect("the locks").held(&hands).expect("a lock that cannot be read stops no list");
        let [one] = &held[..] else { panic!("one lock, and {held:?}") };
        assert_eq!(one.name, Some(Name::Issue(1)));
        let odd = |c: char| c.is_control() || matches!(c, '`' | '<' | '>' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        assert!(!one.said.contains(odd), "{one:?}");
        assert!(one.said.chars().count() < 200, "{one:?}");
        Some(format!("{held:?}"))
    });
}

// --- what an agent's session writes --------------------------------------------------

fn requests_of_a_session() {
    let goods = [
        r#"{"do": "push", "branch": "agents/pulsar/builder/issue-1", "sha": "0123456789abcdef0123456789abcdef01234567", "was": "", "new": true, "force": false, "dry": false}"#,
        r#"{"do": "verdict", "number": 9, "sha": null, "approve": true, "reason": null, "body": "All pass."}"#,
        r#"{"do": "held"}"#,
    ];
    case("session-request", &goods, MEMORY_INPUTS, |input| desk::request::Request::read(input).ok().map(|request| format!("{request:?}")));
}

fn chart_of_an_agent() {
    let good = r#"{"type": "line", "x": ["a", 2], "series": [{"name": "loss", "values": [1.5, 0.25], "main": true}]}"#;
    case("chart", &[good], MEMORY_INPUTS, |input| page::chart::Chart::of_agent(input, "the chart").ok().map(|chart| format!("{chart:?}")));
}

// --- what an agent hands over ----------------------------------------------------

/// The text that the coding agent hands a hook before a tool call: its words are the agent's.
fn hook_input() {
    let goods = [
        r#"{"tool_name": "Bash", "tool_input": {"command": "git status"}, "cwd": "/tmp/w", "permission_mode": "default"}"#,
        r#"{"tool_name": "Agent", "tool_input": {"prompt": "x", "subagent_type": "fork"}, "cwd": ""}"#,
        r#"{"tool_name": "Glob", "tool_input": {"pattern": "**/*", "path": "/tmp"}, "cwd": "/tmp"}"#,
    ];
    case("hook-input", &goods, MEMORY_INPUTS, |input| guard::claude_code::read(words(input)?).ok().map(|asked| format!("{asked:?}")));
}

/// The note of a thing that a session shows.
fn shown_items() {
    let file = format!("{}.png", "a".repeat(64));
    let picture = json!({"task": 5, "title": "A list", "text": "It is new.", "kind": "image", "file": file}).to_string();
    let chart = r#"{"task": 5, "title": "A list", "text": "It is new.", "kind": "chart", "chart": {"type": "bar", "unit": "s", "x": ["a", "b"], "series": [{"name": "t", "values": [1, 2]}]}}"#;
    case("shown-item", &[&picture, chart], MEMORY_INPUTS, |input| {
        page::item::Item::read(json_in(input)?.as_object()?).ok().map(|item| format!("{item:?}"))
    });
}

/// Each reader, with the file that reads and the case that tries it. One test has one case, so that a long run of all takes
/// its minutes once. A new reader of outside data gets its line here. The
/// list below finds it: a source file that reads JSON or TOML for the first time fails until it is named.
macro_rules! readers {
    ($($case:ident: $($file:literal),+;)+) => {
        const READERS: &[&str] = &[$($($file),+),+];
        $(mod $case {
            #[test]
            fn takes_generated_input() {
                super::$case();
            }
        })+
    };
}

readers! {
    request_of_the_page: "requests/src/shape.rs";
    sealed_state: "page/src/secret.rs";
    sealed_request: "page/src/secret.rs";
    sealed_picture: "page/src/secret.rs";
    typed_code: "page/src/secret.rs";
    routine_file: "base/src/routines.rs", "base/src/files.rs";
    local_file: "base/src/local.rs";
    run_record: "base/src/files.rs", "base/src/runs.rs";
    run_wish: "base/src/files.rs";
    trouble_note: "base/src/trouble.rs";
    told_book: "base/src/told.rs";
    job_record: "jobs/src/store.rs";
    job_wanted: "jobs/src/asked.rs";
    job_act: "jobs/src/asked.rs";
    settings: "base/src/tables.rs";
    constellation_file: "base/src/team.rs";
    agent_file: "base/src/team.rs";
    team_file: "base/src/teamfile.rs";
    place_file: "jobs/src/place.rs";
    github_issue: "github/src/data.rs";
    milestone_text: "github/src/milestones.rs", "github/src/way.rs";
    blocks_of_comments: "github/src/blocks.rs";
    lock_on_github: "desk/src/locks.rs";
    requests_of_a_session: "desk/src/request.rs";
    chart_of_an_agent: "page/src/chart.rs";
    hook_input: "guard/src/claude_code.rs";
    shown_items: "page/src/item.rs", "page/src/store.rs";
    supervisor_note: "base/src/supervisor.rs";
}

/// The files that read JSON or TOML and have no generated input of their own yet. A file leaves this list when it gets a
/// case, and none enters it without a look at who writes what it reads. Who that is was not checked for each of these.
const NO_CASE: &[&str] = &[
    "base/src/claude_code.rs",
    "base/src/limit.rs",
    "base/src/old_runs.rs",
    "base/src/programs.rs",
    "base/src/sync.rs",
    "desk/src/clock.rs",
    "desk/src/code.rs",
    "desk/src/desk.rs",
    "desk/src/identity.rs",
    // Its own note of one decision, in the folder of the run, which no session can write. A damaged one refuses.
    "desk/src/review.rs",
    "desk/src/watch.rs",
    "github/src/app.rs",
    "github/src/ask.rs",
    "github/src/newapp.rs",
    "jobs/src/there.rs",
    "page/src/keep.rs",
    "page/src/known.rs",
    "page/src/publish.rs",
    "page/src/setup.rs",
    "pulsar/src/update.rs",
    "requests/src/in_state.rs",
    "requests/src/page_loop.rs",
    "requests/src/person.rs",
    "run/src/look.rs",
    "run/src/one.rs",
    // Its own count of a run's time, for the program that replaces it. No session can write there. One that cannot be read counts
    // as none: the run then goes by its time of day.
    "run/src/restless.rs",
    "session/src/cut.rs",
    "session/src/reach.rs",
    "session/src/scratch.rs",
    "setup/src/account.rs",
    "setup/src/doctor/page.rs",
    "setup/src/doctor/project.rs",
    "setup/src/plan.rs",
    "setup/src/remove.rs",
    "talk/src/interview.rs",
    "app/src/pipe.rs",    // tried from outside: tests/contract/tests/client_pipe.rs
    "app/src/serve.rs",   // tried from outside: tests/contract/tests/app_repositories.rs
    "client/src/door.rs", // both tried in crates/client/src/tests.rs
    "client/src/lib.rs",
    "client/src/tests.rs",
    "base/src/consent.rs",
    "base/src/copies.rs",
    "base/src/github.rs",
    "base/src/lines.rs",
    "base/src/places.rs",
    "base/src/repository.rs",
    "github/src/api.rs",
    "github/src/asking.rs",
    "github/src/gh.rs",
    "github/src/labels.rs",
    "github/src/loops.rs",
    "github/src/session.rs",
    "guard/src/login.rs",
    "guard/src/note.rs",
    "guard/src/session/from_python_world.rs",
    "guard/src/session/github.rs",
    "guard/src/session/memory.rs",
    "page/src/github_api.rs",
    "page/src/show.rs",
    "page/src/site.rs",
    "page/src/state.rs",
    "page/src/statebox.rs",
    "page/src/token.rs",
    "pulsar/src/hook.rs",
    "pulsar/src/job.rs",
    "pulsar/src/setup.rs",
    "pulsar/src/show.rs",
    "pulsar/src/verify.rs",
    "repository/src/cleanup.rs",
    "repository/src/compare.rs",
    "repository/src/templates.rs",
    "requests/src/book.rs",
    "requests/src/local.rs",
    "run/src/spend.rs",
    "session/src/checks.rs",
    "session/src/claude_code.rs",
    "setup/src/accept.rs",
    "setup/src/answers.rs",
    "setup/src/facts.rs",
    "setup/src/files.rs",
    "setup/src/gates/files.rs",
    "setup/src/gates/last.rs",
    "setup/src/gates/mod.rs",
    "setup/src/project.rs",
    "setup/src/record.rs",
    "setup/src/yes.rs",
    "talk/src/record.rs",
    "talk/src/turn.rs",
];

#[test]
fn each_file_that_reads_json_or_toml_is_named() {
    // Each way to read: the crates' own helpers too, and a function of `serde_json` under its own name.
    let reads = [
        "serde_json::from_",
        "use serde_json::{from_",
        ", from_str}",
        ", from_str,",
        "{from_str",
        ", from_slice",
        "{from_slice",
        "parse::<serde_json",
        "parse::<Value>",
        "tables::parse",
        "toml::from_str",
        "files::object(",
        "files::note(",
    ];
    let crates = here("..");
    let mut folders = vec![crates.clone()];
    let mut unnamed = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("a folder").flatten() {
            let path = entry.path();
            let file = path.strip_prefix(&crates).expect("below the crates").to_string_lossy().into_owned();
            if path.is_dir() {
                if !file.ends_with("/tests") && !file.ends_with("/examples") && file != "generate" {
                    folders.push(path);
                }
            } else if file.ends_with(".rs") && !READERS.contains(&file.as_str()) && !NO_CASE.contains(&file.as_str()) {
                let text = fs::read_to_string(&path).expect("a source file");
                let code = text.split("\n#[cfg(test)]").next().unwrap_or_default();
                if reads.iter().any(|read| code.contains(read)) {
                    unnamed.push(file);
                }
            }
        }
    }
    unnamed.sort();
    assert!(unnamed.is_empty(), "these files read data, and have no case and no line in NO_CASE: {unnamed:#?}");
}
