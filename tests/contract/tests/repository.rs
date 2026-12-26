//! What pulsar puts into a repository and takes out of it, and the hooks of its plugin.
//!
//! In Python `compare` and the hooks are scripts of their own. `program::start_of` knows how each program starts them.
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Stdio;

use contract::github::REPOSITORY;
use contract::world::ACME;
use contract::{Ran, World, program, world};
use serde_json::{Value, json};

const SETTINGS: &str = ".skills/pulsar/config.toml";
const RULES: &str = ".skills/pulsar/RULES.md";
const WORKFLOW: &str = ".github/workflows/pulsar-owner.yml";
const SECTION: &str = "CLAUDE.md (the section `## pulsar`)";

fn template(name: &str) -> String {
    fs::read_to_string(program::repository().join("templates").join(name)).expect("a template")
}

/// Start these words in the checkout, and wait for their end.
fn start(world: &World, words: &[String], args: &[&str], input: &str, env: &[(&str, &str)]) -> Ran {
    let mut command = world.command(Path::new(&words[0]));
    command.args(&words[1..]).args(args).envs(env.iter().copied());
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("it starts");
    let _ = std::io::Write::write_all(&mut child.stdin.take().expect("a pipe"), input.as_bytes()); // not each one reads it
    let done = child.wait_with_output().expect("it ends");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    Ran { code: done.status.code(), out: text(&done.stdout), err: text(&done.stderr) }
}

fn compare(world: &World, args: &[&str]) -> Ran {
    start(world, &program::start_of("compare"), args, "", &[])
}

/// The states and the missing keys, which are the same from both programs.
fn states(world: &World) -> Value {
    let python = ["python3".to_string(), program::repository().join("scripts/compare.py").display().to_string()];
    let read = |ran: Ran| -> Value {
        assert_eq!(ran.code, Some(0), "{ran:?}");
        let mut found: Value = serde_json::from_str(&ran.out).expect("JSON");
        found.as_object_mut().and_then(|found| found.remove("plugin")).expect("each program names its own version");
        found
    };
    let found = read(compare(world, &["--json"]));
    if program::repository().join("scripts/compare.py").is_file() {
        assert_eq!(found, read(start(world, &python, &["--json"], "", &[])), "the two programs see other states");
    }
    found
}

fn state(found: &Value, path: &str) -> String {
    let all = found["files"].as_array().expect("a list");
    all.iter().find(|one| one["path"] == path).map_or("", |one| one["state"].as_str().expect("a state")).to_string()
}

/// A repository with the files of a setup, each as its template.
fn installed() -> World {
    let world = world!();
    world.write(&format!("demo/{RULES}"), &template("PROJECT_RULES.md"));
    world.write(&format!("demo/{WORKFLOW}"), &template("github/workflows/pulsar-owner.yml"));
    world.write("demo/CLAUDE.md", &format!("# Mine\n\n{}\n## Other\n\nText.\n", template("CLAUDE.section.md")));
    world
}

