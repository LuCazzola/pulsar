//! What the former Python suite knew of stops that are told, two repositories, two computers, and a page at an address
//! of one's own.
use contract::github::owner;
use contract::page::{Page, STATE_REPOSITORY, noted};
use contract::world::CONFIG;
use contract::{Ran, World, json_file, world};
use serde_json::{Value, json};

fn said(ran: &Ran) -> String {
    format!("{}{}", ran.out, ran.err)
}

fn publishes(page: &Page) {
    let ran = page.publish();
    assert_eq!(ran.code, Some(0), "{ran:?}");
}

fn last(world: &World, id: &str) -> Value {
    world.runs(id).pop().unwrap_or_else(|| panic!("{id} has no record"))
}

// --- runs ---------------------------------------------------------------------

#[test]
fn a_run_whose_sync_fails_is_shown_on_the_page_as_one_that_did_not_start() {
    let mut world = world!();
    let page = world.with_page();
    page.look();
    let world = page.world;
    std::fs::rename(world.path("demo.git"), world.path("away.git")).expect("the repository");
    let ran = page.pulsar(&["run", "demo-nightly"]);
    assert_ne!(ran.code, Some(0), "{ran:?}");
    publishes(&page);
    assert!(page.troubles().iter().any(|text| text.starts_with("Nightly did not start: ")), "{:?}", page.troubles());
}

#[test]
fn a_restless_run_records_a_row_of_failed_syncs_once() {
    let mut world = world!();
    world.set("PULSAR_BACKOFF", "1");
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    let takes = format!("mv '{}' '{}'", world.path("demo.git").display(), world.path("away.git").display());
    world.plays("zoe", json!([{"calls": [{"tool": "Bash", "input": {"command": takes}}], "report": "Did it."}]));
    let run = world.start(&["restless", "squad", "--repo", "demo", "--hours", "1"]);
    world.wait_for("the first session", || world.sessions().len() == 1);
    // Long enough for several passes, one second apart.
    std::thread::sleep(std::time::Duration::from_secs(6));
    assert_eq!(world.pulsar(&["stop", "squad", "--repo", "demo"]).code, Some(0));
    let ran = run.end();
    assert!(said(&ran).matches("sync failed").count() >= 2, "it did not go on: {ran:?}");
    let records = world.runs("demo-squad");
    let failed = records.iter().filter(|record| record["outcome"] == "preflight-failed").count();
    assert_eq!(failed, 1, "{records:#?}");
}

#[test]
fn a_run_stops_in_the_middle_when_github_does_not_say_who_changed_the_branch() {
    let world = world!(CONFIG);
    world.agent("zoe", "code");
    world.agent("max", "code");
    world.constellation("squad", "agents = [\"zoe\", \"max\"]\n");
    world.sync();
    let wait = format!("until [ -e '{}' ]; do sleep 0.05; done", world.path("go").display());
    world.plays("zoe", json!([{"calls": [{"tool": "Bash", "input": {"command": wait}}], "report": "Did it."}]));
    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the first session", || world.sessions().len() == 1);
    // GitHub goes silent, after three looks that had no answer already.
    let note = world.path("state/watch/demo.json");
    let mut known = json_file(&note);
    known["blind"] = json!(3);
    world.write("state/watch/demo.json", &known.to_string());
    world.github.answer("GET /repos/acme/demo/activity", 502, json!({"message": "Bad gateway"}));
    world.write("go", "");
    let ran = run.end();
    assert_eq!(world.worked(), ["zoe"], "{ran:?}");
    assert_ne!(ran.code, Some(0), "{ran:?}");
    let record = last(&world, "demo-squad");
    assert!(record["summary"].as_str().is_some_and(|text| text.contains("watch: GitHub did not say")), "{record}");
}

#[test]
fn a_clone_of_another_repository_is_never_used() {
    let world = world!();
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    let mut routine = json_file(&world.path("state/routines/demo-squad.json"));
    routine["url"] = json!("https://github.com/else/demo.git");
    world.write("state/routines/demo-squad.json", &routine.to_string());
    let ran = world.pulsar(&["run", "demo-squad"]);
    assert!(ran.code != Some(0) && world.sessions().is_empty(), "{ran:?}");
    assert!(said(&ran).contains("nothing was read or changed"), "{ran:?}");
}

