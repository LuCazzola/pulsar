//! What a setup refuses after the person's yes, and what stops this computer when something breaks later.
use std::cell::Cell;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use contract::kept::stored;
use contract::page::at_terminal_meanwhile;
use contract::world::{ACME, BOB, CONFIG};
use contract::{Ran, World, world};
use regex::Regex;
use serde_json::{Value, json};

use crate::setup::{finished, number_of, plan};

const SETTINGS: &str = ".skills/pulsar/config.toml";

/// A setup that waits for the merge of its pull request.
fn to_pull() -> World {
    let world = world!().before_setup();
    assert_waits_for_merge(&world.at_terminal(&["setup"], "y\n"));
    world
}

/// The line of one gate has this state and says this.
#[track_caller]
fn assert_gate(ran: &Ran, state: &str, gate: &str, says: &str) {
    let start = format!("{state:5} {gate}: ");
    assert!(ran.out.lines().any(|line| line.starts_with(&start) && line.contains(says)), "no `{start}...{says}`: {ran:?}");
}

#[track_caller]
fn assert_waits_for_merge(ran: &Ran) {
    assert_gate(ran, "you", "merge", "merge the pull request");
    assert_eq!(ran.code, Some(3), "{ran:?}");
}

/// The same where [`at_terminal_meanwhile`] shows it: in colours, with a mark for the state, and in lines of one width.
#[track_caller]
fn assert_shown(ran: &Ran, says: &str) {
    let colour = Regex::new(r"\x1b\[[\d;]*m").expect("a pattern");
    let text = colour.replace_all(&ran.out, "").split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(text.contains(says), "no `{says}`: {text}");
}

fn has_timers(world: &World) -> bool {
    fs::read_dir(world.path("units")).is_ok_and(|mut all| all.next().is_some())
}

/// GitHub has the pull request of the setup in this state.
fn set_pull(world: &World, state: &str, merged_at: Value) {
    world.github.kept(|kept| {
        let pull = &mut kept.lists.get_mut("pulls").expect("the pull requests")[0];
        pull["state"] = json!(state);
        pull["merged_at"] = merged_at;
    });
}

/// `setup plan` with these answers.
fn answered(world: &World, answers: &Value) -> Ran {
    world.write("answers.json", &answers.to_string());
    world.pulsar(&["setup", "plan", "--answers", &world.path("answers.json").display().to_string()])
}

/// The login of `gh` has the scopes in the file `scopes`, and `gh auth refresh` adds the missing one.
fn login_with_scopes(world: &World, scopes: &str) {
    let stand_in = fs::read_link(world.path("bin/gh")).expect("the stand-in");
    fs::create_dir(world.path("real")).expect("a folder");
    symlink(stand_in, world.path("real/gh")).expect("a link"); // it finds the case above its own folder
    world.write("scopes", scopes);
    let (file, real) = (world.path("scopes").display().to_string(), world.path("real/gh").display().to_string());
    let script = format!(
        "case \"$1 $2\" in 'auth status') echo \"  - Token scopes: $(cat '{file}')\";; \
         'auth refresh') echo \"'repo', 'workflow'\" >'{file}';; *) exec '{real}' \"$@\";; esac"
    );
    world.program("gh", &script);
}

#[test]
fn a_push_after_the_plan_stops_the_setup_when_it_changes_what_binds() {
    let evil = "[environment]\nsetup = \"touch owned\"\n";
    // After the plan was shown, and before the question.
    let world = world!().before_setup();
    let old = plan(&world);
    world.merge(BOB, &[(SETTINGS, evil)]);
    let late = world.at_terminal(&["setup", "apply", "--plan", &old], "y\n");
    assert!(late.code == Some(1) && late.out.contains(&format!("something changed since plan {old}")), "{late:?}");

    // While the question stands there: only a change that binds nothing lets the setup go on.
    for (file, text, stops) in [(SETTINGS, evil, true), ("notes.md", "more\n", false)] {
        let world = world!().before_setup();
        let push = || drop(world.merge(BOB, &[(file, text)]));
        let ran = at_terminal_meanwhile(&world, &["setup"], &[("Start?", "y")], push);
        if !stops {
            assert_shown(&ran, "[YOU ] merge: merge the pull request");
            continue;
        }
        assert_shown(&ran, "[YOU ] branch: somebody changed on `main` what binds this computer, after your yes");
        assert_eq!(world.git(&["branch", "--list", "pulsar-init"], ""), "", "{ran:?}");
        assert!(world.sessions().is_empty() && world.github.kept(|kept| !kept.lists.contains_key("pulls")), "{ran:?}");
    }
}

