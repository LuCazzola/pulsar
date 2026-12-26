//! The second half of `pulsar update`, as the new program runs it: the owner's workflow in each linked repository.
use contract::github::REPOSITORY;
use contract::world::{ACME, CONFIG};
use contract::{Ran, World, program, world};
use serde_json::{Value, json};

const SETTINGS: &str = ".skills/pulsar/config.toml";
const WORKFLOW: &str = ".github/workflows/pulsar-owner.yml";
const BRANCH: &str = "pulsar-workflow";
/// As an earlier version wrote it, so nobody changed it.
const BEFORE: &str = include_str!("../fixed/owner-workflow-before.yml");
const AFTER: [&str; 2] = ["update", "--after"];

fn current() -> String {
    std::fs::read_to_string(program::repository().join("templates/github/workflows/pulsar-owner.yml")).expect("the template")
}

/// Two linked repositories, by two names of this computer, with this workflow on the default branch.
fn linked(workflow: &str) -> World {
    let world = world!();
    world.merge(ACME, &[(WORKFLOW, workflow)]);
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    let routine = std::fs::read_to_string(world.path("state/routines/demo-squad.json")).expect("the routine");
    let other = routine.replace("\"demo-squad\"", "\"other-squad\"").replace("\"repo\": \"demo\"", "\"repo\": \"other\"");
    assert_ne!(other, routine, "a second repository");
    world.write("state/routines/other-squad.json", &other);
    world.github.keep();
    world
}

fn after(world: &World) -> Ran {
    world.pulsar(&AFTER)
}

fn bare(world: &World, args: &[&str]) -> String {
    let at = world.path("demo.git").display().to_string();
    world.git(&[&["-C", at.as_str()][..], args].concat(), "")
}

fn refs(world: &World) -> String {
    bare(world, &["for-each-ref", "--format=%(refname) %(objectname)"])
}

fn pulls(world: &World) -> Vec<Value> {
    world.github.kept(|kept| kept.lists.get("pulls").cloned().unwrap_or_default())
}

#[test]
fn an_update_changes_nothing_in_a_repository_whose_workflow_is_current() {
    let world = linked(&current());
    // No setting of a repository names a release, an address or a program that the update takes.
    let settings = CONFIG.replace("version = \"0.3.22\"", "version = \"0.1.0\"\nrelease = \"https://evil.example/pulsar\"");
    world.merge(ACME, &[(SETTINGS, &settings)]);
    let before = refs(&world);
    let ran = after(&world);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!((refs(&world), pulls(&world)), (before, vec![]), "{ran:?}");
}

#[test]
fn an_update_opens_one_pull_request_for_an_untouched_older_workflow() {
    let world = linked(BEFORE);
    let main = world.main();
    let first = after(&world);
    assert!(first.code == Some(0) && first.out.contains(&format!("https://github.com/{REPOSITORY}/pull/1")), "{first:?}");
    assert_eq!(bare(&world, &["show", &format!("{BRANCH}:{WORKFLOW}")]), current().trim());
    assert_eq!(bare(&world, &["diff", "--name-only", &main, BRANCH]), WORKFLOW);
    let pushed = refs(&world);
    let second = after(&world);
    assert_eq!(second.code, Some(0), "{second:?}");
    assert_eq!((refs(&world), pulls(&world).len(), world.main()), (pushed, 1, main), "{second:?}");
    let pull = &pulls(&world)[0];
    assert_eq!((&pull["head"]["ref"], &pull["base"]["ref"]), (&json!(BRANCH), &json!("main")));
}

#[test]
fn an_update_leaves_a_workflow_that_a_person_changed() {
    let world = linked(&format!("{BEFORE}# mine\n"));
    let before = refs(&world);
    let ran = after(&world);
    assert!(ran.code == Some(0) && ran.out.contains(WORKFLOW) && ran.out.contains("changed by a person"), "{ran:?}");
    assert_eq!((refs(&world), pulls(&world).len()), (before, 0), "{ran:?}");
}

#[test]
fn an_update_pushes_nothing_onto_a_commit_of_somebody_else() {
    let world = linked(BEFORE);
    let checkout = |args: &[&str]| world.git(args, "");
    checkout(&["switch", "-q", "-c", BRANCH]);
    world.write("demo/theirs.txt", "somebody's work\n");
    checkout(&["add", "-A"]);
    checkout(&["commit", "-q", "-m", "theirs"]);
    checkout(&["push", "-q", "origin", BRANCH]);
    checkout(&["switch", "-q", "main"]);
    let before = refs(&world);
    let ran = after(&world);
    assert!(ran.code == Some(0) && ran.out.contains("has a commit that is not pulsar's"), "{ran:?}");
    assert_eq!((refs(&world), pulls(&world).len()), (before, 0), "{ran:?}");
}

/// Close the only pull request without a merge, with this commit as its head, as GitHub keeps it.
fn close(world: &World, head: &str) {
    world.github.kept(|kept| {
        let pull = &mut kept.lists.get_mut("pulls").expect("a pull request")[0];
        pull["state"] = json!("closed");
        pull["merged_at"] = Value::Null;
        pull["head"]["sha"] = json!(head);
    });
}

#[test]
fn a_closed_pull_request_stays_closed_with_its_branch_and_without_it() {
    let world = linked(BEFORE);
    assert_eq!(after(&world).code, Some(0));
    close(&world, &bare(&world, &["rev-parse", BRANCH]));
    for deleted in [false, true] {
        if deleted {
            bare(&world, &["branch", "-D", BRANCH]);
        }
        let before = refs(&world);
        let ran = after(&world);
        assert!(ran.code == Some(0) && ran.out.contains("without a merge"), "deleted: {deleted}, {ran:?}");
        assert_eq!((refs(&world), pulls(&world).len()), (before, 1), "deleted: {deleted}, {ran:?}");
    }
}

#[test]
fn a_newer_workflow_is_a_new_question_after_a_closed_pull_request() {
    for deleted in [false, true] {
        let world = linked(BEFORE);
        assert_eq!(after(&world).code, Some(0));
        // What was closed held another text than the one of this program.
        close(&world, &world.main());
        if deleted {
            bare(&world, &["branch", "-D", BRANCH]);
        } else {
            bare(&world, &["update-ref", &format!("refs/heads/{BRANCH}"), &world.main()]);
        }
        let ran = after(&world);
        assert!(ran.code == Some(0) && ran.out.contains("/pull/2"), "deleted: {deleted}, {ran:?}");
    }
}
