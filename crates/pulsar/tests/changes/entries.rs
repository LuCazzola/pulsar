//! The entries of the changelog that wait in `changes/`, one file `<issue>.md` each, so that two changes never write on
//! the same line. An entry is a heading of `HEADINGS`, then lines that start with `- `.
use std::fs;
use std::path::{Path, PathBuf};

const HEADINGS: [&str; 4] = ["New", "Changed", "Fixed", "Removed"];
const UNRELEASED: &str = "## Not released yet\n";

pub(super) struct Entry {
    file: PathBuf,
    heading: &'static str,
    lines: String,
}

/// The waiting entries, oldest issue first, or what is wrong with the first wrong one.
pub(super) fn waiting(root: &Path) -> Result<Vec<Entry>, String> {
    let folder = root.join("changes");
    let Ok(listed) = fs::read_dir(&folder) else { return Ok(Vec::new()) };
    let mut names = Vec::new();
    for entry in listed {
        let name = entry.map_err(|fault| format!("changes/: {fault}"))?.file_name().to_string_lossy().into_owned();
        if name != "README.md" && !name.starts_with('.') {
            names.push(name);
        }
    }
    names.sort_by_key(|name| (name.split(|sign: char| !sign.is_ascii_digit()).next().and_then(|n| n.parse::<u64>().ok()), name.clone()));
    names.iter().map(|name| read(folder.join(name), name)).collect()
}

fn read(file: PathBuf, name: &str) -> Result<Entry, String> {
    let wrong = |why: &str| {
        format!(
            "changes/{name}: {why}. Write one of the headings {} on the first line, then lines that start with `- `",
            HEADINGS.join(", ")
        )
    };
    if !name.ends_with(".md") {
        return Err(wrong("its name does not end in .md"));
    }
    let text = fs::read_to_string(&file).map_err(|fault| wrong(&fault.to_string()))?;
    let (first, rest) = text.split_once('\n').unwrap_or((&text, ""));
    let heading = HEADINGS.into_iter().find(|one| *one == first.trim()).ok_or_else(|| wrong("its heading is unknown"))?;
    let lines: Vec<&str> = rest.lines().map(str::trim_end).filter(|line| !line.is_empty()).collect();
    if lines.is_empty() || !lines.iter().all(|line| line.strip_prefix("- ").is_some_and(|said| !said.trim().is_empty())) {
        return Err(wrong("it has no text"));
    }
    Ok(Entry { file, heading, lines: lines.iter().map(|line| format!("{line}\n")).collect() })
}

/// Moves each waiting entry into `CHANGELOG.md`, the newest on top of its heading. Says how many it moved.
pub(super) fn put(root: &Path) -> Result<usize, String> {
    let entries = waiting(root)?;
    if entries.is_empty() {
        return Ok(0);
    }
    let path = root.join("CHANGELOG.md");
    let mut text = fs::read_to_string(&path).map_err(|fault| format!("CHANGELOG.md: {fault}"))?;
    for entry in &entries {
        text = with(&text, entry);
    }
    fs::write(&path, text).map_err(|fault| format!("CHANGELOG.md: {fault}"))?;
    for entry in &entries {
        fs::remove_file(&entry.file).map_err(|fault| format!("{}: {fault}", entry.file.display()))?;
    }
    Ok(entries.len())
}

/// The changelog with this entry in its part "Not released yet".
fn with(text: &str, entry: &Entry) -> String {
    let mut text = text.to_string();
    if !text.contains(UNRELEASED) {
        let at = text.find("\n## ").map_or(text.len(), |found| found + 1);
        text.insert_str(at, &format!("{UNRELEASED}\n"));
    }
    let start = text.find(UNRELEASED).map_or(0, |found| found + UNRELEASED.len());
    let end = text[start..].find("\n## ").map_or(text.len(), |found| start + found + 1);
    let title = format!("**{}**\n\n", entry.heading);
    match text[start..end].find(&title) {
        Some(found) => text.insert_str(start + found + title.len(), &entry.lines),
        // "New" comes first in its part, and each other heading last.
        None => {
            let at = if entry.heading == HEADINGS[0] { start + 1 } else { end };
            text.insert_str(at.min(text.len()), &format!("{title}{}\n", entry.lines));
        }
    }
    text
}
