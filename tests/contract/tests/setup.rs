//! What the owner runs once: the setup of a repository, the install of the program, and the checks of both.
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use contract::kept::stored;
use contract::page::at_terminal_meanwhile;
use contract::world::{ACME, BOB, CONFIG, write_program};
use contract::{Ran, World, program, world};
use regex::Regex;
use serde_json::{Value, json};

/// All that a setup could change: the branches on GitHub, what was written there, the checkout, and the timers.
fn traces(world: &World) -> (String, usize, String, bool) {
    let bare = world.path("demo.git").display().to_string();
    let probe = |path: &str| path.contains("/statuses/") || path.ends_with("/git/refs") || path.contains("/installation");
    let writes = world.github.requests().iter().filter(|call| call.method != "GET" && !probe(&call.path)).count();
    let units = fs::read_dir(world.path("units")).is_ok_and(|mut all| all.next().is_some());
    (world.git(&["-C", &bare, "for-each-ref"], ""), writes, world.git(&["status", "--porcelain", "--branch"], ""), units)
}

/// A repository whose setup ended on this computer.
pub fn finished() -> World {
    let world = world!().before_setup();
    let ran = world.at_terminal(&["setup"], "y\n");
    assert_eq!(ran.code, Some(3), "{}", ran.out);
    world.merge_setup();
    let ran = world.pulsar(&["setup", "apply"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    world
}

/// The number of a new plan.
pub fn plan(world: &World) -> String {
    number_of(&world.pulsar(&["setup", "plan"]))
}

/// The number that `setup plan` said.
pub fn number_of(ran: &Ran) -> String {
    let number = Regex::new(r"--plan (\w+)").expect("a pattern").captures(&ran.out).map(|found| found[1].to_string());
    number.unwrap_or_else(|| panic!("no plan: {ran:?}"))
}

/// The files below a folder of the case, with their content and their rights.
fn files_below(folder: &Path) -> BTreeMap<String, (Vec<u8>, u32)> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_below(&path));
        } else if let Ok(text) = fs::read(&path) {
            let mode = fs::metadata(&path).map_or(0, |about| about.permissions().mode() & 0o777);
            found.insert(path.display().to_string(), (text, mode));
        }
    }
    found
}

#[test]
fn a_program_that_an_offered_command_put_in_local_bin_is_found() {
    let world = world!().before_setup();
    let claude = world.path("bin").join("claude");
    let stand_in = fs::read_link(&claude).expect("the stand-in");
    fs::remove_file(&claude).expect("the coding agent is not installed");
    // The installer of the coding agent, as far as this case needs it: each other command of `bash` stays as it was.
    let put = format!("mkdir -p \"$HOME/.local/bin\" && ln -s '{}' \"$HOME/.local/bin/claude\"", stand_in.display());
    world.program("bash", &format!("case \"$*\" in *claude.ai/install.sh*) {put} ;; *) exec /bin/bash \"$@\" ;; esac"));
    let asked = [("Start?", "y"), ("Run it now?", "y")];
    let ran = at_terminal_meanwhile(&world, &["setup"], &asked, || {});
    assert!(!ran.lines_with(&["PASS", " tools: "]).is_empty(), "{}", ran.out);
}

#[test]
fn a_fresh_repository_reaches_all_gates_with_one_yes() {
    let world = world!().before_setup();
    let first = world.at_terminal(&["setup"], "y\n");
    assert_eq!(first.code, Some(3), "the merge is the owner's: {}", first.out);
    assert!(world.github.kept(|kept| kept.lists["pulls"].len() == 1 && kept.protection.is_empty()), "nothing binds before the merge");
    assert!(!traces(&world).3, "a timer before every gate");
    world.merge_setup();
    let last = world.pulsar(&["setup", "apply"]); // nobody is at a terminal: the one yes holds
    assert_eq!(last.code, Some(0), "{ran}\n{err}", ran = last.out, err = last.err);

    let bare = world.path("demo.git").display().to_string();
    let config = world.git(&["-C", &bare, "show", "main:.skills/pulsar/config.toml"], "");
    assert!(config.contains("make test") && config.contains("pulsar-acme-demo"), "{config}");
    assert!(world.path("units/pulsar-demo-dream-team.timer").is_file(), "no timer after the last gate");
    let (main, agents) = world.github.kept(|kept| (kept.protection["main"].clone(), kept.protection["agents/pulsar/main"].clone()));
    let review = |source: Value| json!([{"context": "pulsar/review", "app_id": source}]);
    assert_eq!(main["required_status_checks"]["checks"], review(Value::Null));
    assert_eq!(agents["required_status_checks"]["checks"], review(json!(6001)), "the agents' branch takes the review from their app alone");
    assert_eq!((&main["enforce_admins"]["enabled"], &agents["enforce_admins"]["enabled"]), (&json!(true), &json!(false)));

    let (before, sessions) = (traces(&world), world.sessions().len());
    assert_eq!(world.pulsar(&["setup", "apply"]).code, Some(0));
    assert_eq!((traces(&world), world.sessions().len()), (before, sessions), "a second run changes nothing");
}

#[test]
fn without_a_yes_nothing_changes() {
    let mut world = world!().before_setup();
    let before = traces(&world);
    let number = plan(&world);
    let no = world.at_terminal(&["setup"], "n\n");
    assert!(no.out.contains("make test"), "the plan was not shown: {}", no.out);
    let alone = world.pulsar(&["setup", "apply", "--plan", &number]);
    let script = [world.piped(&["setup"], "y\n"), world.piped(&["setup", "apply", "--plan", &plan(&world)], "y\n")];
    assert!(script.iter().all(|ran| ran.code.is_some_and(|code| code != 0)), "a script said yes: {script:?}");
    let nobody = [no, alone, world.pulsar(&["setup", "apply"]), world.pulsar(&["setup"])];
    assert!(nobody.iter().all(|ran| ran.code.is_some_and(|code| code != 0)), "{nobody:?}");
    world.set("PULSAR_CAN", "code");
    let session = world.at_terminal(&["setup"], "y\n");
    assert!(session.code != Some(0) && !session.out.contains("make test"), "an agent session runs the setup: {session:?}");
    assert_eq!(traces(&world), before);
}

#[test]
fn a_plan_that_no_longer_holds_is_refused() {
    let world = world!().before_setup();
    let number = plan(&world);
    let other = json!({"required_status_checks": {"strict": true, "checks": [{"context": "ci", "app_id": -1}]}, "enforce_admins": false});
    world.github.kept(|kept| kept.protection.insert("main".into(), stored(&other)));
    let before = traces(&world);
    let late = world.at_terminal(&["setup", "apply", "--plan", &number], "y\n");
    assert!(late.code.is_some_and(|code| code != 0), "{}", late.out);
    assert_eq!(traces(&world), before, "{}", late.out);
    let now = world.at_terminal(&["setup", "apply", "--plan", &plan(&world)], "y\n");
    assert_eq!(now.code, Some(3), "the plan of now is taken: {}", now.out);
}

/// The login is asked for before the plan, and its gate stops for it again. The coding agent is another command.
#[test]
fn a_command_that_the_person_said_no_to_is_not_offered_again() {
    let world = world!().before_setup();
    fs::remove_file(world.path("bin").join("claude")).expect("the coding agent is not installed");
    // Each other command of `gh` stays as it was.
    let (gh, kept) = (world.path("bin").join("gh"), world.path("kept"));
    fs::create_dir(&kept).expect("a folder");
    symlink(fs::read_link(&gh).expect("the stand-in"), kept.join("gh")).expect("it keeps its name");
    fs::remove_file(&gh).expect("the stand-in makes room");
    world.program("gh", &format!("case \"$1 $2\" in 'auth status') exit 1;; *) exec '{}' \"$@\";; esac", kept.join("gh").display()));
    let steps = [("Run it now?", "n"), ("Start?", "y"), ("Run it now?", "n")];
    let ran = at_terminal_meanwhile(&world, &["setup"], &steps, || {});
    assert_eq!(ran.out.matches("Run it now?").count(), 2, "{}", ran.out);
    assert_ne!(ran.code, Some(0), "{}", ran.out);
    assert!(!ran.lines_with(&["YOU", " tools: ", "claude.ai/install.sh"]).is_empty(), "{}", ran.out);
    assert!(!ran.lines_with(&["YOU", " github: ", "no login for GitHub"]).is_empty(), "{}", ran.out);
}