#[test]
fn compare_names_the_state_of_each_file_and_replaces_only_what_is_named() {
    let world = installed();
    let read = |name: &str| fs::read_to_string(world.checkout().join(name)).expect("a file");
    let four = |found: &Value| [SETTINGS, RULES, WORKFLOW, SECTION].map(|path| state(found, path));
    let found = states(&world);
    assert_eq!(four(&found), ["yours", "yours", "same", "same"]);
    assert_eq!(found["installed"], "0.3.22");
    let keys = found["keys"].as_array().expect("a list");
    assert!(keys.contains(&json!("environment.setup")) && !keys.contains(&json!("version")), "{keys:?}");

    // The section as an earlier version wrote it: its hash is in `templates.lock.json`.
    world.write("demo/CLAUDE.md", &format!("# Mine\n\n{}\n## Other\n\nText.\n", include_str!("../earlier/CLAUDE.section.md")));
    world.write(&format!("demo/{WORKFLOW}"), "mine\n");
    world.write("demo/.skills/pulsar/agents/planner.md", "x");
    let found = states(&world);
    assert_eq!(four(&found), ["yours", "yours", "changed", "update"]);
    assert_eq!(state(&found, ".skills/pulsar/agents/planner.md"), "old");
    let report = compare(&world, &[]);
    assert!(!report.lines_with(&["changed", WORKFLOW]).is_empty() && !report.lines_with(&["old", "planner.md"]).is_empty(), "{report:?}");

    let diff = compare(&world, &["--diff", WORKFLOW]);
    let wanted = template("github/workflows/pulsar-owner.yml");
    let first = wanted.lines().next().expect("a line");
    assert!(diff.code == Some(0) && diff.out.contains("\n-mine\n") && diff.out.contains(&format!("\n+{first}\n")), "{diff:?}");
    assert_eq!(read(WORKFLOW), "mine\n", "a look changes nothing");
    assert_eq!(compare(&world, &["--apply", WORKFLOW]).code, Some(0));
    assert_eq!((read(WORKFLOW), state(&states(&world), WORKFLOW)), (wanted, "same".into()));
    for shared in [SETTINGS, RULES, "CLAUDE.md", ".skills/pulsar/agents/planner.md", "../demo.git/config"] {
        let there = || fs::read(world.checkout().join(shared)).expect("a file");
        let before = there();
        let ran = compare(&world, &["--apply", shared]);
        assert!(ran.code != Some(0) && there() == before, "{shared}: {ran:?}");
    }
    fs::remove_file(world.checkout().join(WORKFLOW)).expect("the workflow goes");
    assert_eq!(state(&states(&world), WORKFLOW), "new");

    let before = read(SETTINGS);
    assert_eq!(compare(&world, &["--stamp"]).code, Some(0));
    let ran = compare(&world, &["--json"]);
    let found: Value = serde_json::from_str(&ran.out).expect("JSON");
    assert_eq!(found["installed"], found["plugin"], "{ran:?}");
    let rest = |text: &str| text.lines().filter(|line| !line.starts_with("version")).map(str::to_string).collect::<Vec<_>>();
    assert_eq!(rest(&read(SETTINGS)), rest(&before), "only the version changes");
}

#[test]
fn compare_writes_through_no_link() {
    // The link, what it leads to that a write would change, and the command.
    for (link, below, args) in [
        (WORKFLOW, "", &["--apply", WORKFLOW][..]),
        (".github", "workflows/pulsar-owner.yml", &["--apply", WORKFLOW]),
        (SETTINGS, "", &["--stamp"]),
        (".skills", "pulsar/config.toml", &["--stamp"]),
    ] {
        let world = installed();
        let (here, theirs) = (world.checkout().join(link), world.path("theirs"));
        fs::rename(&here, &theirs).expect("what the link leads to");
        symlink(&theirs, &here).expect("a link");
        let file = if below.is_empty() { theirs } else { theirs.join(below) };
        let text = fs::read_to_string(&file).expect("a file") + "# theirs\n";
        fs::write(&file, &text).expect("a file");
        let ran = compare(&world, args);
        assert!(ran.code.is_some_and(|code| code != 0) && ran.err.contains("is a link"), "{link}: {ran:?}");
        assert_eq!(fs::read_to_string(&file).ok(), Some(text), "{link}: a write went through it");
    }
}

/// A repository from before 0.3.19.
fn from_before() -> World {
    let world = installed();
    let guard = json!({"type": "command", "command": r#"python3 -I "$CLAUDE_PROJECT_DIR/.skills/pulsar/hooks/guard.py"; exit $?"#});
    let mine = json!({"type": "command", "command": "mine"});
    // The names are not in the order of the alphabet: the file is the person's, and it keeps its order.
    let settings = format!(
        r#"{{"permissions": {{"deny": [], "allow": ["Bash(ls:*)"]}},
            "hooks": {{"PreToolUse": [{{"matcher": "Bash", "hooks": [{guard}]}}, {{"matcher": "Edit", "hooks": [{guard}, {mine}]}}]}}}}"#
    );
    let rules = "| # | Rule | Enforced by |\n|---|---|---|\n| 1 | An old rule of ours. | Us |\n\n## Project rules\n\n<!-- yours -->\n\
                 | P1 | No new dependency. | Reviewer |\n\nAsk first.\n";
    let mut files = vec![(".claude/settings.json", settings.as_str()), (RULES, rules), (".skills/pulsar/notes/builder.md", "Kept.\n")];
    files.extend(
        [
            ".skills/pulsar/agents/planner.md",
            ".skills/pulsar/constellations/dream-team.toml",
            ".skills/pulsar/methods/lion.md",
            ".skills/pulsar/hooks/guard.py",
            ".skills/pulsar/PROTOCOL.md",
        ]
        .map(|name| (name, "x\n")),
    );
    world.merge(ACME, &files);
    world.github.keep();
    world
}

