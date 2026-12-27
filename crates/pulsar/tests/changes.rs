//! The entries of the changelog that wait in `changes/`, and the command that `--example changes` runs.
#[path = "changes/entries.rs"]
mod entries;

use std::fs;
use std::path::Path;

fn planted(changelog: &str, waiting: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a folder");
    fs::write(root.path().join("CHANGELOG.md"), changelog).expect("the changelog");
    fs::create_dir(root.path().join("changes")).expect("the folder");
    for (name, text) in waiting {
        fs::write(root.path().join("changes").join(name), text).expect("an entry");
    }
    root
}

fn changelog(root: &Path) -> String {
    fs::read_to_string(root.join("CHANGELOG.md")).expect("the changelog")
}

const RELEASED: &str = "## 0.1.0 (2026-12-21)\n\n**Changed**\n\n- Old.\n";

#[test]
fn each_waiting_entry_has_a_known_heading_and_a_text() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    entries::waiting(&root).unwrap_or_else(|fault| panic!("{fault}"));
}

#[test]
fn the_entries_go_under_their_headings_once() {
    let before = format!("# Changelog\n\n## Not released yet\n\n**New**\n\n- Here.\n\n**Changed**\n\n- There.\n\n{RELEASED}");
    let root = planted(
        &before,
        &[
            ("9.md", "Changed\n\n- Nine.\n"),
            ("10.md", "Changed\n- Ten.\n- Ten again.\n"),
            ("11.md", "New\n\n- Eleven.\n"),
            ("12.md", "Fixed\n\n- Twelve.\n"),
            ("README.md", "How to write one."),
        ],
    );
    assert_eq!(entries::put(root.path()), Ok(4));
    let after = format!(
        "# Changelog\n\n## Not released yet\n\n**New**\n\n- Eleven.\n- Here.\n\n**Changed**\n\n- Ten.\n- Ten again.\n\
         - Nine.\n- There.\n\n**Fixed**\n\n- Twelve.\n\n{RELEASED}"
    );
    assert_eq!(changelog(root.path()), after);
    let left: Vec<_> = fs::read_dir(root.path().join("changes")).expect("the folder").collect();
    assert_eq!(left.len(), 1, "only README.md stays: {left:?}");
    assert_eq!(entries::put(root.path()), Ok(0));
    assert_eq!(changelog(root.path()), after);
}

#[test]
fn after_a_release_the_entries_start_a_new_part() {
    let root = planted(&format!("# Changelog\n\n{RELEASED}"), &[("2.md", "Changed\n\n- Two.\n"), ("3.md", "New\n\n- Three.\n")]);
    assert_eq!(entries::put(root.path()), Ok(2));
    let after = format!("# Changelog\n\n## Not released yet\n\n**New**\n\n- Three.\n\n**Changed**\n\n- Two.\n\n{RELEASED}");
    assert_eq!(changelog(root.path()), after);
}

#[test]
fn a_wrong_entry_is_named_and_nothing_moves() {
    for (text, why) in
        [("Improved\n\n- A.\n", "heading"), ("", "heading"), ("Changed\n\n", "no text"), ("Changed\n\nA line with no dash.\n", "no text")]
    {
        let root = planted(RELEASED, &[("1.md", "New\n\n- One.\n"), ("7.md", text)]);
        let fault = entries::put(root.path()).expect_err(text);
        for word in ["changes/7.md", why, "New, Changed, Fixed, Removed"] {
            assert!(fault.contains(word), "{text:?}: {fault}");
        }
        assert_eq!(changelog(root.path()), RELEASED);
        assert!(root.path().join("changes/1.md").exists());
    }
    let root = planted(RELEASED, &[("7.txt", "New\n\n- One.\n")]);
    assert!(entries::put(root.path()).expect_err("no .md").contains("changes/7.txt"));
}