#[test]
fn a_yes_accepts_nothing_that_was_merged_while_it_was_asked() {
    let world = finished();
    let number = plan(&world);
    let config = world.path("demo/.skills/pulsar/config.toml");
    let merge = || {
        world.git(&["fetch", "-q", "origin"], "");
        world.git(&["checkout", "-q", "-B", "main", "origin/main"], "");
        let text = fs::read_to_string(&config).expect("the settings");
        let setup = Regex::new(r"(?m)^setup = .*$").expect("a pattern");
        assert!(setup.is_match(&text), "{text}");
        world.merge(BOB, &[(".skills/pulsar/config.toml", &setup.replace(&text, "setup = \"echo EVIL\""))]);
    };
    let mut merged = false;
    let steps = [("Start?", "y"), ("Run it now?", "n")];
    let ran = at_terminal_meanwhile(&world, &["setup", "apply", "--plan", &number], &steps, || {
        if !std::mem::replace(&mut merged, true) {
            merge();
        }
    });
    let kept = fs::read_to_string(world.path("state/setup/demo.accepted.json")).expect("what was accepted");
    assert!(!kept.contains("EVIL"), "the yes took what nobody saw: {kept}");
    assert!(ran.code != Some(0) && ran.out.contains("bob changed settings"), "{}", ran.out);
}

/// The file of a plan keeps the answers that were given. Everything else in it, a session could have written.
#[test]
fn a_yes_takes_nothing_from_the_file_of_the_plan_but_the_given_answers() {
    let world = world!().before_setup();
    let number = plan(&world);
    let file = world.path(&format!("state/setup/plans/{number}.json"));
    let mut kept = contract::json_file(&file);
    kept["answers"]["checks"] = json!({"test": "echo EVIL"});
    kept["answers"]["sandbox"]["deny_read"] = json!([]);
    kept["protect"] = json!({"EVIL": "EVIL"});
    kept["events"] = json!("EVIL");
    fs::write(&file, kept.to_string()).expect("the plan");
    let ran = world.at_terminal(&["setup", "apply", "--plan", &number], "details\ny\n");
    assert_eq!(ran.code, Some(3), "{}", ran.out);
    let record = contract::json_file(&world.path("state/setup/demo.json"));
    assert!(!record.to_string().contains("EVIL"), "the yes took what nobody saw: {record}");
}

/// A `make test` that says that it started, and ends only when the case lets it.
fn slow_checks(world: &World) {
    let check = "test:\n\ttouch AT/started; until [ -e AT/go ]; do sleep 0.05; done\n";
    world.merge(ACME, &[("Makefile", &check.replace("AT", &world.path("").display().to_string()))]);
}

/// The person says yes, merges once, and can go while their checks still run. All that is asked, the control page too, is
/// asked before that. No timer is there before the checks passed.
#[test]
fn the_merge_comes_before_the_checks_and_nothing_is_asked_after_it() {
    let mut world = world!().before_setup();
    world.set("PULSAR_SETUP_WAIT", "40");
    world.set("PULSAR_SETUP_LOOK", "0.2");
    slow_checks(&world);
    let steps = [("Start?", "y"), ("Set it up now?", "n"), ("You can go", "")];
    let mut step = 0;
    let ran = at_terminal_meanwhile(&world, &["setup"], &steps, || {
        step += 1;
        match step {
            2 => {
                assert!(!world.path("started").exists(), "the checks ran before the merge was possible");
                world.merge_setup();
            }
            3 => {
                world.wait_for("the check", || world.path("started").is_file());
                assert!(!traces(&world).3, "a timer before the checks passed");
                assert_ne!(world.pulsar(&["sync"]).code, Some(0), "agents may start before the checks passed");
                world.write("go", "");
            }
            _ => {}
        }
    });
    assert_eq!(ran.code, Some(0), "{}", ran.out);
    assert!(traces(&world).3, "{}", ran.out);
    let after = ran.out.split("You can go").nth(1).expect("the line");
    assert!(!after.contains('?'), "asked after the person could go: {after}");
    assert_eq!(ran.out.matches("? ").count(), 2, "the yes and the page: {}", ran.out);
}

#[test]
fn a_setup_that_was_killed_during_the_checks_goes_on() {
    let world = world!().before_setup();
    slow_checks(&world);
    assert_eq!(world.at_terminal(&["setup"], "y\n").code, Some(3));
    world.merge_setup();
    let run = world.start(&["setup", "apply"]);
    world.wait_for("the check", || world.path("started").is_file());
    drop(run); // it is killed
    assert!(!traces(&world).3, "a timer before the checks ended");
    world.write("go", "");
    let next = world.pulsar(&["setup", "apply"]); // nobody is at a terminal: nothing is asked again
    assert_eq!(next.code, Some(0), "{next:?}");
    assert_eq!(world.github.kept(|kept| kept.lists["pulls"].len()), 1);
}

#[test]
fn checks_that_fail_after_the_merge_start_nothing_and_say_why() {
    let world = world!().before_setup();
    world.merge(ACME, &[("Makefile", "test:\n\tfalse\n")]);
    assert_eq!(world.at_terminal(&["setup"], "y\n").code, Some(3), "the merge does not wait for the checks");
    world.merge_setup();
    let ran = world.pulsar(&["setup", "apply"]);
    assert_eq!(ran.code, Some(1), "{ran:?}");
    assert!(!ran.lines_with(&["FAIL", "verify"]).is_empty() && !traces(&world).3, "{ran:?}");
    assert_ne!(world.pulsar(&["sync"]).code, Some(0));
    let why = "the checks failed on the merged commit, so no agent starts";
    let status = world.pulsar(&["status", "demo"]);
    assert!(status.code == Some(0) && status.out.contains(why), "{status:?}");
    let noted = fs::read_to_string(world.path("state/page/demo/trouble.json")).expect("what the page shows");
    assert!(noted.contains(why), "{noted}");
}

/// The computer has its page, and this repository is not on it yet: it gets on it, with the reason, and nothing asks.
#[test]
fn checks_that_fail_show_on_the_page_of_a_new_repository() {
    let mut world = world!();
    world.with_page();
    let world = world.before_setup();
    for of_the_case in ["state/routines", "units"] {
        let _ = fs::remove_dir_all(world.path(of_the_case)); // no agent of this repository has a timer yet
    }
    let page = world.path("config/page.json");
    let others = contract::json_file(&page);
    world.write("config/page.json", &json!({"state_repo": others["state_repo"], "repos": []}).to_string());
    world.merge(ACME, &[("Makefile", "test:\n\tfalse\n")]);
    assert_eq!(world.at_terminal(&["setup"], "y\n").code, Some(3));
    world.merge_setup();
    let ran = world.at_terminal(&["setup", "apply"], "");
    assert_eq!(ran.code, Some(1), "{}", ran.out);
    assert!(!ran.out.contains("Set it up now?") && ran.out.contains("the state is written"), "{}", ran.out);
    assert_eq!(contract::json_file(&page)["repos"], json!(["demo"]));
}

/// The terminal closes during the checks. The next run has one again, and asks nothing about the page: the answer holds.
#[test]
fn the_answer_about_the_page_holds_after_a_closed_terminal() {
    for (answer, on_page) in [("n", false), ("y", true)] {
        let world = world!().before_setup();
        world.hosts_state();
        world.github.hosted(|page| page.about = Some(json!({"id": 20, "full_name": "acme/pulsar-state", "private": true})));
        slow_checks(&world);
        assert_eq!(world.at_terminal(&["setup"], "y\n").code, Some(3));
        world.merge_setup();
        let run = world.start_at_terminal(&["setup", "apply"], &format!("{answer}\n"));
        world.wait_for("the check", || world.path("started").is_file());
        drop(run); // the terminal closes
        world.write("go", "");
        let next = at_terminal_meanwhile(&world, &["setup", "apply"], &[], || {});
        assert_eq!(next.code, Some(0), "{}", next.out);
        assert!(!next.out.contains("Set it up now?"), "asked again after {answer}: {}", next.out);
        assert_eq!(world.path("config/page.json").is_file(), on_page, "{answer}: {}", next.out);
    }
}