const CLEAN: [&str; 2] = ["setup", "clean"];

#[test]
fn setup_clean_takes_old_files_out_in_one_pull_request_with_a_yes() {
    let world = from_before();
    world.write("config/demo/notes/planner.md", "The store comes first.\n");
    world.write("config/demo/notes/gardener.md", "My own words.\n");
    world.write("config/demo/notes/reviewer.md", "Private.\n");
    // The first is as it came from the repository. The person changed the second one, and wrote the third one.
    let notes = json!({"notes/planner.md": "6a28e067f87b9f8a", "notes/gardener.md": "0123456789abcdef"});
    world.write("state/setup/demo.team.json", &json!({"taken": "", "waits": {}, "notes": notes}).to_string());
    let bare = world.path("demo.git").display().to_string();
    let branches = || world.git(&["-C", &bare, "for-each-ref", "--format=%(refname)"], "");
    let checkout = || (world.git(&["rev-parse", "HEAD"], ""), world.git(&["status", "--porcelain", "--branch"], ""));
    let pulls = || world.github.kept(|kept| kept.lists.get("pulls").cloned().unwrap_or_default());
    let before = (branches(), checkout());
    for no in [world.pulsar(&CLEAN), world.piped(&CLEAN, "y\n"), world.at_terminal(&CLEAN, "n\n")] {
        assert!(no.code.is_some_and(|code| code != 0) && no.out.contains("take out .skills/pulsar/agents/planner.md"), "{no:?}");
        assert!((branches(), checkout()) == before && pulls().is_empty(), "something went out without a yes: {no:?}");
    }

    let yes = world.at_terminal(&CLEAN, "y\n");
    assert!(yes.code == Some(0) && yes.out.contains(&format!("https://github.com/{REPOSITORY}/pull/1")), "{yes:?}");
    assert_eq!(checkout(), before.1, "the checkout of the person changed");
    let there = world.git(&["-C", &bare, "ls-tree", "-r", "--name-only", "pulsar-clean", ".skills"], "");
    let kept = ["RULES.md", "config.toml", "notes/builder.md", "notes/planner.md"].map(|name| format!(".skills/pulsar/{name}"));
    assert_eq!(there.lines().collect::<Vec<_>>(), kept);
    let read = |name: &str| world.git(&["-C", &bare, "show", &format!("pulsar-clean:{name}")], "");
    let words = [".skills/pulsar/notes/planner.md", ".skills/pulsar/notes/builder.md"].map(read);
    assert_eq!(words, ["The store comes first.", "Kept."]);
    let settings = read(".claude/settings.json");
    let wanted = json!({"permissions": {"deny": [], "allow": ["Bash(ls:*)"]},
                        "hooks": {"PreToolUse": [{"matcher": "Edit", "hooks": [{"type": "command", "command": "mine"}]}]}});
    assert_eq!(serde_json::from_str::<Value>(&settings).ok(), Some(wanted), "{settings}");
    assert!(settings.find("permissions") < settings.find("PreToolUse") && settings.find("deny") < settings.find("allow"), "{settings}");
    let rules = read(RULES);
    for own in ["| 1 | An old rule of ours. | Us |", "| P1 | No new dependency. | Reviewer |", "Ask first."] {
        assert!(rules.contains(own), "{own}: {rules}");
    }
    assert!(!rules.contains("## Project rules") && !rules.contains("<!--"), "{rules}");
    let all = pulls();
    let [pull] = &all[..] else { panic!("one pull request: {all:?}") };
    assert_eq!((&pull["head"]["ref"], &pull["base"]["ref"]), (&json!("pulsar-clean"), &json!("main")));
    let body = pull["body"].as_str().expect("a text");
    assert!(body.contains("0.3.19 or later") && body.contains("take out .skills/pulsar/PROTOCOL.md"), "{body}");

    let again = world.at_terminal(&CLEAN, "y\n");
    assert_eq!((again.code, pulls().len()), (Some(0), 1), "a second pull request: {again:?}");
    world.git(&["-C", &bare, "update-ref", "refs/heads/main", "pulsar-clean"], "");
    let last = world.pulsar(&CLEAN);
    assert!(last.code == Some(0) && last.out.contains("nothing is left"), "{last:?}");
}

/// The transcript of a session whose last skill is this one.
fn transcript(world: &World, skill: &str) -> String {
    let line = |name: &str| json!({"message": {"content": format!("<command-name>/{name}</command-name>")}}).to_string();
    world.write("transcript.jsonl", &format!("{}\n{}\n", line("pulsar:sync"), line(skill)));
    world.path("transcript.jsonl").display().to_string()
}

