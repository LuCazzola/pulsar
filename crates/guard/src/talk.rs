//! The guard of a talk with the person: its session reads and searches the files of its own folder, and does nothing else.
use std::path::Path;

use crate::call::{Act, Asked, Call, Files};
use crate::paths::{Places, Real};
use crate::{Result, refuse};

/// Whether this call may run.
pub fn check(asked: &Asked, work: &Path, places: &Places) -> Result {
    match &asked.call {
        Call::Files(files) if matches!(files.act, Act::Read | Act::Search) => check_files(files, asked.folder(work), work, places),
        _ => refuse("this session only reads files"),
    }
}

fn check_files(files: &Files, folder: &Path, work: &Path, places: &Places) -> Result {
    let own = Real::of(work)?;
    // A search by name starts where its pattern begins, and `{a,/b}` holds two of them.
    let leaves = files.pattern.contains("..") || files.pattern.split(['{', ',']).any(|start| start.starts_with(['/', '~']));
    // A search with no path looks in the folder of the call.
    let asked: Vec<&str> = if files.paths.is_empty() { vec!["."] } else { files.paths.iter().map(String::as_str).collect() };
    for path in asked {
        if leaves || !Real::of(&places.from(folder, path)?)?.is_in(&own) {
            return refuse("stay in your own folder: this session reads nothing else");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn a_talk_reads_and_searches_its_own_folder_alone() {
        let made = tempfile::tempdir().expect("a folder");
        let top = made.path().canonicalize().expect("its real path");
        let work = top.join("work");
        fs::create_dir_all(work.join("src")).expect("folders");
        fs::write(top.join("record.json"), "{}").expect("a file");
        symlink(&top, work.join("out")).expect("a link");
        let places = Places { home: top.clone(), state: top.clone(), temporary: top.join("tmp") };
        let passes = |tool: &str, input: Value, cwd: &Path| {
            let text = json!({"tool_name": tool, "tool_input": input, "cwd": cwd}).to_string();
            check(&crate::claude_code::read(&text).expect("a call"), &work, &places).is_ok()
        };
        let inside = work.join("src/new.rs");
        for (tool, input) in [
            ("Read", json!({"file_path": inside})),
            ("Read", json!({"file_path": "src/../README.md"})),
            ("Grep", json!({"pattern": "/etc/.."})),
            ("Glob", json!({"pattern": "**/*.{rs,py}"})),
            ("Glob", json!({"pattern": "src/{a,b}/*", "path": work})),
        ] {
            assert!(passes(tool, input.clone(), &work), "{tool} {input}");
        }
        for (tool, input) in [
            ("Read", json!({"file_path": "../record.json"})),
            ("Read", json!({"file_path": "out/record.json"})),
            ("Read", json!({"file_path": "~/record.json"})),
            ("Read", json!({"file_path": "~root/x"})),
            ("Read", json!({"file_path": top.join("workshop")})),
            ("Grep", json!({"pattern": "x", "path": "/"})),
            ("Grep", json!({"pattern": "x", "path": "out"})),
            ("Glob", json!({"pattern": "../*"})),
            ("Glob", json!({"pattern": "/etc/*"})),
            ("Glob", json!({"pattern": "~/*"})),
            ("Glob", json!({"pattern": "{src,/etc}/*"})),
            ("Glob", json!({"pattern": "*", "path": ".."})),
            ("Write", json!({"file_path": inside, "content": "x"})),
            ("Edit", json!({"file_path": inside})),
            ("Bash", json!({"command": "ls"})),
            ("Agent", json!({"prompt": "x"})),
            ("Skill", json!({"skill": "x"})),
            ("ToolSearch", json!({})),
            ("WebFetch", json!({"url": "https://example.com"})),
            ("mcp__mail__send", json!({})),
        ] {
            assert!(!passes(tool, input.clone(), &work), "{tool} {input}");
        }
        assert!(!passes("Grep", json!({"pattern": "x"}), &top), "a search in the folder above");
    }
}