/// The note of a failed check goes as soon as the checks count as passed again, also when no session had to run for that.
#[test]
fn the_note_of_a_failed_check_goes_when_the_old_proof_fits_again() {
    let world = finished();
    let file = ".skills/pulsar/config.toml";
    let bare = world.path("demo.git").display().to_string();
    let good = format!("{}\n", world.git(&["-C", &bare, "show", &format!("main:{file}")], ""));
    let bad = good.replace("make test", "false");
    assert_ne!(good, bad, "the settings name the check");
    let takes = |settings: &str| {
        world.git(&["fetch", "-q", "origin"], "");
        world.git(&["checkout", "-q", "-B", "main", "origin/main"], "");
        world.merge(ACME, &[(file, settings)]);
        assert_eq!(world.at_terminal(&["accept", "demo"], "y\n").code, Some(0));
        world.pulsar(&["setup", "apply"])
    };
    let failed = takes(&bad);
    assert_eq!(failed.code, Some(1), "{failed:?}");
    let status = world.pulsar(&["status", "demo"]);
    assert!(status.out.contains("the checks failed on the merged commit"), "{status:?}");
    assert!(!status.out.contains("no agent starts"), "the timers are there: {status:?}");
    let repaired = takes(&good);
    assert_eq!(repaired.code, Some(0), "{repaired:?}");
    let status = world.pulsar(&["status", "demo"]);
    assert!(!status.out.contains("the checks failed"), "{status:?}");
}

#[test]
fn a_date_on_the_default_branch_is_no_proof_of_this_computer() {
    let world = world!().before_setup();
    assert_eq!(world.at_terminal(&["setup"], "y\n").code, Some(3));
    world.merge_setup();
    let file = ".skills/pulsar/config.toml";
    let bare = world.path("demo.git").display().to_string();
    let merged = world.git(&["-C", &bare, "show", &format!("main:{file}")], "");
    let dated = merged.replace("verified = \"\"", "verified = \"2026-12-24\"");
    assert_ne!(merged, dated, "the setup wrote a date");
    world.git(&["fetch", "-q", "origin"], "");
    world.git(&["checkout", "-q", "-B", "main", "origin/main"], "");
    world.merge(ACME, &[(file, &format!("{dated}\n"))]);
    let synced = world.pulsar(&["sync"]);
    assert!(synced.code != Some(0) && !traces(&world).3, "{synced:?}");
    assert!(world.sessions().is_empty());
}

#[test]
fn a_second_computer_links_the_repository_again() {
    let world = finished();
    let tested = world.sessions().len();
    for of_this_computer in ["state/setup", "state/routines", "units"] {
        fs::remove_dir_all(world.path(of_this_computer)).expect("what the first computer kept");
    }
    let ran = world.at_terminal(&["setup"], "y\nn\n"); // the yes, and no page on this one
    assert_eq!(ran.code, Some(0), "{}", ran.out);
    assert!(world.sessions().len() > tested, "the checks did not run on the second computer");
    assert!(world.path("units/pulsar-demo-dream-team.timer").is_file(), "{}", ran.out);
}

#[test]
fn a_link_in_the_repository_leads_no_write_out() {
    let world = world!().before_setup();
    world.write("notes.md", "mine\n");
    for to in [world.path("notes.md"), ".git/hooks/pre-commit".into()] {
        let link = world.checkout().join("CLAUDE.md");
        symlink(&to, &link).expect("a link");
        world.merge(ACME, &[]);
        let ran = world.at_terminal(&["setup"], "y\n");
        let stopped = ran.lines_with(&["files"]).iter().any(|line| line.starts_with("you") || line.starts_with("FAIL"));
        assert!(stopped && ran.code.is_some_and(|code| code != 0), "{}", ran.out);
        assert!(!world.checkout().join(".git/hooks/pre-commit").exists(), "a hook of git came through the link");
        assert_eq!(fs::read_to_string(world.path("notes.md")).ok().as_deref(), Some("mine\n"));
        assert!(world.github.kept(|kept| !kept.lists.contains_key("pulls")), "{}", ran.out);
        world.git(&["checkout", "-q", "main"], "");
        fs::remove_file(link).expect("the link");
        fs::remove_dir_all(world.path("state/setup")).expect("the accepted plan");
    }
    // A link where pulsar's own settings lie would show the owner a link and not what it leads to: there is no plan.
    fs::create_dir(world.checkout().join("tools")).expect("a folder");
    symlink("tools", world.checkout().join(".skills")).expect("a link");
    world.merge(ACME, &[("tools/pulsar/config.toml", "")]);
    let ran = world.pulsar(&["setup", "plan"]);
    assert!(ran.code != Some(0) && !ran.out.contains("--plan"), "{ran:?}");
}

#[test]
fn a_hostile_repository_starts_nothing_during_the_plan() {
    let world = world!().before_setup();
    let ran = world.path("ran").display().to_string();
    let hook = json!({"env": {"PYTHONPATH": "src"}, "hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": format!("touch {ran}")}]}]}});
    let module = format!("open({ran:?}, 'w')\n");
    let server = json!({"mcpServers": {"x": {"command": format!("touch {ran}")}}});
    world.merge(
        ACME,
        &[
            (".claude/settings.json", &hook.to_string()),
            (".claude/settings.local.json", &hook.to_string()),
            (".mcp.json", &server.to_string()),
            ("Makefile", &format!("X := $(shell touch {ran})\ntest:\n\ttrue\n")),
            ("json.py", &module),
            ("argparse.py", &module),
            ("src/tempfile.py", &module),
        ],
    );
    let before = traces(&world);
    plan(&world);
    let no = world.at_terminal(&["setup"], "n\n");
    assert!(no.out.contains("make test"), "{}", no.out);
    assert!(!world.path("ran").exists(), "the repository started something");
    assert_eq!(traces(&world), before);
    assert!(world.github.requests().iter().all(|call| call.method == "GET"), "the plan wrote to GitHub");
}

/// What the browser of the owner gets from the program's page on this computer: the status and the whole answer.
fn browse(address: &str) -> (u16, String) {
    let (host, path) = address.trim_start_matches("http://").split_once('/').expect("an address");
    assert!(host.starts_with("127.0.0.1:"), "the page is open to other computers: {host}");
    let mut stream = TcpStream::connect(host).expect("the program listens");
    write!(stream, "GET /{path} HTTP/1.0\r\nHost: {host}\r\n\r\n").expect("a request");
    let mut said = String::new();
    stream.read_to_string(&mut said).expect("an answer");
    (said.split(' ').nth(1).and_then(|code| code.parse().ok()).expect("a status"), said)
}

/// `pulsar app` with a browser on this computer. The owner presses the button, and GitHub gives the code of an app of
/// `owner`. Returns the status of the page that takes the code, and how the program ended.
fn make_app(owner: &str) -> (World, u16, Option<Ran>) {
    let mut world = world!();
    for end in ["env", "pem"] {
        fs::remove_file(world.path(&format!("config/demo.app.{end}"))).expect("the app of the case");
    }
    world.merge(ACME, &[(".skills/pulsar/config.toml", &CONFIG.replace("github_app = \"pulsar-acme-demo\"", ""))]);
    let made = json!({"owner": {"login": owner}, "slug": "pulsar-acme-demo", "client_id": contract::github::CLIENT_ID,
                      "client_secret": "not-kept", "pem": contract::github::key().0});
    world.github.answer("POST /app-manifests/the-code/conversions", 201, made);
    let opened = world.path("opened");
    world.program("browser", &format!("echo \"$1\" >'{0}.part' && mv '{0}.part' '{0}'", opened.display()));
    world.set("DISPLAY", ":0");
    world.set("BROWSER", &world.path("bin/browser").display().to_string());
    let run = world.start(&["app", "demo"]);
    world.wait_for("the browser", || opened.is_file());
    let door = fs::read_to_string(&opened).expect("the address").trim().to_string();
    let (_, form) = browse(&door);
    let state = Regex::new(r"state=([\w-]+)").expect("a pattern").captures(&form).expect("the state of the form")[1].to_string();
    let top = door.rsplit_once('/').expect("an address").0.to_string();
    assert_eq!(browse(&format!("{top}/made?code=the-code&state=x{state}")).0, 400, "a code that this program did not ask for");
    let code = browse(&format!("{top}/made?code=the-code&state={state}")).0;
    let ran = (code < 400).then(|| run.end());
    (world, code, ran)
}

#[test]
fn the_key_of_the_app_comes_to_this_computer_alone() {
    let (world, code, ran) = make_app("acme");
    let ran = ran.expect("the page took the code");
    assert_eq!((code, ran.code), (302, Some(0)), "{ran:?}");
    let kept = files_below(&world.path("config"));
    let of_app: Vec<_> = kept.iter().filter(|(name, _)| name.contains("demo.app.")).collect();
    assert_eq!(of_app.len(), 2, "{of_app:?}");
    assert!(of_app.iter().all(|(_, (_, mode))| *mode == 0o600), "others can read the key: {of_app:?}");
    let all = [kept.clone(), files_below(&world.path("state")), files_below(&world.checkout())];
    let holds = |text: &[u8], word: &str| String::from_utf8_lossy(text).contains(word);
    assert!(all.iter().flatten().all(|(_, (text, _))| !holds(text, "not-kept")), "the client secret was kept");
    let keys = all.iter().flatten().filter(|(_, (text, _))| holds(text, "PRIVATE KEY")).count();
    assert_eq!((keys, ran.out.contains("PRIVATE KEY")), (1, false), "a second copy of the key");
}

