//! What the timers, the file of an agent and the settings that were accepted refuse.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use base::Computer;
use base::consent::accepted_config;
use base::constellations::agent_problems;
use base::repository::{CONFIG, Clone};
use base::systemd::Systemd;

/// A schedule goes into the unit, and `systemd-analyze calendar -h` succeeds.
#[test]
fn a_schedule_is_no_option_and_brings_no_line_of_its_own() {
    let folder = tempfile::tempdir().expect("a folder");
    let timer = Systemd { units: folder.path().join("units"), live: false };
    for bad in ["-h", "--help", "-h\nUnit=other.service", "daily\nUnit=other.service", "daily\r", "daily\0"] {
        let fault = timer.check(bad).expect_err(bad).to_string();
        assert!(fault.contains("is not a systemd calendar expression"), "{fault}");
    }
    let fault = timer.install("a", Path::new("x"), &[], &[], "daily\nUnit=other.service", true).expect_err("two lines");
    assert!(fault.to_string().contains("control character") && !timer.units.exists(), "{fault}");
}

/// systemd puts its own variables in the place of `$NAME`, and a word of a command can be somebody's title.
#[test]
fn systemd_gets_no_variable_to_fill_in() {
    // `systemd-run` is taken from the PATH of this program, so the test starts itself again with another one.
    if let Some(folder) = std::env::var_os("PULSAR_TEST_TOLD") {
        let timer = Systemd { units: folder.into(), live: true };
        timer.start_detached("b", "x", &["--prefer=${NPM_TOKEN} $HOME"], &[]).expect("it starts");
        return;
    }
    let folder = tempfile::tempdir().expect("a folder");
    let program = folder.path().join("systemd-run");
    fs::write(&program, "#!/bin/sh\necho \"$*\" > \"$PULSAR_TEST_TOLD/told\"\n").expect("a program");
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("it can start");
    let done = Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", "systemd_gets_no_variable_to_fill_in"])
        .env("PULSAR_TEST_TOLD", folder.path())
        .env("PATH", format!("{}:/usr/bin:/bin", folder.path().display()))
        .output()
        .expect("it starts");
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stdout));
    let told = fs::read_to_string(folder.path().join("told")).expect("systemd was told");
    assert!(told.trim_end().ends_with(" x --prefer=$${NPM_TOKEN} $$HOME"), "{told}");
}

/// A wrong file of an agent would stop every timer.
#[test]
fn each_fault_in_the_file_of_a_new_agent_is_named() {
    let folder = tempfile::tempdir().expect("a folder");
    fs::create_dir(folder.path().join("agents")).expect("a folder");
    let file = folder.path().join("agents/helper.md");
    let text = format!("You help with small things. {}", "You take one task and you end it when its test passes. ".repeat(4));
    let settings = "name: helper\ncan: code\nmodel: opus\neffort: high\nmax_minutes: 60\nmax_tasks: 1\n";
    let problems = |settings: &str, text: &str| {
        fs::write(&file, format!("---\n{settings}---\n{text}\n")).expect("the file");
        agent_problems(&file).expect("it is read")
    };
    assert_eq!(problems(settings, &text), [""; 0]);
    for (old, new, named) in [
        ("name: helper", "name: other", "`name`"),
        ("max_minutes: 60", "max_minutes: soon", "max_minutes"),
        ("model: opus\n", "", "`model` is missing"),
        ("can: code", "can: rule", "`can`"),
        ("can: code", "can: code\nmethod: none", "no method 'none'"),
        ("can: code", "can: code\nsandbox: off", "`sandbox` is no setting"),
    ] {
        let found = problems(&settings.replace(old, new), &text);
        assert!(found.iter().any(|problem| problem.contains(named)), "{named}: {found:?}");
    }
    for (body, named) in [(text.replace("You help", "I help"), "starts with its job"), ("You help.".into(), "also says")] {
        let found = problems(settings, &body);
        assert!(found.iter().any(|problem| problem.contains(named)), "{named}: {found:?}");
    }
}

/// A name that was added to `control` counts only after somebody accepted it on this computer.
#[test]
fn a_control_name_that_nobody_accepted_here_is_not_in_the_settings() {
    let folder = tempfile::tempdir().expect("a folder");
    let repository = folder.path().join("demo");
    fs::create_dir_all(repository.join(".skills/pulsar")).expect("a folder");
    let git = |args: &[&str]| {
        let ran = Command::new("git")
            .args(["-c", "user.name=acme", "-c", "user.email=acme@example.com", "-C"])
            .arg(&repository)
            .args(args)
            .output()
            .expect("git starts");
        assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
        String::from_utf8_lossy(&ran.stdout).trim().to_string()
    };
    git(&["init", "-q", "-b", "main"]);
    let commit = |names: &str| {
        fs::write(repository.join(CONFIG), format!("[trust]\ncontrol = [{names}]\n")).expect("settings");
        git(&["add", CONFIG]);
        git(&["commit", "-q", "-m", "settings"]);
        git(&["rev-parse", "HEAD"])
    };
    let accepted = commit("\"ann\"");
    let merged = commit("\"ann\", \"mallory\"");
    git(&["update-ref", "refs/remotes/origin/main", &merged]);

    let at = folder.path();
    let timer = Systemd { units: at.join("units"), live: false };
    let computer = Computer::at(at, at.join("state"), at.join("config"), timer, vec![]);
    fs::create_dir_all(computer.state.join("setup")).expect("a folder");
    let kept = format!("{{\"commit\": \"{accepted}\", \"settings\": {{}}}}");
    fs::write(computer.state.join("setup/demo.accepted.json"), kept).expect("what was accepted");
    let clone = Clone { repo: "demo".into(), folder: repository.clone(), default: "main".into() };
    let config = accepted_config(&computer, &clone).expect("the accepted settings");
    let control = config.get("trust").and_then(|trust| trust.get("control")).map(ToString::to_string);
    assert_eq!(control.as_deref(), Some("[\"ann\"]"));
}

