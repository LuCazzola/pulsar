//! What `pulsar setup plan` shows of a repository, and what it refuses. The person's yes rests on this text, so each plan
//! is a fixed answer in `fixed/plan/`, recorded from pulsar 0.3.22.
use std::path::Path;

use contract::world::{ACME, BOB, CONFIG};
use contract::{Ran, World, world};
use regex::Regex;
use serde_json::json;

const SETTINGS: &str = ".skills/pulsar/config.toml";

/// `setup plan`. The settings of a repository that has pulsar name the version of the program that made them.
fn planned(world: &World, args: &[&str]) -> Ran {
    let mine = world.pulsar(&["--version"]).out;
    let mine = mine.trim().strip_prefix("pulsar ").unwrap_or("0.3.22");
    let config = std::fs::read_to_string(world.checkout().join(SETTINGS)).unwrap_or_default();
    let version = Regex::new("(?m)^version = .*$").expect("a pattern");
    let now = version.replace(&config, format!("version = \"{mine}\""));
    if now != config {
        world.merge(ACME, &[(SETTINGS, &now)]);
    }
    world.pulsar(&[&["setup", "plan"], args].concat())
}

/// Where the settings of the repository name no time zone, the plan takes that of the computer, which differs.
fn any_zone(world: &World, plan: &str) -> String {
    if std::fs::read_to_string(world.checkout().join(SETTINGS)).is_ok_and(|config| config.contains("timezone")) {
        return plan.into();
    }
    let zone = Path::new("/etc/localtime").canonicalize().unwrap_or_default().to_string_lossy().into_owned();
    let zone = zone.rsplit_once("/zoneinfo/").map_or("UTC", |(_, zone)| zone);
    plan.replace(&format!("- starts, {zone}:"), "- starts, <zone>:")
}

/// A plan that is made, and is the fixed answer `name`.
fn plan(world: &World, args: &[&str], name: &str) -> String {
    let ran = planned(world, args);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    contract::fixed(world, &format!("plan/{name}.txt"), &any_zone(world, &ran.out));
    ran.out
}

#[test]
fn a_plan_shows_what_was_found_and_each_answer() {
    let mut world = world!().before_setup();
    let text = plan(&world, &[], "found");
    assert!(text.contains("- check test: make test   (from: ") && text.contains("- pr: open a pull request"), "{text}");
    // A text, because a value sorts its names, and the checks keep the order of the person.
    let given = r#"{
        "checks": {"unit": "make test", "build": "make"}, "environment": {"setup": "make deps"}, "protect": {"paths": ["docs/"]},
        "sandbox": {"allowed_domains": ["github.com", "api.github.com", "pypi.org"], "allow_read": ["~/data"]}, "review": {"scope": "all"},
        "trust": {"people": ["bob:2"], "control": ["eve"]}, "second_person": true, "timezone": "Asia/Tokyo",
        "schedules": {"dev-squad": "*-*-* 04:00:00"}
    }"#;
    world.write("answers.json", given);
    let answers = world.path("answers.json").display().to_string();
    let text = plan(&world, &["--answers", &answers], "answered");
    for fact in ["- check unit: make test\n- check build: make\n", "; dev-squad *-*-* 04:00:00;", "Asia/Tokyo", "another person approves"] {
        assert!(text.contains(fact), "no {fact:?}: {text}");
    }

    // The answers of a setup that did not end count again. The file of a plan has them in the place where the record has them.
    let folder = world.path("state/setup/plans");
    let kept = std::fs::read_dir(&folder).expect("it is there").flatten().filter_map(|plan| std::fs::read_to_string(plan.path()).ok());
    world.write("state/setup/demo.json", &kept.into_iter().find(|plan| plan.contains("make deps")).expect("the plan with the answers"));
    let again = plan(&world, &[], "answered-again");
    assert_eq!(again.replace("   (from: this session's account)", ""), text.replace("   (from: this session's account)", ""));
    std::fs::remove_file(world.path("state/setup/demo.json")).expect("the record");

    // Each wrong answer has its line, and there is no plan.
    let plans_there = || std::fs::read_dir(&folder).expect("it is there").count();
    let before = plans_there();
    let wrong = [
        (json!({"cheks": {}, "ci": {"runs": true}}), &["- cheks: unknown. Use checks, ", "- ci.runs: unknown. Use runs_checks"][..]),
        (
            json!({"checks": ["make"], "second_person": "yes", "timezone": 1}),
            &["- checks: must be ", "- second_person: must be ", "- timezone: must be "],
        ),
        (
            json!({"checks": {"a b": "make", "c": "no-such-program"}, "review": {"scope": "some"}, "timezone": "Mars/Base", "account": "~/none"}),
            &["- checks.a b: a name has ", "- checks.c: `no-such-program` is not ", "- review.scope: ", "- timezone: ", "- account: "],
        ),
        (
            json!({"sandbox": {"allowed_domains": ["https://pypi.org/x"], "allow_write": ["~/.ssh"]}, "schedules": {"dev-squad": "at night"},
                   "protect": {"paths": ["../x"]}, "trust": {"people": ["b b"]}}),
            &[
                "https://pypi.org/x is no host name",
                "github.com is missing",
                "~/.ssh",
                "- schedules.dev-squad: ",
                "- protect.paths: ",
                "- trust.people: ",
            ],
        ),
        (json!([]), &["must be an object"]),
    ];
    for (given, named) in wrong {
        world.write("answers.json", &given.to_string());
        let ran = planned(&world, &["--answers", &answers]);
        assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""), "{ran:?}");
        let missing: Vec<_> = named.iter().filter(|name| !ran.err.contains(**name)).collect();
        assert!(missing.is_empty() && ran.err.contains("the answers are refused; nothing changed:"), "lacks {missing:?}: {}", ran.err);
    }
    for text in [None, Some("{"), Some("\u{fffd}")] {
        text.map_or_else(|| std::fs::remove_file(&answers).expect("it was written"), |text| world.write("answers.json", text));
        let ran = planned(&world, &["--answers", &answers]);
        assert!(ran.code == Some(1) && ran.err.contains("cannot be read as JSON"), "{ran:?}");
    }
    assert_eq!(plans_there(), before, "a refused answer left a plan");

    // The owner alone sets pulsar up.
    world.set("PULSAR_CAN", "code");
    let ran = planned(&world, &[]);
    assert!(ran.code == Some(1) && ran.err.contains("an agent session does not run it"), "{ran:?}");
    assert_eq!(plans_there(), before);
}