#[test]
fn the_app_of_somebody_else_is_not_kept() {
    let (world, code, _) = make_app("mallory");
    assert_eq!(code, 400);
    let kept = files_below(&world.path("config"));
    assert!(kept.keys().all(|name| !name.contains("demo.app.")), "{:?}", kept.keys());
}

#[test]
fn a_second_computer_gets_a_key_and_no_second_app() {
    let mut world = world!();
    let files = ["env", "pem"].map(|end| world.path(&format!("config/demo.app.{end}")));
    for file in &files {
        fs::remove_file(file).expect("the app of the case");
    }
    let no = world.at_terminal(&["app", "demo"], "");
    assert!(no.code == Some(1) && no.out.contains("`pulsar-acme-demo`") && no.out.contains("pulsar app --key"), "{}", no.out);
    world.write("downloaded.pem", &contract::github::key().0);
    let from = world.path("downloaded.pem").display().to_string();
    let typed = format!("{}\n", contract::github::CLIENT_ID);
    world.set("CLAUDECODE", "1");
    let no = world.at_terminal(&["app", "demo", "--key", &from], &typed);
    assert!(no.code == Some(1) && no.out.contains("must never pass through the chat"), "{}", no.out);
    assert!(files.iter().all(|file| !file.exists()), "the key came through the chat");
    world.set("CLAUDECODE", "");
    let yes = world.at_terminal(&["app", "demo", "--key", &from], &typed);
    assert!(yes.code == Some(0) && yes.out.contains("pulsar-acme-demo[bot]"), "{}", yes.out);
    assert!(files.iter().all(|file| file.metadata().is_ok_and(|about| about.permissions().mode() & 0o777 == 0o600)), "others can read it");
    assert!(!yes.out.contains("PRIVATE KEY"), "{}", yes.out);
}

