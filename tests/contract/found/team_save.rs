//! `pulsar team save` writes no file that `pulsar team take` would refuse (#26).

use contract::world;

/// An agent needs no `effort` to run here, and a colleague's program asks for one.
#[test]
fn a_team_that_nobody_can_take_is_not_saved() {
    let world = world!().with_reporter();
    world.sync();
    world.write("team.json", "an earlier file");
    let file = world.path("team.json").display().to_string();
    let saved = world.pulsar(&["team", "save", &file]);
    let written = std::fs::read_to_string(&file).expect("the file") != "an earlier file";
    assert!(saved.code.is_some_and(|code| code != 0) && !written, "{saved:?}");
    assert!(saved.err.contains("reporter") && saved.err.contains("`effort`") && !saved.err.contains("`model`"), "{saved:?}");

    // With what was missing, the file is one that can be taken.
    assert_eq!(world.pulsar(&["set", "reporter.effort", "high"]).code, Some(0));
    assert_eq!(world.pulsar(&["team", "save", &file]).code, Some(0));
    let take = world.at_terminal(&["team", "take", &file], "y\n");
    assert_eq!(take.code, Some(0), "{take:?}");
}
