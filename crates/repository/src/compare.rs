//! `pulsar compare`: what a repository has of pulsar against this version, for an update.
use std::fs;
use std::path::{Path, PathBuf};

use base::repository::CONFIG as MARKER;
use base::{Fault, Result, fail, files, tables};
use serde::Serialize;

use crate::templates::{CONFIG, FILES, HEADING, SECTION, Template, untouched};
use crate::{cleanup, diff};

/// The version that `stamp` writes.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// The installed file is the template.
    Same,
    /// The template has it, and the repository does not.
    New,
    /// The installed file is one of an earlier version: nobody changed it, so it can be replaced.
    Update,
    /// Somebody changed it: a person reads the difference and decides.
    Changed,
    /// The repository's own file, which no update replaces.
    Yours,
    /// From before 0.3.19. The program has its own now, and a repository's is not used.
    Old,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Same => "same",
            State::New => "new",
            State::Update => "update",
            State::Changed => "changed",
            State::Yours => "yours",
            State::Old => "old",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Entry {
    pub state: State,
    pub path: String,
}

#[derive(Debug, Serialize)]
pub struct Report {
    /// The version that the repository names.
    pub installed: Option<String>,
    pub plugin: &'static str,
    pub files: Vec<Entry>,
    /// The settings that the template has and the repository lacks.
    pub keys: Vec<String>,
}

/// A checkout that has pulsar's settings.
pub struct Installed {
    root: PathBuf,
}

impl Installed {
    pub fn at(folder: &Path) -> Result<Installed> {
        let root = folder.canonicalize().map_err(|error| Fault::at(folder, error))?;
        if !root.join(MARKER).exists() {
            return fail(format!("{MARKER} not found in {}: nothing is installed here", root.display()));
        }
        Ok(Installed { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn text(&self, name: &str) -> Result<Option<String>> {
        text_of(&self.root, name)
    }

    pub fn report(&self) -> Result<Report> {
        let mut found = Vec::new();
        for template in FILES {
            let mine = self.text(template.target)?;
            let state = if template.own && mine.is_some() { State::Yours } else { state_of(mine.as_deref(), template) };
            found.push(Entry { state, path: template.target.into() });
        }
        let shared = self.text(SECTION.target)?.unwrap_or_default();
        let state = state_of(section(&shared, HEADING).as_deref(), SECTION);
        found.push(Entry { state, path: format!("{} (the section `{HEADING}`)", SECTION.target) });
        found.extend(cleanup::leftovers(&self.root)?.into_iter().map(|path| Entry { state: State::Old, path }));

        let config = self.text(MARKER)?.unwrap_or_default();
        let keys = |text: &str| tables::flat_names(text).map_err(|error| Fault::new(format!("{MARKER} is not valid TOML: {error}")));
        let mine = keys(&config)?;
        let version = tables::parse(&config).ok().and_then(|table| table.get("version")?.as_str().map(str::to_string));
        let lacks = |key: &String| !mine.contains(key) && key != "version";
        Ok(Report { installed: version, plugin: VERSION, files: found, keys: keys(CONFIG.text)?.into_iter().filter(lacks).collect() })
    }

    /// The template of a file that a person names, by its place in the repository or by the name of the template.
    fn template(&self, name: &str) -> Result<&'static Template> {
        let named = self.root.join(name);
        let is_it = |template: &&&Template| name == template.name || named.components().eq(self.root.join(template.target).components());
        FILES.iter().find(is_it).copied().ok_or_else(|| {
            Fault::new(if name == SECTION.target {
                format!("{name} is shared with other tools: edit the part that the report names, and do not replace the file")
            } else {
                format!("no template installs {name}")
            })
        })
    }

    /// The installed file against its template.
    pub fn diff(&self, name: &str) -> Result<String> {
        let template = self.template(name)?;
        let mine = self.text(template.target)?.unwrap_or_default();
        Ok(diff::unified(&mine, template.text, &format!("installed/{}", template.target), &format!("template/{}", template.name)))
    }

    /// Put a template in the place of the installed file. The answer is the place.
    pub fn apply(&self, name: &str) -> Result<&'static str> {
        let template = self.template(name)?;
        if template.own && fs::symlink_metadata(self.root.join(template.target)).is_ok() {
            return fail(format!("{} holds this repository's own content: edit it, do not replace it", template.target));
        }
        files::write_inside(&self.root, template.target, template.text)?;
        Ok(template.target)
    }

    /// Write this version into the repository's settings.
    pub fn stamp(&self) -> Result<()> {
        stamp(&self.root)
    }
}

/// The text of a file in a repository. None when there is none.
pub(crate) fn text_of(root: &Path, name: &str) -> Result<Option<String>> {
    let path = root.join(name);
    if path.is_file() { files::text(&path) } else { Ok(None) }
}

/// The state of a text against its template.
pub(crate) fn state_of(mine: Option<&str>, template: &Template) -> State {
    match mine {
        None => State::New,
        Some(mine) if mine == template.text => State::Same,
        Some(mine) if untouched(template, mine) => State::Update,
        Some(_) => State::Changed,
    }
}

/// The section that starts at `heading`, up to the next heading of the same level.
pub(crate) fn section(text: &str, heading: &str) -> Option<String> {
    let level = format!("{} ", heading.split(' ').next().unwrap_or(heading));
    let mut lines = text.lines().skip_while(|line| *line != heading);
    let first = lines.next()?;
    let rest = lines.take_while(|line| !line.starts_with(&level));
    Some(std::iter::once(first).chain(rest).collect::<Vec<_>>().join("\n").trim().to_string() + "\n")
}

pub(crate) fn stamp(root: &Path) -> Result<()> {
    let text = text_of(root, MARKER)?.ok_or_else(|| Fault::new(format!("{MARKER} is not there, so it gets no version")))?;
    files::write_inside(root, MARKER, &stamped(&text))
}

fn stamped(text: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let line = format!("version = \"{VERSION}\"");
    let names_it = |line: &String| line.strip_prefix("version").is_some_and(|rest| rest.trim_start().starts_with('='));
    let says = |line: &String| !line.trim().is_empty() && !line.trim_start().starts_with('#');
    match lines.iter().position(says) {
        Some(at) if names_it(&lines[at]) => {
            let comment = lines[at].find('#').map_or_else(String::new, |from| format!("  {}", &lines[at][from..]));
            lines[at] = line + &comment;
        }
        // Before the first setting: below a `[table]` it would belong to that one.
        at => {
            let new = [line + "  # the version of pulsar that set up or last updated this repository", String::new()];
            let at = at.unwrap_or(lines.len());
            lines.splice(at..at, new);
        }
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_goes_to_the_top_and_keeps_its_comment() {
        let new = format!("version = \"{VERSION}\"");
        assert_eq!(stamped("# a\n\nversion = \"0.1\"  # why\n[x]\n"), format!("# a\n\n{new}  # why\n[x]\n"));
        for text in ["# a\n[x]\nversion = 1\n", "# a\n", ""] {
            let table = tables::parse(&stamped(text)).expect("TOML");
            assert_eq!(table["version"], VERSION, "{text}");
        }
    }

    #[test]
    fn a_section_ends_at_the_next_heading_of_its_level() {
        assert_eq!(section("# a\n## pulsar\n\nx\n### y\n\n## z\n", HEADING).as_deref(), Some("## pulsar\n\nx\n### y\n"));
        assert_eq!(section("## pulsars\n", HEADING), None);
    }
}
