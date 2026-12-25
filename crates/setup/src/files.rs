//! Pulsar's files in the repository. What a person wrote stays.
use std::path::{Path, PathBuf};

use base::ordered::{Json, Ordered};
use base::places::real;
use base::repository::CONFIG;
use base::text::json;
use base::{Fault, Result, Table, fail, files, local, tables};
use repository::compare::section;
use repository::templates::{self, FILES, HEADING, SECTION};
use serde_json::Value;

use crate::answers::{Answers, SECTIONS};

/// A file that is not as the setup needs it, with the text that it gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub path: &'static str,
    pub text: String,
}

/// What the setup changes in a checkout. A file that is there is changed in the lines of the answers alone, and one that others
/// share only gets pulsar's part. `app` is the name of the agents' app, when it is on this computer.
pub fn changes(root: &Path, answers: &Answers, app: Option<&str>) -> Result<Vec<Change>> {
    changes_to(|name| text_in(root, name), answers, app)
}

/// The same for files that `read` gives, such as those of a commit.
pub(crate) fn changes_to(read: impl Fn(&str) -> Result<Option<String>>, answers: &Answers, app: Option<&str>) -> Result<Vec<Change>> {
    let mut out = Vec::new();
    for template in FILES {
        let there = read(template.target)?;
        let text = if template.target == CONFIG {
            configured(there.as_deref().unwrap_or(template.text), answers, app)?
        } else {
            there.clone().unwrap_or_else(|| template.text.into())
        };
        if there.as_ref() != Some(&text) {
            out.push(Change { path: template.target, text });
        }
    }
    let there = read(SECTION.target)?;
    let text = shared(there.as_deref().unwrap_or(""));
    if there.as_ref() != Some(&text) {
        out.push(Change { path: SECTION.target, text });
    }
    Ok(out)
}

/// Write them. Each place is looked at before the first one is written. The files get the rights that the umask of this
/// process gives, so the caller has the person's own one.
pub fn write(root: &Path, changes: &[Change]) -> Result<()> {
    let places: Vec<PathBuf> = changes.iter().map(|change| place_in(root, change.path)).collect::<Result<_>>()?;
    changes.iter().zip(places).try_for_each(|(change, place)| files::write_whole(&place, &change.text))
}

/// Where a file of the repository is. A link to another file of it stays a link, as `AGENTS.md` often is. One that leads out of the
/// repository is a fault, and so is one into git's own folder: git runs what lies there.
fn place_in(root: &Path, name: &str) -> Result<PathBuf> {
    let top = root.canonicalize().map_err(|error| Fault::at(root, error))?;
    let place = real(&top.join(name));
    let inside = place.strip_prefix(&top).ok().and_then(Path::to_str);
    let in_git = |path: &str| path.split('/').any(|part| part.eq_ignore_ascii_case(".git"));
    match inside {
        // A link that is still on the way is one of a circle.
        Some(path) if !in_git(path) && files::link_in(&top, path).is_none() => Ok(place),
        _ => fail(format!("{name} is a link to a place outside the repository's files. Make it a file")),
    }
}

fn text_in(root: &Path, name: &str) -> Result<Option<String>> {
    files::text(&place_in(root, name)?)
}

/// A file that the repository shares with others, with pulsar's part in it.
pub(crate) fn shared(text: &str) -> String {
    if section(text, HEADING).is_some() {
        text.into()
    } else if text.trim().is_empty() {
        SECTION.text.into()
    } else {
        format!("{}\n\n{}", text.trim_end_matches('\n'), SECTION.text)
    }
}

/// The text of `config.toml` with each line as the answers say.
fn configured(text: &str, answers: &Answers, app: Option<&str>) -> Result<String> {
    let have = tables::parse(text)
        .map_err(|error| Fault::new(format!("{CONFIG} is not valid TOML: {error}. Correct it, or delete it and run this again")))?;
    let mut lines: Vec<(&str, String, Option<Value>)> = Vec::new();
    let all = answers.json();
    for part in SECTIONS {
        let Some(Json::Object(Ordered(values))) = all.get(part) else { continue };
        lines.extend(values.iter().map(|(key, value)| (part, key.clone(), Some(serde_json::json!(value)))));
    }
    lines.push(("schedule", "timezone".into(), Some(answers.timezone.as_str().into())));
    let checks = tables::written_order(text, "checks").into_iter().filter(|name| answers.checks.get(name).is_none());
    lines.extend(checks.map(|name| ("checks", name, None)));
    lines.extend(app.map(|app| ("identity", "github_app".into(), Some(app.into()))));
    let is_so = |(part, key, value): &(&str, String, Option<Value>)| {
        let there = tables::table(&have, part).get(key);
        // No line for `control` names nobody.
        there == value.as_ref() || there.is_none() && key == "control" && *value == Some(serde_json::json!([]))
    };
    lines.retain(|line| !is_so(line));
    // A new line goes to the top of its section, so the last one is written first.
    lines.iter().rev().try_fold(text.to_string(), |text, (part, key, value)| with_line(&text, part, key, value.as_ref()))
}

fn with_line(text: &str, part: &str, key: &str, value: Option<&Value>) -> Result<String> {
    let out = local::edited(text, part, key, value);
    let good = tables::parse(&out).is_ok_and(|now: Table| tables::table(&now, part).get(key) == value);
    if good {
        return Ok(out);
    }
    let by_hand = value.map_or_else(|| "take the line out".into(), |value| format!("{key} = {}", json(value)));
    fail(format!("`{key}` under `[{part}]` of {CONFIG} cannot be set by program. Write by hand: {by_hand}"))
}

/// The paths of the files that are pulsar's as a whole.
pub fn own() -> impl Iterator<Item = &'static str> {
    templates::FILES.iter().map(|template| template.target)
}