#[test]
fn a_plan_of_a_repository_that_has_pulsar_says_what_a_yes_accepts() {
    let world = world!();
    world.github.keep();
    let more = "[checks]\nunit = \"make test\"\nbuild = \"make\"\n[environment]\nsetup = \"make deps\"\nsetup_reads = [\"~/data\"]\n\
                [trust]\npeople = [\"bob\"]\n[protect]\npaths = [\"docs/\"]\n";
    world
        .merge(BOB, &[(SETTINGS, &format!("{CONFIG}{more}")), ("Makefile", "test:\n\ttrue\n"), (".skills/pulsar/hooks/guard.py", "old\n")]);
    let text = plan(&world, &[], "has-pulsar");
    let facts = [
        "Your yes accepts it:",
        "Nothing changes in the repository",
        "It also reads: ~/data",
        "`pulsar setup clean`",
        "- check unit: make test\n- check build: make\n",
    ];
    facts.iter().for_each(|fact| assert!(text.contains(fact), "no `{fact}`: {text}"));
}

/// What the manifests and the workflows of a repository say is a proposal of the checks, the setup command and the hosts.
#[test]
fn a_plan_proposes_what_each_kind_of_project_needs() {
    let world = world!().before_setup();
    for name in ["npm", "yarn", "pnpm", "cargo", "go", "uv", "poetry", "ruff"] {
        world.program(name, "exit 97");
    }
    let node = r#"{"scripts": {"test": "jest", "lint": "eslint .", "typecheck": "tsc", "build": "echo \"no test specified\""}}"#;
    let workflow = "on: push\njobs:\n  a:\n    steps:\n      - run: npm ci\n      - run: 'npm test'\n      - name: more\n        run: |\n          \
                    npm run lint\n\n          pip install ruff\n          ruff check .\n      - run: npm test ${{ matrix.x }}\n      - run: go test ./... \\\n";
    // Each commit adds to the one before.
    for (kind, (files, fact)) in [
        (&[("package.json", node), ("CODEOWNERS", "* @acme\n")][..], "- check types: npm run typecheck   (from: package.json)"),
        (&[("yarn.lock", "x\n")], "yarn install --frozen-lockfile"),
        (&[("pnpm-lock.yaml", "x\n")], "pnpm install --frozen-lockfile"),
        (&[("Cargo.toml", "[package]\n"), ("go.mod", "module x\n")], "- check lint-2: go vet ./..."),
        (&[("requirements.txt", "pytest\n"), ("tests/test_a.py", "")], "-r requirements.txt pytest"),
        (&[("pyproject.toml", "[build-system]\n[project.optional-dependencies]\ntest = [\"ruff\"]\n")], "-e '.[test]' pytest ruff"),
        (&[("poetry.lock", "x\n")], "poetry run ruff check"),
        (&[("uv.lock", "x\n"), ("ruff.toml", "")], "uv sync --locked"),
        (
            &[(".github/workflows/ci.yml", workflow), (".github/workflows/pulsar-owner.yml", "      - run: make test\n")],
            "(from: the CI: ci.yml)",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        world.merge(ACME, files);
        let text = plan(&world, &[], &format!("project-{kind}"));
        assert!(text.contains(fact), "no `{fact}`: {text}");
    }

    // The CI has its tools on the PATH. Here the setup command puts them into an environment, and the checks take them from there.
    let world = world!().before_setup();
    let workflow = "on: push\njobs:\n  a:\n    steps:\n      - run: pytest -q\n";
    world.merge(ACME, &[("requirements.txt", "pytest\n"), (".github/workflows/ci.yml", workflow)]);
    let text = plan(&world, &[], "project-venv");
    assert!(text.contains(": .venv/bin/pytest -q   (from: the CI: ci.yml)"), "{text}");
}

const OUTSIDE: &str = "outside any sandbox and with your logins";
const INSIDE: &str = "in a sandbox of its own";

/// The yes rests on this line: a command outside the sandbox has the logins of the person.
#[test]
fn a_plan_says_where_the_setup_command_runs() {
    for (value, says, not) in [("true", INSIDE, OUTSIDE), ("false", OUTSIDE, INSIDE)] {
        let world = world!();
        let more = format!("[checks]\ntest = \"make test\"\n[environment]\nsetup = \"make deps\"\nsetup_sandbox = {value}\n");
        world.merge(BOB, &[(SETTINGS, &format!("{CONFIG}{more}"))]);
        let text = plan(&world, &[], &format!("setup-sandbox-{value}"));
        assert!(text.contains(says) && !text.contains(not), "setup_sandbox = {value}: {text}");
    }
}

/// The setup goes on with a `pulsar-init` that it finds, whoever made it.
#[test]
fn a_plan_tells_of_the_settings_on_a_branch_that_is_here_already() {
    let world = world!().before_setup();
    world.write("answers.json", r#"{"environment": {"setup": "true"}}"#);
    let answers = world.path("answers.json").display().to_string();
    let shown = |name: &str| plan(&world, &["--answers", &answers], name);
    assert!(shown("branch-none").contains(INSIDE));
    let home = world.git(&["symbolic-ref", "--short", "HEAD"], "");
    world.git(&["switch", "-q", "-c", "pulsar-init"], "");
    world.write(&format!("demo/{SETTINGS}"), "[environment]\nsetup = \"true\"\nsetup_sandbox = false\n");
    world.git(&["add", "-A"], "");
    world.git(&["commit", "-q", "-m", "planted"], ""); // Here only: the default branch does not have it.
    for branch in ["pulsar-init", &home] {
        world.git(&["switch", "-q", branch], "");
        let text = shown("branch-planted");
        assert!(text.contains(OUTSIDE) && !text.contains(INSIDE), "with {branch} checked out: {text}");
    }
}

/// Settings that this program cannot hold get no plan. The number in the line `version` says nothing.
#[test]
fn no_plan_is_made_for_settings_that_are_not_known() {
    let refused = |world: &World, reason: &str| {
        let ran = world.pulsar(&["setup", "plan"]);
        assert!(ran.code == Some(1) && ran.out.is_empty() && ran.err.contains(reason), "no {reason:?}: {ran:?}");
    };
    let world = world!();
    world.write("answers.json", r#"{"checks": {"test": "true"}}"#);
    let answers = world.path("answers.json").display().to_string();
    let version = Regex::new("(?m)^version = .*$").expect("a pattern");
    for have in ["99.0.0", "0.1.0", "new"] {
        let config = version.replace(CONFIG, format!("version = \"{have}\"")).into_owned();
        assert!(config.contains(have), "CONFIG names no version");
        world.merge(ACME, &[(SETTINGS, &config)]);
        let ran = world.pulsar(&["setup", "plan", "--answers", &answers]);
        assert!(ran.code == Some(0), "a repository that has the line goes on: {ran:?}");
    }
    world.merge(ACME, &[(SETTINGS, &format!("{CONFIG}[review]\nof_a_later_pulsar = 1\n"))]);
    refused(&world, "pulsar update");
    let world = world!().before_setup();
    world.write("demo/.pulsar/config.toml", "");
    refused(&world, "old `.pulsar/` folder");
}