#[test]
fn a_hook_with_broken_input_is_silent() {
    let world = installed();
    let gone = json!({"last_assistant_message": "word ".repeat(400), "transcript_path": "/no/such/file"}).to_string();
    let odd = json!({"last_assistant_message": ["x"], "transcript_path": 7}).to_string();
    let places: [&[(&str, &str)]; 3] = [&[], &[("CLAUDE_PROJECT_DIR", "/no/such/folder"), ("PULSAR_HOME", "/dev/null")], &[("HOME", "")]];
    for hook in ["hook runner-age", "hook writing"] {
        for input in ["", "no JSON", "[]", r#"{"last_assistant_message": "x""#, &gone, &odd, "\0"] {
            for env in places {
                let ran = start(&world, &program::start_of(hook), &[], input, env);
                assert_eq!((ran.code, ran.out.as_str(), ran.err.as_str()), (Some(0), "", ""), "{hook} with {input:?} and {env:?}");
            }
        }
    }
}

#[test]
fn the_writing_hook_asks_for_one_rewrite() {
    let world = installed();
    let hook = |answer: &str, transcript: &str, second: bool, env: &[(&str, &str)]| {
        let event = json!({"last_assistant_message": answer, "transcript_path": transcript, "stop_hook_active": second});
        let ran = start(&world, &program::start_of("hook writing"), &[], &event.to_string(), env);
        assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
        ran.out
    };
    let sentence = format!("One {}end. ", "word ".repeat(24));
    let ours = transcript(&world, "pulsar:status");
    let said: Value = serde_json::from_str(&hook(&format!("- {sentence}\n").repeat(3), &ours, false, &[])).expect("one JSON object");
    assert_eq!(said["decision"], "block");
    assert!(said["reason"].as_str().is_some_and(|why| why.contains("26 words in one sentence")), "{said}");
    let long = "Four words are here.\n\n".repeat(80);
    for (answer, named) in [(long.as_str(), "320 words in the message"), ("Is it so? Or is it not?", "2 questions in one message")] {
        assert!(hook(answer, &ours, false, &[]).contains(named), "{named}");
    }
    let bad = sentence.repeat(5);
    assert_eq!(hook(&bad, &ours, true, &[]), "", "a second rewrite");
    assert_eq!(hook(&sentence, &ours, false, &[]), "", "one long sentence is not worth it");
    assert_eq!(hook(&bad, &ours, false, &[("PULSAR_CAN", "code")]), "", "a session of an agent");
    for other in ["simplify", "parallax:sync", "mypulsar:x"] {
        assert_eq!(hook(&bad, &transcript(&world, other), false, &[]), "", "a session with {other}");
    }
}

/// `pulsar set questions on` asks before an edit of pulsar's own files and before an approval, and before nothing else.
#[test]
fn the_questions_hook_asks_before_two_acts_where_the_person_wants_it() {
    let world = installed();
    let hook = |event: &str, env: &[(&str, &str)]| start(&world, &program::start_of("hook questions"), &[], event, env);
    let call = |tool: &str, input: Value, mode: &str| {
        json!({"tool_name": tool, "tool_input": input, "permission_mode": mode, "cwd": world.checkout()}).to_string()
    };
    let edit = |path: &str| call("Edit", json!({"file_path": path}), "default");
    let bash = |command: &str| call("Bash", json!({"command": command}), "default");
    let silent = |event: &str, env: &[(&str, &str)]| {
        let ran = hook(event, env);
        assert_eq!((ran.code, ran.out.as_str(), ran.err.as_str()), (Some(0), "", ""), "{event} with {env:?}");
    };
    let settings = world.checkout().join(SETTINGS).display().to_string();
    symlink(world.checkout().join(".skills"), world.path("way")).expect("a link from outside");
    symlink(SETTINGS, world.checkout().join("near.toml")).expect("a link in the checkout");
    let from_outside = world.path("way/pulsar/config.toml").display().to_string();
    let acts =
        [edit(&settings), edit(&from_outside), edit("near.toml"), edit("../demo/.skills/pulsar/notes/x.md"), bash("pulsar approve 7")];
    for act in &acts {
        silent(act, &[]); // nobody switched it on
    }

    assert_eq!(world.pulsar(&["set", "questions", "on"]).code, Some(0));
    for act in &acts {
        let ran = hook(act, &[]);
        let said: Value = serde_json::from_str(&ran.out).unwrap_or_else(|error| panic!("{error}: {act}: {ran:?}"));
        let asked = &said["hookSpecificOutput"];
        assert_eq!((ran.code, &asked["permissionDecision"], &asked["hookEventName"]), (Some(0), &json!("ask"), &json!("PreToolUse")));
        assert!(asked["permissionDecisionReason"].as_str().is_some_and(|why| why.contains("pulsar")), "{said}");
        silent(act, &[("PULSAR_HUMAN", "1")]);
    }
    for (tool, input) in [("Write", json!({"file_path": settings, "content": "x"})), ("Bash", json!({"command": "pulsar approve 7"}))] {
        let ran = hook(&call(tool, input, "bypassPermissions"), &[]);
        assert!(ran.code == Some(2) && ran.out.is_empty() && !ran.err.is_empty(), "{tool}: {ran:?}");
    }
    let others = [edit("README.md"), edit("CLAUDE.md"), bash("git push"), bash("grep 'pulsar approve 7' README.md"), bash("pulsar status")];
    for other in others.iter().map(String::as_str).chain(["", "no JSON", "{\"tool_name\": \"Edit\""]) {
        silent(other, &[]);
    }
    assert_eq!(world.pulsar(&["set", "questions", "off"]).code, Some(0));
    silent(&acts[0], &[]);
}