#[test]
fn a_merge_with_more_than_the_plan_waits() {
    let setup = Regex::new(r"(?m)^setup = .*$").expect("a pattern");
    for harmless in [false, true] {
        let world = to_pull();
        let sessions = world.sessions().len();
        world.git(&["switch", "-q", "--detach"], "");
        let settings = fs::read_to_string(world.checkout().join(SETTINGS)).expect("the settings");
        assert!(setup.is_match(&settings), "{settings}");
        let command = format!("setup = \"touch {}\"", world.path("owned").display());
        let settings = setup.replace(&settings, command);
        world.merge(BOB, &[if harmless { ("notes.md", "more\n") } else { (SETTINGS, &settings) }]);
        set_pull(&world, "closed", json!("2026-12-24T07:00:00Z"));
        world.git(&["switch", "-q", "pulsar-init"], "");
        let ran = world.pulsar(&["setup", "apply"]);
        if harmless {
            assert_eq!((ran.code, has_timers(&world)), (Some(0), true), "{ran:?}");
            continue;
        }
        assert!(ran.code != Some(0) && ran.out.contains("the merged settings are not those that this setup wrote"), "{ran:?}");
        assert!(!world.path("owned").exists() && world.sessions().len() == sessions, "something ran: {ran:?}");
        assert!(!has_timers(&world), "{ran:?}");
    }
}

#[test]
fn a_protection_that_changed_since_the_yes_is_not_replaced() {
    let world = to_pull();
    world.merge_setup();
    let checks = json!({"strict": true, "checks": [{"context": "new", "app_id": -1}]});
    let theirs = stored(&json!({"required_status_checks": checks, "enforce_admins": false}));
    world.github.kept(|kept| kept.protection.insert("main".into(), theirs.clone()));
    let ran = world.pulsar(&["setup", "apply"]);
    assert_gate(&ran, "you", "protection", "the protection of main is not what you saw");
    assert_eq!(world.github.kept(|kept| kept.protection["main"].clone()), theirs);
    assert!(!has_timers(&world), "{ran:?}");
    world.github.kept(|kept| kept.protection.remove("main"));
    let ran = world.pulsar(&["setup", "apply"]);
    assert_eq!((ran.code, has_timers(&world)), (Some(0), true), "it is as the person saw it: {ran:?}");
}

#[test]
fn a_change_of_the_sandbox_after_the_checks_runs_them_again() {
    let world = to_pull();
    let tested = world.sessions().len();
    assert!(tested > 0, "the checks ran in no session");
    assert_waits_for_merge(&world.pulsar(&["setup", "apply"]));
    assert_eq!(world.sessions().len(), tested, "nothing changed, and the checks ran again");
    let hosts = json!({"sandbox": {"allowed_domains": ["github.com", "api.github.com", "example.org"]}});
    let number = number_of(&answered(&world, &hosts));
    assert_waits_for_merge(&world.at_terminal(&["setup", "apply", "--plan", &number], "y\n"));
    assert_eq!(world.sessions().len(), 2 * tested, "the checks and the login run in the new sandbox");
    let bare = world.path("demo.git").display().to_string();
    let sent = world.git(&["-C", &bare, "show", &format!("pulsar-init:{SETTINGS}")], "");
    assert!(sent.contains("example.org"), "{sent}");
}

