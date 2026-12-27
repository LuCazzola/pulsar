//! The letter of a copy, between the end of its run and the end of its process.
#[path = "shared/mod.rs"]
mod shared;

use base::{copies, routines};
use serde_json::json;
use shared::{computer, write};

/// A run gives its lock back before it takes its copy away. A copy that a person started has the words of `--another`,
/// not those of its own name, and it is this process that stands for it here.
#[test]
fn a_copy_keeps_its_letter_as_long_as_its_process_lives() {
    let folder = tempfile::tempdir().expect("a folder");
    let at = folder.path();
    let computer = computer(at, at);
    for routine in [
        json!({"id": "demo-squad", "repo": "demo", "url": "git@github.com:acme/demo.git", "constellation": "squad", "agents": ["builder"]}),
        json!({"id": "demo-builder", "repo": "demo", "url": "git@github.com:acme/demo.git", "agent": "builder"}),
    ] {
        let id = routine["id"].as_str().expect("an id");
        write(&routines::path_of(&computer, id), routine.to_string());
    }
    let original = routines::load(&computer, "demo-squad").expect("the constellation");

    let ending = copies::begin(&computer, &original).expect("copy b");
    assert_eq!(ending.routine.id(), "demo-squad-b");
    drop(ending.lock);
    let next = copies::begin(&computer, &original).expect("one more");
    assert_eq!(next.routine.id(), "demo-squad-c", "b still has a process");

    copies::end(&computer, &ending.routine).expect("b ends");
    assert_eq!(copies::running(&computer, &original), ["demo-squad", "demo-squad-c"]);
    assert!(routines::load(&computer, "demo-squad-c").is_ok(), "c keeps its routines");
}