#[test]
fn an_answer_whose_planner_did_not_start_is_told_and_kept() {
    let mut world = world!();
    world.with_work();
    let page = world.with_page();
    let world = page.world;
    page.look();
    let head = page.question("issue-5").expect("the question")["head"].clone();
    let stand_in = std::fs::read_link(world.path("bin/systemd-run")).expect("the stand-in");
    std::fs::remove_file(world.path("bin/systemd-run")).expect("the stand-in");
    world.program("systemd-run", "echo 'no user bus' >&2; exit 1");
    page.asks("answer", json!({"ask": "issue-5", "value": "Yes, add it.", "head": head}));
    page.look();
    publishes(&page);
    let told = page.troubles();
    assert!(told.iter().any(|text| text.contains("the planner did not start")), "{told:?}");
    std::fs::remove_file(world.path("bin/systemd-run")).expect("the broken one");
    std::os::unix::fs::symlink(stand_in, world.path("bin/systemd-run")).expect("the stand-in");
    let starts = || world.systemctl().iter().filter(|told| told.contains("run demo-planner")).count();
    page.look();
    page.look();
    publishes(&page);
    assert_eq!((starts(), page.troubles()), (1, Vec::<String>::new()));
}

// --- two repositories ---------------------------------------------------------

/// `acme/other` on the page too. It is a copy of `acme/demo`.
fn two_repositories(page: &Page) -> String {
    let world = page.world;
    let bare = world.path("other.git").display().to_string();
    world.git(&["clone", "-q", "--bare", &world.path("demo.git").display().to_string(), &bare], "");
    let known = std::fs::read_to_string(world.path("home/.gitconfig")).expect("git's configuration");
    world.write("home/.gitconfig", &format!("{known}[url \"{bare}\"]\n\tinsteadOf = https://github.com/acme/other.git\n"));
    for name in ["planner", "builder"] {
        let mut routine = json_file(&page.home(&format!("routines/demo-{name}.json")));
        (routine["id"], routine["repo"]) = (json!(format!("other-{name}")), json!("other"));
        routine["url"] = json!("https://github.com/acme/other.git");
        world.write(&format!("state/routines/other-{name}.json"), &routine.to_string());
    }
    for kind in ["env", "pem"] {
        let text = std::fs::read_to_string(world.path(&format!("config/demo.app.{kind}"))).expect("the app");
        world.write(&format!("config/other.app.{kind}"), &text);
    }
    world.write("state/setup/other.json", r#"{"ready": "2026-12-24"}"#);
    let answer = |path: &str, body: Value| world.github.answer(&format!("GET /repos/acme/other{path}"), 200, body);
    answer("", json!({"id": 11, "name": "other", "full_name": "acme/other", "private": false, "owner": owner(), "default_branch": "main"}));
    answer("/installation", json!({"id": 7, "app_slug": "pulsar-acme-demo", "repository_selection": "selected"}));
    for list in ["/activity", "/issues", "/pulls", "/milestones", "/labels"] {
        answer(list, json!([]));
    }
    world.write("config/page.json", &json!({"state_repo": STATE_REPOSITORY, "repos": ["demo", "other"]}).to_string());
    page.place.replace("/demo", "/other")
}

fn state_at(page: &Page, place: &str) -> Value {
    serde_json::from_str(&page.git(&["show", &format!("main:{place}/state.json")], "")).expect("its state")
}

#[test]
fn a_request_for_one_repository_reaches_that_one_alone() {
    let mut world = world!();
    let page = world.with_page();
    let other = two_repositories(&page);
    page.look();
    let pause = page.request("pause", json!({}));
    let id = pause["id"].as_str().expect("its id");
    page.push(&owner(), &[(format!("{other}/requests/{id}.json"), pause.to_string())]);
    page.look();
    let (theirs, ours) = (state_at(&page, &other), page.state());
    assert_eq!((&theirs["paused"], &ours["paused"]), (&json!(true), &json!(false)), "{:#}", theirs["troubles"]);
    assert_eq!(theirs["results"].as_array().map(Vec::len), Some(1), "{theirs:#}");
    assert_eq!(ours["results"], json!([]));
}

#[test]
fn taking_one_repository_off_leaves_the_other_and_a_missing_part_is_told() {
    let mut world = world!();
    let page = world.with_page();
    let other = two_repositories(&page);
    page.look();
    let mut routine = json_file(&page.home("routines/demo-nightly.json"));
    (routine["id"], routine["repo"]) = (json!("other-nightly"), json!("other"));
    routine["url"] = json!("https://github.com/acme/other.git");
    routine["agents"] = json!(["nobody"]);
    page.world.write("state/routines/other-nightly.json", &routine.to_string());
    page.look();
    let told = state_at(&page, &other)["troubles"].to_string();
    assert!(told.contains("A part of this page is missing: no routine named"), "{told}");
    std::fs::remove_file(page.home("routines/other-nightly.json")).expect("it is there");
    let ran = page.pulsar(&["page", "--repo", "demo", "--off"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(noted(&page.world.path("config/page.json"))["repos"], json!(["other"]));
    let files = page.files();
    assert!(!files.iter().any(|path| path.starts_with(&format!("{}/", page.place))), "{files:?}");
    assert!(files.contains(&format!("{other}/state.json")), "{files:?}");
}

// --- two computers ------------------------------------------------------------

#[test]
fn a_computer_that_writes_at_the_same_moment_as_another_keeps_both() {
    let mut world = world!();
    let one = world.with_page();
    let two = one.other_computer();
    one.look();
    two.look();
    // While the second one pushes, the first one's state changes under it, once.
    let hook = format!(
        "#!/bin/sh\n[ -e '{done}' ] && exit 0\n: > '{done}'\nunset GIT_QUARANTINE_PATH GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES\n\
         blob=$(echo '{{\"late\": true}}' | git hash-object -w --stdin)\nexport GIT_INDEX_FILE='{index}'\ngit read-tree main\n\
         git update-index --add --cacheinfo 100644,$blob,{place}/media/late\n\
         git update-ref refs/heads/main $(echo late | git -c user.name=a -c user.email=a@b commit-tree $(git write-tree))\n",
        done = one.world.path("raced").display(),
        index = one.world.path("race.index").display(),
        place = one.place,
    );
    one.world.write("state.git/hooks/pre-receive", &hook);
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(one.world.path("state.git/hooks/pre-receive"), mode).expect("a hook");
    one.world.write("state-two/paused/demo", "");
    let ran = two.publish();
    assert!(one.world.path("raced").exists(), "the hook did not run: {ran:?}");
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let files = one.files();
    for path in [format!("{}/media/late", one.place), format!("{}/state.json", one.place), format!("{}/state.json", two.place)] {
        assert!(files.contains(&path), "{path} is gone: {files:?}");
    }
    assert_eq!(two.state()["paused"], true);
}

#[test]
fn the_name_of_a_computer_is_its_own_and_stays() {
    let mut world = world!();
    let one = world.with_page();
    let two = one.other_computer();
    one.look();
    two.look();
    let name = || two.state()["computers"][0]["name"].clone();
    for wrong in ["Vega", "bad\nname"] {
        let ran = two.pulsar(&["page", "--name", wrong]);
        assert!(ran.code != Some(0) && said(&ran).contains("the name of this computer"), "{wrong:?}: {ran:?}");
    }
    let ran = two.pulsar(&["page", "--name", "The big one"]);
    assert_eq!((ran.code, name()), (Some(0), json!("The big one")), "{ran:?}");
    let ran = two.pulsar(&["page"]);
    assert_eq!((ran.code, name()), (Some(0), json!("The big one")), "{ran:?}");
}

#[test]
fn a_paid_report_beside_the_page_is_told_once() {
    let mut world = world!();
    let page = world.with_page();
    page.world.agent("reporter", "plan");
    page.world.constellation("morning-report", "agents = [\"reporter\"]\nschedule = \"*-*-* 07:00:00\"\n");
    let synced = page.pulsar(&["sync"]);
    assert_eq!(synced.code, Some(0), "{synced:?}");
    let told = |ran: Ran| {
        assert_eq!(ran.code, Some(0), "{ran:?}");
        said(&ran)
    };
    let first = told(page.pulsar(&["page"]));
    assert!(first.contains("pulsar set morning-report.enabled off") && first.contains("Nothing was switched off"), "{first}");
    let second = told(page.pulsar(&["page"]));
    assert!(!second.contains("morning-report"), "{second}");
}

// --- an address of one's own --------------------------------------------------

const SITE: &str = "acme-page/acme-page.github.io";

/// The page with an organization `acme-page`, whose site is a repository on this computer.
fn organization(world: &mut World) -> (Page<'_>, String) {
    // Nobody looks at the real address of the page.
    world.set("https_proxy", "http://127.0.0.1:1");
    world.set("no_proxy", "127.0.0.1,localhost");
    let bare = world.path("site.git").display().to_string();
    let page = world.with_page();
    let world = page.world;
    world.git(&["init", "-q", "--bare", "-b", "main", &bare], "");
    let known = std::fs::read_to_string(world.path("home/.gitconfig")).expect("git's configuration");
    world.write("home/.gitconfig", &format!("{known}[url \"{bare}\"]\n\tinsteadOf = https://github.com/{SITE}.git\n"));
    let answer = |call: &str, body: Value| world.github.answer(call, 200, body);
    answer("GET /users/acme-page", json!({"login": "acme-page", "type": "Organization"}));
    answer("GET /user/memberships/orgs/acme-page", json!({"role": "admin", "state": "active"}));
    answer("GET /orgs/acme-page/repos", json!([]));
    answer(&format!("GET /repos/{SITE}"), json!({"full_name": SITE, "private": false}));
    answer(&format!("GET /repos/{SITE}/pages"), json!({}));
    (page, bare)
}

fn takes_the_site(page: &Page) {
    let ran = page.pulsar(&["page", "--site", "acme-page"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
}

/// The next look looks at the site again.
fn look_again_at_the_site(world: &World, files: Option<&str>) {
    let mut setup = noted(&world.path("config/page.json"));
    setup.as_object_mut().expect("the setup").remove("site_looked");
    if let Some(files) = files {
        setup["site_files"] = json!(files);
    }
    world.write("config/page.json", &setup.to_string());
}

/// The repository of the site holds this one file.
fn site_holds(world: &World, bare: &str, name: &str) -> String {
    let stream = format!(
        "commit refs/heads/main\ncommitter acme <acme@example.com> 1782000100 +0000\ndata 3\nold\ndeleteall\nM 100644 inline {name}\ndata 16\n{{\"files\": \"old\"}}\n\n"
    );
    world.git(&["-C", bare, "fast-import", "--quiet", "--force"], &stream);
    world.git(&["-C", bare, "rev-parse", "main"], "")
}

#[test]
fn an_organization_that_the_login_does_not_own_gets_no_page() {
    let mut world = world!();
    let (page, _) = organization(&mut world);
    page.world.github.answer("GET /user/memberships/orgs/acme-page", 200, json!({"role": "member", "state": "active"}));
    let ran = page.pulsar(&["page", "--site", "acme-page"]);
    assert!(ran.code != Some(0) && said(&ran).contains("does not own"), "{ran:?}");
    assert_eq!(noted(&page.world.path("config/page.json"))["site"], Value::Null);
}

#[test]
fn a_site_that_holds_something_else_is_not_overwritten() {
    let mut world = world!();
    let (page, bare) = organization(&mut world);
    let theirs = site_holds(page.world, &bare, "index.html");
    let ran = page.pulsar(&["page", "--site", "acme-page"]);
    assert!(ran.code != Some(0) && said(&ran).contains("something else"), "{ran:?}");
    assert_eq!(page.world.git(&["-C", &bare, "rev-parse", "main"], ""), theirs);
}

#[test]
fn a_program_that_is_run_by_hand_publishes_nothing_alone() {
    let mut world = world!();
    let (page, bare) = organization(&mut world);
    takes_the_site(&page);
    let installed = page.pulsar(&["install"]);
    assert_eq!(installed.code, Some(0), "{installed:?}");
    let old = site_holds(page.world, &bare, "pulsar-page.json");
    look_again_at_the_site(page.world, Some("old"));
    page.look();
    assert_eq!(page.world.git(&["-C", &bare, "rev-parse", "main"], ""), old);
    assert_eq!(noted(&page.world.path("config/page.json"))["site_files"], "old");
}

#[test]
fn a_site_that_comes_beside_the_page_is_told_on_the_page() {
    let mut world = world!();
    let (page, _) = organization(&mut world);
    takes_the_site(&page);
    page.world.github.answer("GET /orgs/acme-page/repos", 200, json!([{"name": "blog", "full_name": "acme-page/blog", "has_pages": true}]));
    look_again_at_the_site(page.world, None);
    page.look();
    publishes(&page);
    assert!(page.troubles().iter().any(|text| text.contains("another site already (acme-page/blog)")), "{:?}", page.troubles());
}