#[test]
fn a_pull_request_that_the_person_closed_is_not_opened_again() {
    let mut world = world!().before_setup();
    world.set("PULSAR_SETUP_WAIT", "40");
    world.set("PULSAR_SETUP_LOOK", "0.2");
    let step = Cell::new(0);
    let close = || {
        step.set(step.get() + 1);
        if step.get() == 2 {
            set_pull(&world, "closed", Value::Null);
        }
    };
    let steps = [("Start?", "y"), ("The setup goes on by itself after it", "")];
    let waited = at_terminal_meanwhile(&world, &["setup"], &steps, close);
    assert_shown(&waited, "[YOU ] merge: you closed the pull request");
    assert_eq!(waited.code, Some(3), "{waited:?}");

    world.set("PULSAR_SETUP_WAIT", "0");
    let pulls = || world.github.kept(|kept| kept.lists["pulls"].len());
    assert_gate(&world.pulsar(&["setup", "apply"]), "you", "pull request", "you closed the pull request");
    assert_eq!(pulls(), 1);
    set_pull(&world, "open", Value::Null);
    assert_waits_for_merge(&world.pulsar(&["setup", "apply"]));
    assert_eq!(pulls(), 1);
}

#[test]
fn changes_of_the_person_stop_the_branch_and_the_commit() {
    let world = world!().before_setup();
    let mine = world.checkout().join("mine.txt");
    let apply = || world.pulsar(&["setup", "apply"]);
    world.write("demo/mine.txt", "x");
    let ran = world.at_terminal(&["setup"], "y\n");
    assert_gate(&ran, "you", "branch", "the checkout has changes that are not committed");
    assert_eq!(world.git(&["branch", "--show-current"], ""), "main");
    fs::remove_file(&mine).expect("the file");

    // Without the app the setup stops before its commit.
    let key = |from: &str, to: &str| fs::rename(world.path(from), world.path(to)).expect("the key of the app");
    key("config/demo.app.pem", "away");
    assert_gate(&apply(), "you", "identity", "the agents have no GitHub App yet");
    key("away", "config/demo.app.pem");
    world.write("demo/mine.txt", "x");
    assert_gate(&apply(), "you", "branch", "files that are not pulsar's are changed: mine.txt");
    fs::remove_file(&mine).expect("the file");

    let shared = world.checkout().join("CLAUDE.md");
    let ours = fs::read_to_string(&shared).expect("pulsar's section");
    fs::write(&shared, format!("my note\n\n{ours}")).expect("a note");
    assert_gate(&apply(), "you", "pull request", "CLAUDE.md has a change that is not pulsar's");
    assert_eq!(world.git(&["rev-parse", "pulsar-init"], ""), world.main(), "a commit with the note of the person");
    fs::write(&shared, ours).expect("the note goes");
    assert_waits_for_merge(&apply());
}

/// The repository as GitHub makes it, with no branch. The folder here has one file, `mine.txt`, and no commit.
fn with_no_commit() -> World {
    let world = world!().before_setup();
    let bare = world.path("demo.git").display().to_string();
    world.git(&["-C", &bare, "update-ref", "-d", "refs/heads/main"], "");
    fs::remove_dir_all(world.checkout()).expect("the checkout");
    world.git(&["init", "-q", "-b", "main", &world.checkout().display().to_string()], "");
    world.git(&["remote", "add", "origin", "https://github.com/acme/demo.git"], "");
    world.write("demo/mine.txt", "mine");
    world.git(&["add", "mine.txt"], "");
    world
}