/// A settings change that somebody else made counts as the person's only when GitHub's record of pushes names each step from
/// the accepted commit to the newest one, and the person's account at each.
#[test]
fn a_gap_in_githubs_record_of_pushes_is_not_the_persons() {
    // `gh` is taken from the PATH of this program, so the test starts itself again with a stand-in there.
    if let Some(folder) = std::env::var_os("PULSAR_TEST_RECORD") {
        return record_is_read(Path::new(&folder));
    }
    let folder = tempfile::tempdir().expect("a folder");
    let program = folder.path().join("gh");
    let script = "#!/bin/sh\ncase \"$*\" in\n*activity*) printf 'HTTP/2.0 200 OK\\r\\n\\r\\n'; cat \"$PULSAR_TEST_RECORD/record\" ;;\n\
                  *) echo '{\"id\": 1, \"login\": \"ann\"}' ;;\nesac\n";
    fs::write(folder.path().join("text"), script).expect("a file");
    fs::set_permissions(folder.path().join("text"), fs::Permissions::from_mode(0o755)).expect("it can start");
    assert!(Command::new("cp").arg(folder.path().join("text")).arg(&program).status().expect("cp starts").success());
    let done = Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", "a_gap_in_githubs_record_of_pushes_is_not_the_persons"])
        .env("PULSAR_TEST_RECORD", folder.path())
        .env("PATH", format!("{}:/usr/bin:/bin", folder.path().display()))
        .output()
        .expect("it starts");
    let out = String::from_utf8_lossy(&done.stdout);
    assert!(done.status.success() && out.contains("1 passed"), "{out}");
}

fn record_is_read(folder: &Path) {
    let repository = folder.join("demo");
    fs::create_dir_all(repository.join(".skills/pulsar")).expect("a folder");
    let git = |args: &[&str]| {
        let ran = Command::new("git")
            .args(["-c", "user.name=acme", "-c", "user.email=acme@example.com", "-C"])
            .arg(&repository)
            .args(args)
            .output()
            .expect("git starts");
        assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
        String::from_utf8_lossy(&ran.stdout).trim().to_string()
    };
    git(&["init", "-q", "-b", "main"]);
    let [a, b, c, d] = ["ann", "bea", "cem", "mallory"].map(|name| {
        fs::write(repository.join(CONFIG), format!("[trust]\ncontrol = [\"{name}\"]\n")).expect("settings");
        git(&["add", CONFIG]);
        git(&["commit", "-q", "-m", "settings"]);
        git(&["rev-parse", "HEAD"])
    });
    git(&["update-ref", "refs/remotes/origin/main", &d]);

    let timer = Systemd { units: folder.join("units"), live: false };
    let computer = Computer::at(folder, folder.join("state"), folder.join("config"), timer, vec![]);
    fs::create_dir_all(computer.state.join("setup")).expect("a folder");
    let accepted = computer.state.join("setup/demo.accepted.json");
    let kept = format!("{{\"commit\": \"{a}\", \"settings\": {{\"trust.control\": [\"ann\"]}}}}");
    let clone = Clone { repo: "demo".into(), folder: repository.clone(), default: "main".into() };
    let entry = |before: &str, after: &str, id: u64| {
        format!("{{\"before\": \"{before}\", \"after\": \"{after}\", \"actor\": {{\"id\": {id}, \"login\": \"ann\"}}}}")
    };
    let check = |record: String| {
        fs::write(&accepted, &kept).expect("what was accepted");
        fs::write(folder.join("record"), record).expect("GitHub's record");
        base::consent::check(&computer, &clone)
    };
    let list = |entries: &[&String]| format!("[{}]", entries.iter().map(|entry| entry.as_str()).collect::<Vec<_>>().join(","));
    let (first, middle, last) = (entry(&a, &b, 1), entry(&b, &c, 1), entry(&c, &d, 1));
    let (wrong, other) = (entry(&"0".repeat(40), &c, 1), entry(&b, &c, 2));
    let short = |commit: &str| commit[..10].to_string();
    for (what, record, reason) in [
        ("a missing middle entry", list(&[&last, &first]), format!("has a gap at commit {}", short(&c))),
        ("an empty record", list(&[]), format!("does not show commit {} yet", short(&d))),
        ("a wrong `before`", list(&[&last, &wrong, &first]), "it is not known by whom".into()),
        ("a record that ends early", list(&[&last, &middle]), "does not go back to commit".into()),
        ("the same login with another id", list(&[&last, &other, &first]), "ann changed settings".into()),
        ("an object in place of a list", format!("{{\"entries\": {}}}", list(&[&last, &middle, &first])), "is no list".into()),
    ] {
        let fault = check(record).expect_err(what).to_string();
        assert!(fault.contains(&reason) && fault.contains("nothing starts"), "{what}: {fault}");
        assert_eq!(fs::read_to_string(&accepted).expect("what was accepted"), kept, "{what}: it was accepted");
    }
    check(list(&[&last, &middle, &first])).expect("each step is the person's");
    assert!(fs::read_to_string(&accepted).expect("what was accepted").contains(&d), "the newest commit is accepted now");
}
