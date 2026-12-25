//! Known difference: the Python program reads the newest 100 changes of the default branch and none before them (#110).
//!
//! GitHub pages that record by a cursor and takes no notice of `page`, so Python gets the same page again. The case fails on the
//! day when Python follows the cursor too. Then it moves to `tests/stops.rs`.
use contract::github::REPOSITORY;
use contract::world::{ACME, BOB, CONFIG, Person};
use contract::{Ran, program, world};
use serde_json::{Value, json};

/// What `sync` says after `who` changed the settings, and `others` made 100 changes after that.
fn synced_behind(who: Person, others: Person) -> Ran {
    let world = world!().with_reporter();
    world.sync();
    let accepted = world.main();
    let settings = CONFIG.replace("allowed_domains = [", "allowed_domains = [\"example.org\", ");
    let changed = world.merge(who, &[(".skills/pulsar/config.toml", &settings)]);
    let later = world.merge(others, &[("later.txt", "x")]);
    let newest = world.merge(others, &[("later.txt", "y")]);
    let entry = |id: usize, who: Person, before: &str, after: &str| {
        let actor = json!({"login": who.0, "id": who.1, "type": "User"});
        json!({"id": id, "activity_type": "push", "actor": actor, "before": before, "after": after})
    };
    // The others push two commits, take both back, and so on. The last push leaves both there. With one commit, 100 changes would
    // end where they began: Python, which gets the same page again, would then read it ten times and take a minute.
    let turn = [&changed, &later, &newest];
    let mut record = vec![entry(1, who, &accepted, &changed)];
    for at in 0..101 {
        record.insert(0, entry(at + 2, others, turn[at % 3], turn[(at + 1) % 3]));
    }
    world.github.answer(&format!("GET /repos/{REPOSITORY}/activity"), 200, Value::Array(record));
    world.pulsar(&["sync"])
}

#[test]
fn a_change_of_settings_behind_a_hundred_others_is_found() {
    let (mine, theirs) = (synced_behind(ACME, BOB), synced_behind(BOB, ACME));
    let refused = |ran: &Ran| ran.code == Some(1) && ran.err.contains("you did not accept that");
    assert!(refused(&theirs), "{theirs:?}");
    if program::that_does("sync") == program::python() {
        assert!(refused(&mine) && mine.err.contains("GitHub's record of `main` has a gap"), "Python does it too now: {mine:?}");
        return;
    }
    assert!(mine.code == Some(0) && mine.out.contains("took the settings that you changed"), "{mine:?}");
    assert!(theirs.err.contains("bob changed settings"), "{theirs:?}");
}