#[test]
fn a_repository_with_no_commit_gets_an_empty_one_after_the_yes() {
    let world = with_no_commit();
    let bare = world.path("demo.git").display().to_string();
    let hub = |args: &[&str]| world.git(&[&["-C", &bare], args].concat(), "");
    let no = world.at_terminal(&["setup"], "n\n");
    assert!(no.out.contains("a first commit on `main`") && no.code != Some(0), "{no:?}");
    assert_eq!(hub(&["for-each-ref"]), "", "a branch without a yes");
    let yes = world.at_terminal(&["setup"], "y\n");
    assert_gate(&yes, "you", "branch", "the checkout has changes that are not committed");
    assert_eq!(hub(&["ls-tree", "-r", "main"]), "", "a file of the person went out");
    assert_eq!((hub(&["rev-list", "--count", "main"]).as_str(), world.checkout().join("mine.txt").is_file()), ("1", true));
}

#[test]
fn commits_that_are_not_pushed_are_the_persons_to_push() {
    let world = with_no_commit();
    world.git(&["commit", "-q", "-m", "mine"], "");
    let ran = world.pulsar(&["setup", "plan"]);
    assert!(ran.code == Some(1) && ran.err.contains("git push -u origin HEAD") && !ran.out.contains("--plan"), "{ran:?}");
    world.git(&["push", "-q", "-u", "origin", "HEAD"], "");
    plan(&world);
}

#[test]
fn an_offered_command_runs_only_after_a_yes() {
    let world = world!().before_setup();
    login_with_scopes(&world, "'repo'");
    let scopes = || fs::read_to_string(world.path("scopes")).expect("the scopes").trim().to_string();
    let no = at_terminal_meanwhile(&world, &["setup"], &[("Start?", "y"), ("Run it now?", "n")], || {});
    assert_shown(
        &no,
        "[YOU ] github: your GitHub login cannot push a workflow file. Run in a terminal: gh auth refresh -h github.com -s workflow",
    );
    assert_eq!(scopes(), "'repo'", "the command ran");
    let yes = at_terminal_meanwhile(&world, &["setup", "apply"], &[("Run it now?", "y")], || {});
    assert_shown(&yes, "[YOU ] merge: merge the pull request");
    assert_eq!(scopes(), "'repo', 'workflow'");
}

/// Each fault is made alone and taken back, so only its own gate stops.
#[test]
fn status_names_what_broke_on_this_computer() {
    let mut world = finished();
    let status = |world: &World| world.pulsar(&["setup", "status"]);
    login_with_scopes(&world, "'repo'");
    assert_gate(&status(&world), "you", "github", "gh auth refresh -h github.com -s workflow");
    world.write("scopes", "'repo', 'workflow'");

    let about = json!({"id": 10, "name": "demo", "full_name": "acme/demo", "private": false, "default_branch": "main",
                       "owner": contract::github::owner(), "permissions": {"admin": false}});
    world.github.answer("GET /repos/acme/demo", 200, about);
    assert_gate(&status(&world), "you", "github", "no administrator of acme/demo");
    world.github.answer_as_before("GET /repos/acme/demo");

    let git = fs::read_to_string(world.path("home/.gitconfig")).expect("the settings of git");
    world.write("home/.gitconfig", &format!("{git}[url \"git@github.com:\"]\n\tpushInsteadOf = https://github.com/\n"));
    assert_gate(&status(&world), "you", "github", "insteadOf");
    world.write("home/.gitconfig", &git);

    fs::remove_file(world.path("home/.claude/.credentials.json")).expect("the login of the account");
    assert_gate(&status(&world), "you", "account", "no login in ");
    world.write("home/.claude/.credentials.json", "{}");

    for (name, broken, gate, says) in [
        ("bwrap", "echo 'no user namespace' >&2; exit 1", "sandbox", "bubblewrap cannot make a sandbox: no user namespace"),
        ("loginctl", "echo no", "linger", "loginctl enable-linger"),
    ] {
        let (at, aside) = (world.path("bin").join(name), world.path("aside"));
        fs::rename(&at, &aside).expect("the stand-in");
        world.program(name, broken);
        assert_gate(&status(&world), "you", gate, says);
        fs::rename(&aside, &at).expect("the stand-in");
    }
    let whole = status(&world);
    assert_eq!(whole.code, Some(0), "only these were broken: {whole:?}");

    // The computer around the suite can have `socat` too, so this PATH has only what the program needs.
    fs::create_dir(world.path("few")).expect("a folder");
    for tool in ["env", "bash", "sh", "cat", "python3", "openssl"] {
        symlink(Path::new("/usr/bin").join(tool), world.path("few").join(tool)).expect("a link");
    }
    fs::remove_file(world.path("bin/socat")).expect("the stand-in");
    let path = format!("{}:{}", world.path("bin").display(), world.path("few").display());
    world.set("PATH", &path);
    assert_gate(&status(&world), "you", "tools", "this computer lacks socat");
}

