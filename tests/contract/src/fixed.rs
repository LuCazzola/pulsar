//! Fixed answers: what a case expects, in a file under `fixed/`.
use std::path::Path;

use regex::Regex;

use crate::World;

/// The text of the fixed answer `name`.
pub fn answer(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixed").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// `said` is the fixed answer `name`, when what differs from one case or release to the next is taken out: the folder
/// of the case, long hexadecimal numbers and the version of the program.
pub fn fixed(world: &World, name: &str, said: &str) {
    let said = said.replace(&world.path("").display().to_string().trim_end_matches('/').to_string(), "<case>");
    let numbers = Regex::new(r"\b[0-9a-f]{40}\b|\b[0-9a-f]{64}\b|\bplan [0-9a-f]{10}\b").expect("a pattern");
    let version = Regex::new(r"(the runner |this pulsar is )\d+\.\d+\.\d+(-[a-z0-9]+)?").expect("a pattern");
    let said = version.replace_all(&numbers.replace_all(&said, "OWN"), "${1}<version>").into_owned();
    if std::env::var_os("RECORD").is_some() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixed").join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("fixed/");
        std::fs::write(path, &said).expect("the answer");
        return;
    }
    assert_eq!(said, answer(name), "not the answer of fixed/{name}");
}
