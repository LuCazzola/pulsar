//! What a Python test of teams expects, and no case from outside can reach (#226).
#[path = "shared/mod.rs"]
mod shared;

use base::local;

/// Its folder would be the agents, the constellations or the methods of all projects.
#[test]
fn a_repository_with_the_name_of_a_shared_folder_gets_another_one() {
    let folder = tempfile::tempdir().expect("a folder");
    let at = folder.path();
    let computer = shared::computer(at, at);
    for name in ["agents", "constellations", "methods"] {
        let own = local::own_folder(&computer, name);
        assert!(!own.starts_with(computer.config.join(name)), "{}", own.display());
    }
}