#[test]
fn a_check_whose_program_the_sandbox_hides_is_named() {
    let mut world = world!().before_setup();
    world.write("home/.local/bin/mytool", "#!/bin/sh\n");
    fs::set_permissions(world.path("home/.local/bin/mytool"), fs::Permissions::from_mode(0o755)).expect("a program");
    let path = format!("{}:/usr/bin:/bin:{}", world.path("bin").display(), world.path("home/.local/bin").display());
    world.set("PATH", &path);
    let number = number_of(&answered(&world, &json!({"checks": {"test": "mytool check"}})));
    world.at_terminal(&["setup", "apply", "--plan", &number], "y\nn\n");
    let says = "the sandbox hides ~/.local/bin/mytool, which a check needs. Run in a terminal: sudo install -m 755";
    assert_gate(&world.pulsar(&["setup", "status"]), "you", "tools", says);
}

#[test]
fn what_breaks_later_on_github_is_seen_and_mended() {
    let world = finished();
    let status = || world.pulsar(&["setup", "status"]);
    world.github.kept(|kept| kept.protection.remove("agents/pulsar/main")).expect("its protection");
    assert_gate(&status(), "todo", "protection", "agents/pulsar/main has no protection");
    assert_eq!(world.pulsar(&["setup", "apply"]).code, Some(0), "the yes still covers the same change");
    world.github.kept(|kept| kept.lists.get_mut("labels").expect("the labels").clear());
    assert_gate(&status(), "todo", "labels", "labels are missing");
    assert_eq!(world.pulsar(&["setup", "apply"]).code, Some(0));
    let whole = status();
    assert_eq!(whole.code, Some(0), "{whole:?}");
}

/// The person's own change is taken only when GitHub's record names each step from the accepted commit, and them at it.
#[test]
fn a_record_that_does_not_show_each_push_is_no_yes() {
    let world = world!();
    world.sync();
    let settings = |more: &str| CONFIG.replace("allowed_domains = [", &format!("{more}allowed_domains = ["));
    let first = world.main();
    let second = world.merge(ACME, &[(SETTINGS, &settings("# mine\n"))]);
    let third = world.merge(BOB, &[(SETTINGS, &settings("allow_read = [\"~/x\"]\n"))]);
    let last = world.merge(ACME, &[(SETTINGS, &settings("allow_read = [\"~/x\"]\n# mine\n"))]);
    let person = |login: &str, id: u32| json!({"login": login, "id": id, "type": "User"});
    let entry =
        |before: &str, after: &str, actor: Value| json!({"before": before, "after": after, "activity_type": "push", "actor": actor});
    let (newest, oldest) = (entry(&third, &last, person("acme", 1)), entry(&first, &second, person("acme", 1)));
    let with = |actor: Value| json!([newest, entry(&second, &third, actor), oldest]);
    let synced = |record: Value| {
        world.github.answer("GET /repos/acme/demo/activity", 200, record);
        world.pulsar(&["sync"])
    };
    for (record, says) in [
        (json!([newest, oldest]), "has a gap at commit"),
        (with(person("bob", 2)), "bob changed settings"),
        (with(person("acme", 5)), "acme changed settings"), // the same name, and another account
        (with(Value::Null), "pulsar accept"),
        (json!([newest]), "pulsar accept"),
        (json!([]), "pulsar accept"),
        (json!({"message": "x"}), "pulsar accept"),
    ] {
        let ran = synced(record);
        assert!(ran.code != Some(0) && ran.err.contains("you did not accept that on this computer"), "{says}: {ran:?}");
        assert!(ran.err.contains(says) && ran.err.contains("sandbox.allow_read"), "{says}: {ran:?}");
    }
    let mine = synced(with(person("acme", 1)));
    assert!(mine.code == Some(0) && mine.out.contains("This computer took the settings that you changed"), "{mine:?}");
}

