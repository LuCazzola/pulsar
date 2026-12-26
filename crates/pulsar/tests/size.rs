//! The size of the program: the count that `--example count` prints, and the check that stops new unused code.
#[path = "size/source.rs"]
mod source;
#[path = "size/unused.rs"]
mod unused;

use source::Count;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn crates() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the folder of all crates")
}

/// A folder of crates with these files.
fn planted(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a folder");
    for (name, text) in files {
        let path = root.path().join(name);
        fs::create_dir_all(path.parent().expect("a folder of the file")).expect("its folder");
        fs::write(path, text).expect("the file");
    }
    root
}

#[test]
fn a_line_is_code_a_test_or_a_comment() {
    let text = r##"//! What this is.
use std::fs; // a comment after code leaves it code

/* A block,
   /* with one inside */

   and an empty line in it. */
fn address() -> (&'static str, char, &'static str) {
    ("http://x /* no comment", '"', r#"a " quote
// still in the string"#)
}

#[cfg(test)]
mod tests {
    // Why.

    #[test]
    fn it_is() {}
}
#[cfg(not(test))]
fn only_outside() {}
"##;
    let mut small = source::parse("small.rs".into(), text);
    source::mark_test_items(&mut small);
    let count = small.count();
    assert_eq!(count, Count { code: 7, tests: 5, comments: 5 });
}

#[test]
fn a_file_of_a_test_module_is_test_code() {
    let root = planted(&[
        ("a/Cargo.toml", ""),
        ("a/src/lib.rs", "#[cfg(test)]\nmod like;\nmod real;\n"),
        ("a/src/like.rs", "include!(\"world.rs\");\n"),
        ("a/src/world.rs", "fn world() {}\n"),
        ("a/src/real.rs", "fn real() {}\n"),
        ("a/tests/outside.rs", "fn outside() {}\n"),
    ]);
    let mut total = Count::default();
    source::crates(root.path())[0].sources.iter().for_each(|source| total.add(source.count()));
    assert_eq!(total, Count { code: 2, tests: 5, comments: 0 });
}

#[test]
fn an_unused_item_and_an_unused_dependency_are_found() {
    let root = planted(&[
        (
            "a/Cargo.toml",
            "[dependencies]\nregex = \"1\"\nring = \"1\"\n[dev-dependencies]\ntempfile = \"3\"\n[dependencies.toml]\nversion = \"1\"\n",
        ),
        (
            "a/src/lib.rs",
            concat!(
                "pub use inner::{planted, Planted};\n",
                "pub const LIMIT: u8 = 1;\npub const SHOWN: u8 = 2;\npub struct Planted { planted: u8 }\n",
                "impl Planted { pub fn called(&self) -> u8 { self.planted } }\n",
                "pub const fn planted() {}\n",
                "#[serde(default = \"by_name\")]\npub fn by_name() { regex::escape(\"planted {SHOWN}\"); value.called(); }\n",
                "#[cfg(test)]\npub fn of_a_test() {}\n",
            ),
        ),
    ]);
    let found = unused::find(root.path());
    let expected = ["dependency a ring", "dependency a tempfile", "dependency a toml", "item a LIMIT", "item a Planted", "item a planted"];
    assert_eq!(found, expected.map(str::to_owned).into());
}

#[test]
fn a_used_item_is_not_accused() {
    let root = planted(&[
        ("a/Cargo.toml", ""),
        (
            "a/src/lib.rs",
            concat!(
                "pub const FIRST: usize = 1;\npub const LAST: usize = 2;\npub const BASE: Set = Set;\n",
                "pub const WIDE: usize = 3;\npub const LATE: usize = 4;\npub trait Marker {}\npub trait Shown {}\n",
                "fn ranges(all: &[u8]) { for _ in 0..FIRST {} let _ = &all[..LAST]; let _ = Set { ..BASE }; }\n",
                "fn format() { print!(\"{:>WIDE$}\", 1); }\n",
                "fn captured<'a>(x: &'a u8) -> impl Sized + use<'a> { let _ = LATE; x }\n",
                "fn takes(_: impl Marker) {}\nfn gives() -> impl Shown {}\n",
            ),
        ),
    ]);
    assert_eq!(unused::find(root.path()), BTreeSet::new());
}

/// `size/known.txt` holds what was there when the check came, each line with its number in the list of issue 248. A line
/// goes away with its entry, and no line is added: remove what the check finds.
#[test]
fn nothing_new_is_unused() {
    let known: BTreeSet<String> = include_str!("size/known.txt")
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.split_once(' ').expect("a number, then the finding").1.to_owned())
        .collect();
    let found = unused::find(crates());
    let new: Vec<_> = found.difference(&known).collect();
    assert!(new.is_empty(), "nothing uses these. Remove each, with its `pub`, or use it: {new:#?}");
    let gone: Vec<_> = known.difference(&found).collect();
    assert!(gone.is_empty(), "these are used or gone now. Delete their lines from tests/size/known.txt: {gone:#?}");
}
