//! Found by the comparison with the Python tests (#228): the setup installed its program over a file that it did not make.
use std::fs;

use contract::program;

use crate::setup::finished;

/// The program that each timer starts is a plain file: somebody put another one there, or changed it. The setup leaves it, and
/// says what replaces it. A missing program and a version of an install are no reason to stop.
#[test]
fn a_file_that_no_install_made_is_not_replaced() {
    let world = finished();
    let installed = world.path("state/bin/pulsar");
    let mine = "VERSION = \"99.0.0\"\n# mine\n"; // Python reads the version in the file
    fs::remove_file(&installed).expect("the installed program");
    world.write("state/bin/pulsar", mine);
    let ran = world.pulsar(&["setup", "apply"]);
    assert_eq!(fs::read_to_string(&installed).ok().as_deref(), Some(mine), "the file was replaced: {ran:?}");
    let says = if program::is_python() { "newer than this plugin" } else { "`pulsar install` did not put it there" };
    assert_eq!((ran.code, ran.lines_with(&["you   runner: ", says]).len()), (Some(3), 1), "{ran:?}");

    // The person replaces it, and the setup goes on. A program that is not there comes back by itself.
    assert_eq!(world.pulsar(&["install"]).code, Some(0));
    assert_eq!(world.pulsar(&["setup", "apply"]).code, Some(0), "a version of an install");
    fs::remove_file(&installed).expect("the installed program");
    assert_eq!(world.pulsar(&["setup", "apply"]).code, Some(0), "no program");
    assert!(installed.canonicalize().is_ok_and(|program| program.starts_with(world.path("state/bin/versions"))));
}