#[test]
fn a_link_that_comes_later_stops_sync_and_verify() {
    let world = world!();
    world.sync();
    fs::create_dir(world.checkout().join("tools")).expect("a folder");
    symlink("tools", world.checkout().join("docs")).expect("a link");
    world.merge(BOB, &[("tools/RULES.md", "rules\n")]);
    world.sync(); // this link decides nothing
    symlink("../../tools/RULES.md", world.checkout().join(".skills/pulsar/RULES.md")).expect("a link");
    world.merge(BOB, &[]);
    let sync = world.pulsar(&["sync"]);
    assert!(sync.code != Some(0) && sync.err.contains(".skills/pulsar/RULES.md` is a link"), "{sync:?}");
    let verify = world.pulsar(&["verify", "."]);
    assert!(verify.code != Some(0) && verify.err.contains("nothing ran") && verify.err.contains("is a link"), "{verify:?}");
    assert!(world.sessions().is_empty());
}

#[test]
fn each_setting_that_decides_what_runs_waits_for_a_yes() {
    let more =
        "[trust]\npeople = []\nbots = []\n[merge]\nowner_merges = []\n[review]\nscope = \"agents\"\n[checks]\ntest = \"make test\"\n";
    let config = format!("{CONFIG}{more}");
    let world = world!(&config);
    world.sync();
    for (old, new, name) in [
        ("deny_read = [\"~\"]", "deny_read = []", "sandbox.deny_read"),
        ("free_gb = 0", "free_gb = 1", "limits.free_gb"),
        ("people = []", "people = [\"mallory\"]", "trust.people"),
        ("bots = []", "bots = [\"x[bot]\"]", "trust.bots"),
        ("owner_merges = []", "owner_merges = [\"src/\"]", "merge.owner_merges"),
        ("scope = \"agents\"", "scope = \"all\"", "review.scope"),
        ("github_app = \"", "github_app = \"x", "identity.github_app"),
        ("make test", "true", "checks.test"),
    ] {
        assert!(config.contains(old), "{old}");
        world.merge(BOB, &[(SETTINGS, &config.replacen(old, new, 1))]);
        let ran = world.pulsar(&["sync"]);
        let says = format!("bob changed settings of the repository, and you did not accept that on this computer: {name}: ");
        assert!(ran.code != Some(0) && ran.err.contains(&says), "{name}: {ran:?}");
        world.merge(BOB, &[(SETTINGS, &config)]);
        world.sync(); // it is as accepted again
    }
}

#[test]
fn a_wrong_answer_is_refused_with_its_reason() {
    let world = world!().before_setup();
    for (given, says) in [
        (json!({"trust": {"control": ["a b"]}}), "trust.control: a b is no GitHub login"),
        (json!({"trust": {"control": ["bob:x"]}}), "trust.control: bob:x is no GitHub login"),
        (json!({"checks": {}}), "name one command"),
        (json!({"checks": {"test": "make test\nrm x"}}), "one line"),
        (json!({"environment": {"setup": "true", "setup_sandbox": false}}), "environment.setup_sandbox: unknown"),
    ] {
        let ran = answered(&world, &given);
        assert!(ran.code == Some(1) && ran.out.is_empty() && ran.err.contains(says), "{given}: {ran:?}");
    }
    let ran = answered(&world, &json!({"trust": {"control": ["bob:12", "eve"]}, "checks": {"test": "make test"}}));
    assert!(ran.code == Some(0) && ran.out.contains("from the page: you, bob:12, eve"), "{ran:?}");
}