#[test]
fn the_age_hook_names_an_old_runner_where_pulsar_is_used() {
    let world = installed();
    let hook = |env: &[(&str, &str)]| {
        let ran = start(&world, &program::start_of("hook runner-age"), &[], "{}", env);
        assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
        ran.out
    };
    assert_eq!(hook(&[]), "", "no runner is installed");
    world.write("state/bin/pulsar", "# pulsar\nVERSION = \"0.1.9\"\n");
    let said: Value = serde_json::from_str(&hook(&[])).expect("one JSON object");
    assert!(said["systemMessage"].as_str().is_some_and(|line| line.contains("0.1.9") && line.contains("/pulsar:init")), "{said}");
    assert_eq!(hook(&[("PULSAR_CAN", "code")]), "", "a session of an agent");
    let elsewhere = world.path("home").display().to_string();
    assert_eq!(hook(&[("CLAUDE_PROJECT_DIR", &elsewhere)]), "", "a project without pulsar");
    world.write("state/bin/pulsar", "# pulsar\nVERSION = \"99.0.0\"\n");
    assert_eq!(hook(&[]), "", "a new runner");
    // A plugin has no program of its own: the installed one runs its hook. Python takes the version from its own files.
    if !program::is_python() {
        world.write("plugin/.claude-plugin/plugin.json", r#"{"version": "99.0.1"}"#);
        let plugin = world.path("plugin").display().to_string();
        let said = hook(&[("CLAUDE_PLUGIN_ROOT", &plugin)]);
        assert!(said.contains("99.0.0") && said.contains("99.0.1"), "a later plugin: {said:?}");
    }
}

/// Only the person's yes to the plan that they see starts a setup from a session. The word of the yes is good for the program too.
#[test]
fn the_consent_hook_starts_a_setup_only_after_the_yes_of_the_person() {
    let mut world = world!().before_setup();
    let shown = world.pulsar(&["setup", "plan"]);
    let (text, start_it) = shown.out.trim_end().split_once("\n\nTo start: ").expect("a plan");
    let number = start_it.rsplit(' ').next().expect("a number").to_string();
    let send = |input: &str, env: &[(&str, &str)]| {
        let ran = start(&world, &program::start_of("hook setup-consent"), &[], input, env);
        assert_eq!(ran.code, Some(0), "{ran:?}");
        ran.out
    };
    let event = |command: &str, mode: &str| {
        json!({"tool_name": "Bash", "permission_mode": mode, "tool_input": {"command": command, "description": "set it up"}}).to_string()
    };
    let answer = |command: &str, mode: &str, env: &[(&str, &str)]| -> Value {
        let said: Value = serde_json::from_str(&send(&event(command, mode), env)).unwrap_or_else(|_| panic!("no answer to {command:?}"));
        assert_eq!(said["hookSpecificOutput"]["hookEventName"], "PreToolUse");
        said["hookSpecificOutput"].clone()
    };
    let refused = |command: &str, mode: &str, env: &[(&str, &str)]| {
        let said = answer(command, mode, env);
        assert!(said["permissionDecision"] == "deny" && said.get("updatedInput").is_none(), "{command:?} {mode} {env:?}: {said}");
    };

    for other in ["ls", "pulsar setup plan", "pulsar setup apply", "git commit -m 'the setup'"] {
        assert_eq!(send(&event(other, "default"), &[]), "", "{other}");
    }
    refused(&format!("pulsar setup apply --yes 0123 --plan {number}"), "default", &[]);
    refused(&format!("pulsar setup apply --plan {number} --yes=0123"), "default", &[("PULSAR_HUMAN", "1")]);
    for beside in [
        "START && touch x",
        "touch x; START",
        "START\ntouch x",
        "START | cat",
        "START &",
        "$(START)",
        "X=1 START",
        "START > x",
        "START --path /x",
    ] {
        refused(&beside.replace("START", start_it), "default", &[]);
    }
    for mode in ["bypassPermissions", "dontAsk"] {
        refused(start_it, mode, &[]);
    }
    refused(start_it, "default", &[("PULSAR_CAN", "code")]);
    refused(start_it, "default", &[("PULSAR_CAN", "code"), ("PULSAR_HUMAN", "1")]);
    refused("pulsar setup apply --plan 0123456789", "default", &[]);
    refused("pulsar setup apply --plan ../../../x", "default", &[]);
    let in_rust = world.pulsar(&["--version"]).out.starts_with("pulsar ");
    // Broken input gives no word, and without one the program starts nothing.
    let whole = event(start_it, "default");
    for broken in [&whole[..whole.len() - 1], &format!("{{\"tool_input\": {{\"command\": [\"{start_it}\"]}}}}"), "", "[]", "\0"] {
        let said = send(broken, &[]);
        assert!(!said.contains("updatedInput") && !said.contains("\"ask\"") && !said.contains("\"allow\""), "{broken}: {said}");
        // Python's hook is silent here, and the program then refuses the call. The Rust one refuses it by itself.
        if in_rust && broken.contains(start_it) {
            let said: Value = serde_json::from_str(&said).expect("one JSON object");
            assert_eq!(said["hookSpecificOutput"]["permissionDecision"], "deny", "{broken}");
        }
    }
    let asked = world.path(&format!("state/setup/plans/{number}.asked"));
    assert!(!asked.exists(), "a refused command left a question");

    let by_word = answer(start_it, "bypassPermissions", &[("PULSAR_HUMAN", "1")]);
    assert_eq!(by_word["permissionDecision"], "allow");
    let said = answer(start_it, "default", &[]);
    assert_eq!(said["permissionDecision"], "ask");
    assert_eq!(said["permissionDecisionReason"], format!("{text}\n\nSay yes to start this setup."));
    assert_eq!(said["updatedInput"]["description"], "set it up");
    let command = said["updatedInput"]["command"].as_str().expect("a command").to_string();
    let words: Vec<&str> = command.split(' ').collect();
    assert_eq!([&words[..4], &words[5..]].concat(), ["pulsar", "setup", "apply", "--yes", "--plan", &number]);

    world.set("CLAUDECODE", "1");
    let accepted = |world: &World| fs::read_to_string(world.path("state/setup/demo.json")).is_ok_and(|record| record.contains(&number));
    let earlier = by_word["updatedInput"]["command"].as_str().expect("a command").to_string();
    for wrong in [format!("pulsar setup apply --plan {number}"), earlier] {
        // Each try takes the question away, so the person is asked again.
        let ran = world.pulsar(&wrong.split(' ').skip(1).collect::<Vec<_>>());
        assert!(ran.code == Some(1) && ran.err.contains("the person was not asked about this plan") && !accepted(&world), "{ran:?}");
    }
    let ran = world.pulsar(&words[1..]);
    assert!(ran.code == Some(1) && !accepted(&world), "a question counts after a wrong answer: {ran:?}");
    let event = event(start_it, "default");
    let again = start(&world, &program::start_of("hook setup-consent"), &[], &event, &[]).out;
    let again: Value = serde_json::from_str(&again).expect("one JSON object");
    let command = again["hookSpecificOutput"]["updatedInput"]["command"].as_str().expect("a command");
    let ran = world.pulsar(&command.split(' ').skip(1).collect::<Vec<_>>());
    assert!(accepted(&world), "the yes of the person does not count: {ran:?}");
    assert!(!asked.exists(), "the question stays after its answer");
}