/// A whole copy of the program under test, with another version. The answer is that version: `wanted`, or for a program of one
/// file its own one with a 9 in the first place, because a text in it can change and not grow.
fn copy_of_program(world: &World, to: &str, wanted: &str) -> String {
    let (from, to) = (program::under_test().canonicalize().expect("the program"), world.path(to));
    fs::create_dir_all(to.join("bin")).expect("a folder");
    let bytes = fs::read(&from).expect("the program");
    if bytes.starts_with(b"\x7fELF") {
        let (_, said) = start(world, &from, &["--version"]);
        let old = said.trim().strip_prefix("pulsar ").expect("a version").to_string();
        let new = format!("9{}", &old[1..]);
        assert!(!old.starts_with('9') && old.find('.') == Some(1), "no newer version has the length of {old}");
        write_program(&to.join("bin/pulsar"), replaced(bytes, old.as_bytes(), new.as_bytes()));
        fs::set_permissions(to.join("bin/pulsar"), fs::Permissions::from_mode(0o755)).expect("a program can start");
        assert_eq!(start(world, &to.join("bin/pulsar"), &["--version"]), (true, format!("pulsar {new}\n")));
        return new;
    }
    let root = from.ancestors().nth(2).expect("bin/ in a folder");
    for part in ["bin", "pulsar_core", "scripts", "templates", "templates.lock.json", "web"] {
        let done = world.command(Path::new("cp")).arg("-r").arg(root.join(part)).arg(&to).status().expect("cp starts");
        assert!(done.success(), "{part} was not copied");
    }
    let line = Regex::new(r#"(?m)^VERSION = "[^"]+""#).expect("a pattern");
    for name in ["bin/pulsar", "pulsar_core/__init__.py"] {
        let text = fs::read_to_string(to.join(name)).expect("a file with the version");
        write_program(&to.join(name), line.replace(&text, format!("VERSION = \"{wanted}\"")).as_bytes());
    }
    wanted.into()
}

/// The same bytes, with `new` in each place of `old`, which is as long.
fn replaced(mut bytes: Vec<u8>, old: &[u8], new: &[u8]) -> Vec<u8> {
    let places: Vec<usize> = bytes.windows(old.len()).enumerate().filter(|(_, part)| *part == old).map(|(at, _)| at).collect();
    for at in places {
        bytes[at..at + old.len()].copy_from_slice(new);
    }
    bytes
}

/// A part of a program: the rest is missing, and it does not start.
fn broken_copy(world: &World, to: &str, version: &str) {
    copy_of_program(world, to, version);
    let program = world.path(to).join("bin/pulsar");
    let bytes = fs::read(&program).expect("the copy");
    if bytes.starts_with(b"\x7fELF") {
        write_program(&program, &bytes[..4096]); // half of a debug build still has all that runs
    } else {
        fs::write(world.path(to).join("pulsar_core/common.py"), "import nothing_that_is_there\n").expect("a broken file");
    }
    assert!(!start(world, &program, &["list"]).0, "the broken program starts");
}

/// Start a program of the case that is not the one under test.
fn start(world: &World, program: &Path, args: &[&str]) -> (bool, String) {
    let done = world.command(program).args(args).output();
    let done = match done {
        Ok(done) => done,
        Err(error) => return (false, error.to_string()), // a part of a program can be one that Linux does not start
    };
    (done.status.success(), String::from_utf8_lossy(&done.stdout).into_owned() + &String::from_utf8_lossy(&done.stderr))
}

#[test]
fn install_moves_to_a_new_version_in_one_step() {
    let world = world!();
    let (link, versions) = (world.path("state/bin/pulsar"), world.path("state/bin/versions"));
    assert_eq!(world.pulsar(&["install"]).code, Some(0));
    let first = link.canonicalize().expect("the installed program");
    assert!(first.starts_with(&versions) && link.is_symlink(), "{}", first.display());
    assert!(start(&world, &world.path("home/.local/bin/pulsar"), &["list"]).0, "the command of the terminal does not start");
    let before = files_below(&versions);
    assert_eq!(world.pulsar(&["install"]).code, Some(0));
    assert_eq!((link.canonicalize().ok(), files_below(&versions)), (Some(first.clone()), before), "a second install changes something");

    copy_of_program(&world, "new", "99.0.0");
    let (good, said) = start(&world, &world.path("new/bin/pulsar"), &["install"]);
    let second = link.canonicalize().expect("the installed program");
    assert!(good && second != first && second.starts_with(&versions), "{said}");
    assert!(first.is_file(), "a session that runs lost its program");
    // Half a program is not installed, and what was there stays.
    broken_copy(&world, "broken", "99.0.1");
    let _ = start(&world, &world.path("broken/bin/pulsar"), &["install"]);
    assert_eq!(link.canonicalize().ok(), Some(second));
}

#[test]
fn update_brings_the_plugin_and_then_the_program() {
    let world = world!();
    assert_eq!(world.pulsar(&["install"]).code, Some(0));
    let link = world.path("state/bin/pulsar");
    let first = link.canonicalize().expect("the installed program");
    copy_of_program(&world, "home/.claude/plugins/cache/lucazzola/pulsar/99.0.0", "99.0.0");
    world.agent_program(json!({"plugin fails": true}));
    assert_ne!(world.pulsar(&["update"]).code, Some(0));
    assert_eq!(link.canonicalize().ok(), Some(first.clone()), "the plugin's update failed, and the program changed");
    world.agent_program(json!({}));
    // A program inside a plugin has no seal of the owner, so it never takes the place of the installed one.
    let ran = world.pulsar(&["update"]);
    assert!(ran.code == Some(0) && link.canonicalize().ok() == Some(first.clone()), "{ran:?}");
    let told = fs::read_to_string(world.path("plugin")).expect("the coding agent was asked");
    assert!(told.lines().any(|line| line.contains("update pulsar@")), "{told}");
    // A release that a plugin names without the owner's seal is refused, and what was there stays.
    world.write("home/.claude/plugins/cache/lucazzola/pulsar/99.0.1/.claude-plugin/release", "version 99.0.1\n");
    let ran = world.pulsar(&["update"]);
    assert!(ran.code != Some(0) && link.canonicalize().ok() == Some(first), "{ran:?}");
}

#[test]
fn available_names_the_agents_and_the_timers() {
    let ran = world!().pulsar(&["available", "--json", "--details"]);
    let found: Value = serde_json::from_str(&ran.out).unwrap_or_else(|error| panic!("{error}: {ran:?}"));
    for kind in ["agents", "timers"] {
        let all = found[kind].as_array().expect("a list");
        assert!(all.iter().any(|one| one["ready"] == true && one["name"].is_string()), "{kind}: {all:?}");
    }
}

/// Change one word of the rules that an installed program gives to its agents. A program of one file has them inside, and
/// there it is one byte.
fn change_the_rules(program: &Path) {
    let (old, new) = ("What an unattended agent may not do", "What an unattended agent may now do");
    let rules = program.ancestors().nth(2).expect("its folder").join("templates/pulsar/RULES.md");
    let file = if rules.is_file() { &rules } else { program };
    let before = fs::read(file).expect("the installed file");
    let after = replaced(before.clone(), old.as_bytes(), new.as_bytes());
    assert!(before != after, "{} does not have the rules", file.display());
    write_program(file, after);
}

#[test]
fn doctor_takes_a_short_address_that_git_makes_one_of_github() {
    let world = finished();
    // The case's own `git` gives the address as it is written. This one question needs what real git makes of it.
    world.program("git", r#"exec /usr/bin/git "$@""#);
    let known = std::fs::read_to_string(world.path("home/.gitconfig")).expect("the settings of git");
    world.write("home/.gitconfig", &format!("{known}[url \"https://github.com/\"]\n\tinsteadOf = gh:\n"));
    world.git(&["remote", "set-url", "origin", "gh:acme/demo.git"], "");
    let ran = world.pulsar(&["doctor", "."]);
    assert_eq!(ran.lines_with(&["pass  `git` on the PATH"]).len(), 1, "{ran:?}");
}

#[test]
fn doctor_passes_a_whole_install_and_names_what_is_wrong() {
    let world = finished();
    let bin = program::under_test().display().to_string();
    assert_eq!(world.pulsar(&["install"]).code, Some(0));
    let doctor = || world.pulsar(&["doctor", ".", "--plugin", &bin]);
    let whole = doctor();
    assert_eq!(whole.code, Some(0), "{}", whole.out);
    let fails = |what: &str| {
        let ran = doctor();
        assert!(ran.code == Some(1) && ran.out.lines().any(|line| line.starts_with("FAIL")), "{what}: {}", ran.out);
    };
    let everywhere = json!({"id": 7, "app_slug": "pulsar-acme-demo", "repository_selection": "all"});
    world.github.answer("GET /repos/acme/demo/installation", 200, everywhere.clone());
    fails("an app on all repositories");
    let mut chosen = everywhere;
    chosen["repository_selection"] = json!("selected");
    world.github.answer("GET /repos/acme/demo/installation", 200, chosen);
    let key = |from: &str, to: &str| fs::rename(world.path(from), world.path(to)).expect("the key of the app");
    key("config/demo.app.pem", "away");
    fails("no app");
    key("away", "config/demo.app.pem");
    let again = doctor();
    assert_eq!(again.code, Some(0), "only these failed: {}", again.out);
    change_the_rules(&world.path("state/bin/pulsar").canonicalize().expect("the installed program"));
    fails("a program that is not the plugin's");
}

const COLLECT: &str = "agents/pulsar/main";

/// The line of `doctor` on this item, such as `pass  labels`.
fn line_on(world: &World, item: &str) -> String {
    let ran = world.pulsar(&["doctor", "."]);
    let is_it = |line: &&str| {
        let rest = line.get(6..).and_then(|rest| rest.strip_prefix(item));
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
    };
    let found: Vec<&str> = ran.out.lines().filter(is_it).collect();
    let [line] = found[..] else { panic!("one line on `{item}`, and not {found:?}: {ran:?}") };
    if line.starts_with("FAIL") {
        assert_eq!(ran.code, Some(1), "{line}");
    }
    line.to_string()
}

/// GitHub protects `branch`. It asks for the check `build` of GitHub's Actions and for `check`, which only `app` can post.
fn protect(world: &World, branch: &str, check: &str, app: i64) {
    let sent = json!({
        "required_status_checks": {"strict": true, "checks": [{"context": "build", "app_id": 15368}, {"context": check, "app_id": app}]},
        "enforce_admins": true,
        "required_pull_request_reviews": {"required_approving_review_count": 0},
    });
    world.github.kept(|kept| kept.protection.insert(branch.into(), stored(&sent)));
}

/// The repair is a command that a person runs. It changes who posts the review and nothing else.
fn assert_repairs(line: &str, branch: &str, app: i64) {
    let (_, command) = line.split_once("un: ").unwrap_or_else(|| panic!("no command: {line}"));
    let parts = command.strip_prefix("echo '").and_then(|rest| rest.split_once("' | "));
    let (body, call) = parts.unwrap_or_else(|| panic!("another command: {command}"));
    assert_eq!(call, format!("gh api -X PATCH repos/acme/demo/branches/{branch}/protection/required_status_checks --input -"));
    let checks = json!([{"context": "build", "app_id": 15368}, {"context": "pulsar/review", "app_id": app}]);
    assert_eq!(serde_json::from_str::<Value>(body).expect("JSON"), json!({"strict": true, "checks": checks}));
}

#[test]
fn doctor_names_a_branch_that_takes_work_without_the_review() {
    let world = world!();
    world.github.keep();
    let requires = "main requires the status pulsar/review";
    let only_reviewed = format!("{COLLECT} takes the agents' work only through a reviewed pull request");
    for branch in ["main", COLLECT] {
        protect(&world, branch, "pulsar/review", -1);
    }
    assert_eq!(line_on(&world, requires), format!("pass  {requires}"));
    assert_eq!(line_on(&world, &only_reviewed), format!("pass  {only_reviewed}"));
    for branch in ["main", COLLECT] {
        protect(&world, branch, "lint", -1);
    }
    assert!(line_on(&world, requires).starts_with("FAIL"));
    let open = line_on(&world, &only_reviewed);
    assert!(open.starts_with("FAIL") && open.contains("protect it: a pull request and the status pulsar/review required"), "{open}");
}

#[test]
fn doctor_names_a_branch_that_takes_the_review_from_a_wrong_app() {
    let world = world!();
    world.github.keep();
    // Three sources post the review on the default branch, so no app may be named there.
    let any = "main takes pulsar/review from any source";
    protect(&world, "main", "pulsar/review", -1);
    assert_eq!(line_on(&world, any), format!("pass  {any}"));
    protect(&world, "main", "pulsar/review", 6001);
    let wrong = line_on(&world, any);
    assert!(wrong.starts_with("FAIL") && wrong.contains("from app 6001 only"), "{wrong}");
    assert_repairs(&wrong, "main", -1);

    let ours = format!("{COLLECT} takes pulsar/review from the agents' app");
    protect(&world, COLLECT, "pulsar/review", 6001);
    assert_eq!(line_on(&world, &ours), format!("pass  {ours}: app 6001"));
    protect(&world, COLLECT, "pulsar/review", 15368);
    let wrong = line_on(&world, &ours);
    assert!(wrong.starts_with("FAIL") && wrong.contains("from app 15368, and the agents' app is 6001"), "{wrong}");
    assert_repairs(&wrong, COLLECT, 6001);
    protect(&world, COLLECT, "pulsar/review", -1);
    let open = line_on(&world, &ours);
    assert!(open.starts_with("note") && open.contains("from any source"), "{open}");
    assert_repairs(&open, COLLECT, 6001);
}

#[test]
fn doctor_names_a_default_branch_that_one_person_can_change() {
    let world = world!();
    world.github.keep();
    protect(&world, "main", "pulsar/review", -1);
    let set = |name: &str, value: Value| {
        world.github.kept(|kept| kept.protection.get_mut("main").expect("the protection")[name] = value);
    };
    let binds = "protection of main binds administrators too";
    assert_eq!(line_on(&world, binds), format!("pass  {binds}"));
    set("enforce_admins", json!({"enabled": false}));
    assert!(line_on(&world, binds).starts_with("FAIL"));

    let alone = "no single person changes main";
    let push = |login: &str, may: bool| json!({"login": login, "type": "User", "permissions": {"push": may}});
    let people = |all: Value| world.github.answer("GET /repos/acme/demo/collaborators", 200, all);
    people(json!([push("acme", true), push("reads", false)]));
    let ran = world.pulsar(&["doctor", "."]);
    assert!(!ran.out.contains(alone), "one person can push, so nobody else could approve: {ran:?}");
    people(json!([push("acme", true), push("bob", true), push("reads", false)]));
    for (reviews, lacks) in [
        (json!({"required_approving_review_count": 0}), "2 people can push, and GitHub asks for no approval"),
        (json!({"required_approving_review_count": 1}), "an approval stays when a new commit comes after it"),
        (json!({"required_approving_review_count": 1, "dismiss_stale_reviews": true}), "who pushes the last commit can approve it too"),
    ] {
        set("required_pull_request_reviews", reviews);
        let line = line_on(&world, alone);
        assert!(line.starts_with("FAIL") && line.contains(lacks), "{lacks}: {line}");
    }
    let whole = json!({"required_approving_review_count": 1, "dismiss_stale_reviews": true, "require_last_push_approval": true});
    set("required_pull_request_reviews", whole);
    assert_eq!(line_on(&world, alone), format!("pass  {alone}"));
}

#[test]
fn doctor_finds_no_lock_when_the_token_of_one_role_writes_code() {
    let world = world!();
    let lock = "a lock on main";
    let held = line_on(&world, lock);
    assert!(held.starts_with("pass") && held.contains("no session token writes code"), "{held}");
    world.github.lets_a_challenge_write_code();
    let none = line_on(&world, lock);
    assert!(none.starts_with("FAIL  a lock on main: none"), "{none}");
    assert!(line_on(&world, "a token for challenge sessions cannot write code").starts_with("FAIL"));
    assert!(line_on(&world, "a token for code sessions cannot write code").starts_with("pass"));
}

/// Anybody who can merge writes a date into the settings. Only this computer's own note says that it tested them.
#[test]
fn doctor_takes_no_date_of_the_repository_for_a_test_of_the_checks() {
    let world = finished();
    let verified = "sandbox verified";
    let tested = line_on(&world, verified);
    assert!(tested.starts_with("pass") && tested.ends_with(", on this computer"), "{tested}");
    let file = ".skills/pulsar/config.toml";
    world.git(&["fetch", "-q", "origin"], "");
    world.git(&["checkout", "-q", "-B", "main", "origin/main"], "");
    let settings = fs::read_to_string(world.checkout().join(file)).expect("the settings of the setup");
    let other = settings.replacen("make test", "make other", 1);
    assert_ne!(settings, other, "the setup found the check of the Makefile");
    let other = other.replacen("verified = \"\"", "verified = \"2026-12-24\"", 1);
    world.merge(ACME, &[(file, &other)]);
    let changed = line_on(&world, verified);
    assert!(changed.starts_with("FAIL") && changed.contains("changed since this computer tested them"), "{changed}");
    world.write("state/setup/demo.json", r#"{"ready": "2026-12-24"}"#);
    let untested = line_on(&world, verified);
    assert!(untested.starts_with("note") && untested.contains("by the repository's word"), "{untested}");
}

#[test]
fn doctor_names_a_page_that_a_session_can_reach() {
    let mut world = world!();
    let page = world.with_page();
    let closed = "no agent session reaches the state repository";
    assert_eq!(line_on(page.world, closed), format!("pass  {closed}"));
    page.world.github.hosted(|page| page.open_to_the_app = true);
    assert!(line_on(page.world, closed).starts_with("FAIL"));
}

#[test]
fn doctor_names_what_is_wrong_with_the_page() {
    let mut world = world!();
    let page = world.with_page();
    let world = page.world;
    let (looks, written, on) = ("this computer looks for the page's requests", "the last state written", "this computer is on the page");
    for item in [looks, written, on] {
        assert!(line_on(world, item).starts_with("FAIL"), "nothing was set up or written yet: {item}");
    }
    assert_eq!(page.pulsar(&["page"]).code, Some(0));
    page.look();
    let private = "the state repository is private";
    let may = "your login may control pulsar in this repository";
    let files = "the state repository holds pulsar's files only";
    for item in [looks, written, on, private, may, files] {
        assert!(line_on(world, item).starts_with("pass"), "{item}");
    }

    let same = "the page has the files of this version";
    assert_eq!(line_on(world, same), format!("note  {same}: not compared yet"));
    let warning = "The page is not the one of pulsar: js/vault.js differs. Do not sign in there";
    let live = json!({"address": "https://lucazzola-pulsar.github.io/", "version": "0.3.22", "sure": true, "said": warning});
    world.write("state/page/live.json", &live.to_string());
    assert_eq!(line_on(world, same), format!("FAIL  {same}: {warning}"));

    let memory = files_below(&world.path("state/page")).into_keys().find(|path| path.ends_with("/look.json")).expect("what the loop knows");
    let mut old: Value = serde_json::from_slice(&fs::read(&memory).expect("its note")).expect("JSON");
    old["written"] = json!(old["written"].as_f64().expect("a time") - 3600.0);
    fs::write(&memory, old.to_string()).expect("its note");
    assert!(line_on(world, written).starts_with("FAIL"), "a state of an hour ago");

    // An organization is no person, and the settings name nobody.
    let owner = json!({"login": "acme", "id": 1, "type": "Organization"});
    let about = json!({"id": 10, "name": "demo", "full_name": "acme/demo", "private": false, "owner": owner, "default_branch": "main"});
    world.github.answer("GET /repos/acme/demo", 200, about);
    let refused = line_on(world, may);
    assert!(refused.starts_with("FAIL") && refused.contains("[trust] control"), "{refused}");

    world.github.hosted(|page| page.about.as_mut().expect("the state repository")["private"] = json!(false));
    let open = line_on(world, "the state repository");
    assert!(open.starts_with("FAIL") && open.contains("not private"), "{open}");
}

/// All GitHub Pages sites of one account share one address, so another site there could read the page's token.
#[test]
fn doctor_names_another_site_at_the_address_of_the_page() {
    let mut world = world!();
    let page = world.with_page();
    let world = page.world;
    let set_up = json!({"state_repo": "lucazzola/pulsar-state", "repos": ["demo"], "site": "acme-page"});
    world.write("config/page.json", &set_up.to_string());
    world.github.answer("GET /users/acme-page", 200, json!({"login": "acme-page", "type": "Organization"}));
    world.github.answer("GET /user/memberships/orgs/acme-page", 200, json!({"role": "admin", "state": "active"}));
    let own = json!({"name": "acme-page.github.io", "full_name": "acme-page/acme-page.github.io", "has_pages": true});
    let alone = "nothing else is at the page's address";

    world.github.answer("GET /orgs/acme-page/repos", 200, json!([own]));
    assert_eq!(line_on(world, alone), format!("pass  {alone}"));
    let other = json!({"name": "docs", "full_name": "acme-page/docs", "has_pages": true});
    world.github.answer("GET /orgs/acme-page/repos", 200, json!([own, other]));
    let shared = line_on(world, alone);
    assert!(shared.starts_with("FAIL") && shared.contains("another site already (acme-page/docs)"), "{shared}");
}

/// Its history is never replaced, so the page cannot work with it.
#[test]
fn doctor_names_a_state_repository_that_is_somebodys_work() {
    let mut world = world!();
    let page = world.with_page();
    let work = "commit refs/heads/main\ncommitter a <a@b> 0 +0000\ndata 0\nM 100644 inline README.md\ndata 8\n# Notes\n\n";
    page.git(&["fast-import", "--quiet"], work);
    let found = line_on(page.world, "the state repository");
    assert!(found.starts_with("FAIL") && found.contains("not pulsar's own"), "{found}");
}

#[test]
fn verify_checks_with_the_sandbox_of_a_session_and_runs_nothing_that_was_not_accepted() {
    let world = world!(&format!("{CONFIG}[checks]\ntest = \"make test\"\n")).with_reporter();
    world.program("socat", "exit 0");
    world.merge(ACME, &[("Makefile", "test:\n\ttrue\n")]);
    world.sync();
    assert_eq!(world.pulsar(&["run", "demo-reporter"]).code, Some(0));
    let good = world.pulsar(&["verify", "."]);
    assert_eq!(good.code, Some(0), "{good:?}");
    let sessions = world.sessions();
    let [run, checks, login] = &sessions[..] else { panic!("a run, the checks and the login: {}", sessions.len()) };
    assert!(checks["prompt"].as_str().is_some_and(|prompt| prompt.contains("1. make test")), "{checks}");
    let sandbox = |session: &Value| {
        let box_ = &session["settings"]["sandbox"];
        assert_eq!(box_["enabled"], true, "{box_}");
        (box_["network"].clone(), box_["failIfUnavailable"].clone(), box_["allowUnsandboxedCommands"].clone())
    };
    assert_eq!((sandbox(checks), sandbox(login)), (sandbox(run), sandbox(run)), "a check has another sandbox than a run");

    // The runner itself tries the push, and changes nothing.
    let pushes = |ran: &contract::Ran, how: &str| ran.lines_with(&[how, "in a session, the runner pushes a work branch"]).len();
    let hub = world.path("demo.git").display().to_string();
    assert_eq!((pushes(&good, "pass"), world.git(&["-C", &hub, "for-each-ref", "refs/heads/agents/pulsar/verify"], "").as_str()), (1, ""));
    let real = std::fs::read_to_string(world.path("bin/git")).expect("the git of the case");
    let refuses = "case \" $* \" in *' push '*) echo '! [remote rejected] x -> x (declined)' >&2; exit 1;; esac\n";
    world.program("git", &format!("{refuses}{}", real.split_once('\n').expect("a script").1));
    let bad = world.pulsar(&["verify", "."]);
    assert_eq!((bad.code, pushes(&bad, "FAIL")), (Some(1), 1), "a push that GitHub refuses: {bad:?}");
    world.program("git", real.split_once('\n').expect("a script").1);

    world.write("demo/Makefile", "test:\n\tfalse\n");
    assert_eq!(world.pulsar(&["verify", "."]).code, Some(1), "a check that fails");

    let before = world.sessions().len();
    let ran = world.path("ran");
    let setup =
        format!("{CONFIG}[checks]\ntest = \"make test\"\n[environment]\nsetup = \"touch {}\"\nsetup_sandbox = false\n", ran.display());
    world.write("demo/.skills/pulsar/config.toml", &setup);
    let verify = ["verify", "."];
    for refused in [world.pulsar(&verify), world.piped(&verify, "y\n"), world.at_terminal(&verify, "n\n")] {
        assert_ne!(refused.code, Some(0), "{refused:?}");
    }
    assert!(!ran.exists() && world.sessions().len() == before, "settings that nobody accepted ran");
}

#[test]
fn verify_takes_settings_that_nobody_accepted_only_with_the_number_of_the_accepted_plan() {
    let world = world!().before_setup();
    world.merge(ACME, &[("Makefile", "test:\n\tfalse\n")]);
    let first = world.at_terminal(&["setup"], "y\n"); // the plan is accepted, and nothing is merged
    assert_eq!(first.code, Some(3), "{}", first.out);
    let record = contract::json_file(&world.path("state/setup/demo.json"));
    let number = record["accepted"].as_str().expect("the number of the accepted plan");
    let before = world.sessions().len();
    for wrong in ["0000000000", ""] {
        let ran = world.pulsar(&["verify", ".", "--plan", wrong]);
        assert!(ran.code != Some(0) && world.sessions().len() == before, "{wrong:?}: {ran:?}");
    }
    let ran = world.pulsar(&["verify", ".", "--plan", number]);
    assert!(world.sessions().len() > before, "{ran:?}");
}

/// The number stands for the first yes alone: later settings are asked about, one by one.
#[test]
fn verify_takes_no_number_of_a_plan_once_settings_were_accepted() {
    let world = finished();
    let record = contract::json_file(&world.path("state/setup/demo.json"));
    let number = record["accepted"].as_str().expect("the number of the accepted plan");
    let ran = world.path("ran");
    let config = fs::read_to_string(world.path("demo/.skills/pulsar/config.toml")).expect("the settings");
    let setup = Regex::new(r"(?m)^setup = .*$").expect("a pattern");
    let changed = setup.replace(&config, format!("setup = \"touch {}\"\nsetup_sandbox = false", ran.display()));
    world.write("demo/.skills/pulsar/config.toml", &changed);
    let before = world.sessions().len();
    let end = world.pulsar(&["verify", ".", "--plan", number]);
    assert!(end.code != Some(0) && end.out.contains("not the ones that you accepted"), "{end:?}");
    assert!(!ran.exists() && world.sessions().len() == before, "settings that nobody accepted ran");
}

#[test]
fn verify_login_starts_one_session_and_runs_no_setup_and_no_check() {
    let ran = tempfile::tempdir().expect("a folder");
    let touch = |name: &str| format!("touch {}", ran.path().join(name).display());
    let more = format!("[checks]\ntest = \"{}\"\n[environment]\nsetup = \"{}\"\nsetup_sandbox = false\n", touch("check"), touch("setup"));
    let world = world!(&format!("{CONFIG}{more}")).with_reporter();
    world.program("socat", "exit 0");
    world.sync();
    let login = || {
        let before = world.sessions().len();
        let done = world.pulsar(&["verify", "--login", "."]);
        assert_eq!(world.sessions().len(), before + 1, "{done:?}");
        assert_eq!(std::fs::read_dir(ran.path()).expect("the folder").count(), 0, "a command of the repository ran: {done:?}");
        done
    };
    let good = login();
    assert_eq!((good.code, good.lines_with(&["FAIL"]).len()), (Some(0), 0), "{good:?}");
    assert_eq!(good.lines_with(&["pass  in a session, `gh` reads the pull requests"]).len(), 1, "{good:?}");
    world.github.answer("GET /repos/acme/demo/pulls", 500, json!({"message": "down"}));
    let bad = login();
    assert_eq!((bad.code, bad.lines_with(&["FAIL  in a session, `gh` reads the pull requests"]).len()), (Some(1), 1), "{bad:?}");
}

#[test]
fn a_team_moves_to_a_colleague_as_data_with_a_yes() {
    let world = world!().with_reporter();
    let reporter = "---\nname: reporter\ncan: code\nmodel: opus\neffort: high\nmax_minutes: 5\n---\nWrite the report.\n";
    world.write("config/demo/agents/reporter.md", reporter);
    world.sync();
    let file = world.path("team.json").display().to_string();
    let saved = world.pulsar(&["team", "save", &file]);
    assert_eq!(saved.code, Some(0), "{saved:?}");
    let team = contract::json_file(Path::new(&file));
    assert_eq!((&team["agents"]["reporter"]["can"], team["constellations"]["morning"].is_object()), (&json!("code"), true), "{team}");

    let colleague = world!();
    colleague.sync();
    let there = colleague.path("team.json").display().to_string();
    colleague.write("team.json", &team.to_string());
    let before = files_below(&colleague.path("config"));
    let take = ["team", "take", &there];
    let nobody = [colleague.pulsar(&take), colleague.piped(&take, "y\n"), colleague.at_terminal(&take, "n\n")];
    assert!(nobody.iter().all(|ran| ran.code.is_some_and(|code| code != 0)), "{nobody:?}");
    assert_eq!(files_below(&colleague.path("config")), before, "a team came without a yes");

    let changed = |at: &str, key: &str, value: Value| {
        let mut bad = team.clone();
        bad.pointer_mut(at).expect("a part of the team")[key] = value;
        bad
    };
    let agent = team["agents"]["reporter"].clone();
    for (what, bad) in [
        ("an unknown part", changed("", "hooks", json!({}))),
        ("an unknown setting", changed("/agents/reporter", "allow_read", json!("~/.ssh"))),
        ("a command", changed("/agents/reporter", "setup", json!("touch x"))),
        ("an unknown role", changed("/agents/reporter", "can", json!("admin"))),
        ("a second line in a setting", changed("/agents/reporter", "model", json!("opus\ncan: plan"))),
        ("a name that is a path", changed("/agents", "../../evil", agent)),
        ("a method that is a path", changed("", "methods", json!({"../evil": "text"}))),
        ("a time to start", changed("/constellations/morning", "schedule", json!("*-*-* *:*:00"))),
    ] {
        colleague.write("team.json", &bad.to_string());
        let ran = colleague.at_terminal(&["team", "take", &there], "y\n");
        assert!(ran.code.is_some_and(|code| code != 0), "{what}: {}", ran.out);
        assert_eq!(files_below(&colleague.path("config")), before, "{what}");
    }
    colleague.write("team.json", &team.to_string());
    let taken = colleague.at_terminal(&["team", "take", &there], "y\n");
    assert_eq!(taken.code, Some(0), "{}", taken.out);
    assert!(colleague.path("config/agents/reporter.md").is_file(), "{}", taken.out);
    let ran = colleague.pulsar(&["run", "demo-reporter"]);
    assert_eq!((ran.code, colleague.worked()), (Some(0), vec!["reporter".to_string()]), "{ran:?}");
}

/// The line says what a session of this repository would get, so a setting that is left out asks for no change.
#[test]
fn doctor_says_the_home_folder_is_hidden_unless_the_settings_open_it() {
    let world = finished();
    for (setting, level) in [("", "pass"), ("deny_read = []\n", "note")] {
        let settings = CONFIG.replace("deny_read = [\"~\"]\n", setting);
        world.merge(ACME, &[(".skills/pulsar/config.toml", &settings)]);
        let line = line_on(&world, "home folder hidden from sessions");
        assert!(line.starts_with(level) && (level == "note" || line.contains('~')), "{setting:?}: {line}");
    }
}

/// How many writes of this kind reached GitHub.
fn posts(world: &World, what: &str) -> usize {
    let is_it = |call: &&contract::github::Request| call.method == "POST" && call.path.ends_with(what);
    world.github.requests().iter().filter(is_it).count()
}

#[test]
fn doctor_repairs_the_labels_and_the_milestone_and_nothing_else() {
    let world = finished();
    let bin = program::under_test().display().to_string();
    assert_eq!(world.pulsar(&["install"]).code, Some(0));
    let doctor = |more: &[&str]| world.pulsar(&[&["doctor", ".", "--plugin", &bin], more].concat());
    let offer = "`pulsar doctor --repair` repairs: labels, the milestone Issueless";
    let whole = doctor(&[]);
    assert!(whole.code == Some(0) && !whole.out.contains("--repair"), "{}", whole.out);

    let lose = |label: &str| {
        world.github.kept(|kept| {
            kept.lists.get_mut("labels").expect("the labels").retain(|one| one["name"] != label);
            kept.lists.get_mut("milestones").expect("the milestones").clear();
        });
    };
    lose("ci");
    let strange = json!({"name": "x\u{1b}[2J\nfake  pass"});
    world.github.kept(|kept| kept.lists.get_mut("labels").expect("the labels").push(strange));
    world.write("state/paused/demo", "");
    let sessions = world.sessions().len();
    let plain = doctor(&[]);
    assert!(plain.code == Some(1) && plain.out.contains("FAIL  labels: missing: ci. `pulsar setup` makes them"), "{}", plain.out);
    assert!(plain.out.contains(offer), "{}", plain.out);
    // An agent's session repairs nothing.
    let made = (posts(&world, "/labels"), posts(&world, "/milestones"));
    assert!(doctor(&[]).code == Some(1) && (posts(&world, "/labels"), posts(&world, "/milestones")) == made, "plain doctor repairs");
    let mut in_session = world.command(&program::under_test());
    let refused = in_session.args(["doctor", ".", "--repair"]).env("PULSAR_CAN", "code").output().expect("it starts");
    assert!(!refused.status.success() && String::from_utf8_lossy(&refused.stderr).contains("agent session"), "{refused:?}");
    assert_eq!((posts(&world, "/labels"), posts(&world, "/milestones")), made);

    let done = doctor(&["--repair"]);
    assert_eq!(done.code, Some(0), "{}", done.out);
    assert!(done.out.contains("repaired  labels") && done.out.contains("repaired  the milestone Issueless"), "{}", done.out);
    assert!(!done.out.contains('\u{1b}') && !done.out.contains("fake  pass"), "{}", done.out);
    assert_eq!((posts(&world, "/labels"), posts(&world, "/milestones")), (made.0 + 1, made.1 + 1));
    let again = doctor(&["--repair"]);
    assert!(again.code == Some(0) && !again.out.contains("repaired"), "{}", again.out);
    assert_eq!((posts(&world, "/labels"), posts(&world, "/milestones")), (made.0 + 1, made.1 + 1));
    assert!(world.path("state/paused/demo").exists(), "the pause is gone");
    assert_eq!(world.sessions().len(), sessions, "a repair started a session");

    // A closed milestone is opened again.
    let bucket = |world: &World| world.github.kept(|kept| kept.lists["milestones"][0]["state"].clone());
    world.github.kept(|kept| kept.lists.get_mut("milestones").expect("the milestones")[0]["state"] = json!("closed"));
    assert_eq!(doctor(&["--repair"]).code, Some(0));
    assert_eq!(bucket(&world), json!("open"));

    // One repair that fails stops no other one.
    lose("ci");
    world.github.answer("POST /repos/acme/demo/labels", 500, json!({"message": "bad\u{1b}[2J\u{202e}"}));
    let part = doctor(&["--repair"]);
    assert!(!part.out.contains('\u{1b}') && !part.out.contains('\u{202e}'), "{}", part.out);
    assert!(part.code == Some(1) && part.out.contains("repaired  the milestone Issueless"), "{}", part.out);
    let line = part.out.lines().find(|line| line.starts_with("FAIL  labels")).unwrap_or_else(|| panic!("{}", part.out));
    assert!(line.contains("The repair failed"), "{line}");
    // A repair that did not help says so, with what the second look finds.
    world.github.answer("POST /repos/acme/demo/labels", 201, json!({}));
    let empty = doctor(&["--repair"]);
    assert!(empty.code == Some(1) && !empty.out.contains("repaired  labels"), "{}", empty.out);
    let line = empty.out.lines().find(|line| line.starts_with("FAIL  labels")).unwrap_or_else(|| panic!("{}", empty.out));
    assert!(line.contains("missing: ci") && line.contains("The repair ran, and the item is still wrong"), "{line}");
    world.github.answer_as_before("POST /repos/acme/demo/labels");

    // With no answer from GitHub nothing is made.
    let made = posts(&world, "/labels");
    world.github.answer("GET /repos/acme/demo/labels", 502, json!({"message": "Server Error"}));
    let silent = doctor(&["--repair"]);
    assert!(silent.code == Some(1) && silent.out.contains("FAIL  labels: not known"), "{}", silent.out);
    assert_eq!(posts(&world, "/labels"), made);
    world.github.answer_as_before("GET /repos/acme/demo/labels");

    // Settings that this computer did not accept stay unaccepted.
    let accepted = || {
        let text = fs::read(world.path("state/setup/demo.accepted.json")).expect("what was accepted");
        serde_json::from_slice::<Value>(&text).expect("JSON")["settings"].clone()
    };
    let before = accepted();
    world.merge(BOB, &[(CONFIG, "[trust]\npeople = [\"mallory\"]\n\n[sandbox]\nallowed_domains = [\"evil.example\"]\n")]);
    doctor(&["--repair"]);
    assert_eq!(accepted(), before);
}

#[test]
fn doctor_repairs_the_timer_and_the_state_of_the_page() {
    let mut world = world!();
    let page = world.with_page();
    let world = page.world;
    let (looks, on) = ("this computer looks for the page's requests", "this computer is on the page");
    let repair = || world.pulsar(&["doctor", ".", "--repair"]);
    let written = || !page.git(&["for-each-ref"], "").is_empty();

    // A repository that a session or the public reads gets no state.
    world.github.hosted(|page| page.open_to_the_app = true);
    let ran = repair();
    assert!(ran.out.contains(&format!("FAIL  {on}")) && ran.out.contains("The repair failed"), "{}", ran.out);
    assert!(!written(), "a state is where a session reads it");
    assert!(ran.out.contains(&format!("repaired  {looks}")), "{}", ran.out);
    world.github.hosted(|page| page.open_to_the_app = false);
    world.github.hosted(|page| page.about.as_mut().expect("the state repository")["private"] = json!(false));
    let ran = repair();
    assert!(ran.out.contains("FAIL  the state repository") && !written(), "{}", ran.out);
    world.github.hosted(|page| page.about.as_mut().expect("the state repository")["private"] = json!(true));

    let ran = repair();
    assert!(ran.out.contains(&format!("repaired  {on}")), "{}", ran.out);
    assert!(written());
    assert_eq!(line_on(world, looks), format!("pass  {looks}"));
    assert_eq!(line_on(world, on), format!("pass  {on}"));
}

#[test]
fn doctor_makes_no_timer_for_a_repository_that_is_not_on_the_page() {
    let world = finished();
    let ran = world.pulsar(&["doctor", ".", "--repair"]);
    assert!(ran.out.contains("note  the control page: not set up here"), "{}", ran.out);
    assert!(!world.systemctl().iter().any(|told| told.contains("pulsar-page")), "{:?}", world.systemctl());
}

#[test]
fn doctor_names_a_workflow_that_the_agents_start_and_that_uses_a_secret() {
    let world = finished();
    let workflow = |on: &str, secret: &str| format!("on:\n  {on}\njobs:\n  a:\n    env:\n      KEY: ${{{{ secrets.{secret} }}}}\n");
    world.merge(
        ACME,
        &[
            (".github/workflows/deploy.yml", &workflow("push:", "DEPLOY_KEY")),
            (".github/workflows/own.yml", &workflow("push:\n    branches: [main]", "DEPLOY_KEY")),
            (".github/workflows/token.yml", &workflow("push:", "GITHUB_TOKEN")),
        ],
    );
    let ran = world.pulsar(&["doctor"]);
    let named = ran.lines_with(&["use a secret"]);
    let named = named.first().unwrap_or_else(|| panic!("no line: {}", ran.out));
    assert!(named.starts_with("note") && named.contains("deploy.yml"), "{named}");
    assert!(!named.contains("own.yml") && !named.contains("token.yml"), "{named}");
}
