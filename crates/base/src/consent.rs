//! The settings of a repository that decide what runs on this computer, as this computer accepted them.
//!
//! Everybody who can merge changes those files. So each computer keeps what its person accepted, and nothing starts on other
//! settings, with one exception: GitHub's own record says that the account of this computer's `gh` login pushed or merged
//! each change of them since. That is the person's yes, and a line tells what changed.
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::meaning::{Change, Opens};
use crate::programs::must;
use crate::repository::{CONFIG, Clone};
use crate::text::{as_written, cut, json as shown, line_of, plain_line, sha256};
use crate::{Computer, Fault, Result, Table, fail, files, github, routines, sync, tables, trouble};

const SECTIONS: [&str; 10] = ["environment", "checks", "sandbox", "trust", "identity", "protect", "budget", "limits", "merge", "review"];
/// It moves each start.
const ZONE: &str = "schedule.timezone";
/// Whether a merge waits for the CI. The kept file does not name it: its value is the one of the accepted commit, so an
/// acceptance from before 0.4.0 holds, and the Python program reads the file as it always did.
const WAITS: &str = "ci.runs_checks";
/// Pulsar's own folder in a repository.
const OWN: &str = ".skills/pulsar/";
/// The keys of the two notes for the page, and for how many days it shows what this computer took.
const KEY: &str = "settings";
const TOLD: (&str, i64) = ("settings-taken", 3);

/// The most lines of `config.toml` that a person is shown, when it cannot be read as settings.
const TEXT_LINES: usize = 400;

/// What a yes accepts: these settings of this commit, and nothing that is merged after the person saw them.
pub struct Shown {
    commit: String,
    settings: Table,
    /// Each setting that is not accepted yet: those that open more first, or in the order of the file.
    pub changes: Vec<Change>,
    /// The same as a plan of a setup names them: the name and the values, one line each. A file that cannot be read as
    /// settings comes with its text.
    pub lines: Vec<String>,
    /// The text of a `config.toml` that cannot be read as settings, when it waits.
    text: Vec<String>,
    /// Nothing was accepted here yet.
    first: bool,
}

/// A look at what waits for a yes on this computer. It changed nothing.
pub struct Look {
    pub repo: String,
    url: String,
    clone: Clone,
    /// GitHub's default branch, when it is another one than this computer works with. `shown` is what lies on it.
    pub new_default: Option<String>,
    pub shown: Shown,
}

/// What waits for a yes in the repository `named`, or in that of this folder.
pub fn look(computer: &Computer, named: &str) -> Result<Look> {
    let repo = routines::named_or_here(computer, named)?;
    let url = routines::address_of(computer, &repo)?;
    let clone = Clone::open(computer, &repo, &url)?;
    let new_default = clone.moved_default();
    let there = Clone {
        repo: clone.repo.clone(),
        folder: clone.folder.clone(),
        default: new_default.clone().unwrap_or_else(|| clone.default.clone()),
    };
    let shown = Shown::of(computer, &there)?;
    Ok(Look { repo, url, clone, new_default, shown })
}

impl Look {
    /// The default branch that this computer works with.
    pub fn old_default(&self) -> &str {
        &self.clone.default
    }

    /// The person said yes to what `shown` holds, and to the new default branch. Ask before this: no agent's session may.
    pub fn accept(mut self, computer: &Computer) -> Result<()> {
        if crate::computer::in_session_of_an_agent() {
            return fail("no agent session can say yes to settings");
        }
        if let Some(now) = self.new_default.take() {
            self.clone.take_default(now)?;
            // The record of who changed the other branch says nothing about this one.
            files::remove(&computer.state.join("watch").join(format!("{}.json", self.repo)))?;
        }
        self.shown.accept(computer, &self.clone)?;
        if !self.shown.lines.is_empty() && !sync::setup_unfinished(computer, &self.repo) {
            sync::repository(computer, &self.repo, &self.url)?;
        }
        Ok(())
    }
}

struct Accepted {
    commit: String,
    settings: Table,
}

fn kept_file(computer: &Computer, repo: &str) -> PathBuf {
    computer.state.join("setup").join(format!("{repo}.accepted.json"))
}

/// Name to value of each such setting in a commit. A file that cannot be read counts by its text.
pub fn binding(clone: &Clone, commit: &str) -> Result<Table> {
    refuse_links(&clone.listed(commit)?)?;
    let bytes = clone.show(commit, CONFIG).unwrap_or_default();
    let Some(whole) = std::str::from_utf8(&bytes).ok().and_then(|text| tables::parse(text).ok()) else {
        // Python hashes the text with its line ends as `\n`.
        let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n").replace('\r', "\n");
        let bytes = if std::str::from_utf8(&bytes).is_ok() { text.as_bytes() } else { &bytes };
        return Ok(Table::from_iter([(CONFIG.to_string(), sha256(bytes).into())]));
    };
    let mut out = Table::new();
    for section in SECTIONS {
        match whole.get(section) {
            Some(Value::Object(table)) => out.extend(table.iter().map(|(key, value)| (format!("{section}.{key}"), value.clone()))),
            Some(other) => drop(out.insert(format!("{section}."), other.clone())),
            None => {}
        }
    }
    out.remove("sandbox.verified"); // a date, and it proves nothing here
    if let Some(zone) = tables::table(&whole, "schedule").get("timezone").filter(|zone| tables::says(Some(zone))) {
        out.insert(ZONE.into(), zone.clone());
    }
    if let Some(waits) = tables::table(&whole, "ci").get("runs_checks").filter(|waits| tables::says(Some(waits))) {
        out.insert(WAITS.into(), waits.clone());
    }
    Ok(out)
}

/// No link, and no other repository, at a place that decides what runs here, inside one, or above one: a person would read
/// the link and not what it leads to, and what it leads to could change without a yes.
fn refuse_links(listed: &[(String, String)]) -> Result<()> {
    for (mode, path) in listed {
        let what = match mode.as_str() {
            "120000" => "a link",
            "160000" => "another repository",
            _ => continue,
        };
        if path.starts_with(OWN) || OWN.starts_with(&format!("{path}/")) {
            return fail(format!(
                "`{}` is {what}, and what stands there decides what runs on this computer. Put the files themselves there",
                plain_line(path)
            ));
        }
    }
    Ok(())
}

/// The same for the default branch as it is now.
pub fn no_links(clone: &Clone) -> Result<()> {
    refuse_links(&clone.listed(&clone.main())?)
}

/// Whether a setting still binds. An acceptance from before 0.3.19 also names agents, constellations and the guard.
pub(crate) fn binds(name: &str) -> bool {
    name == CONFIG || name == ZONE || name == WAITS || SECTIONS.contains(&name.split('.').next().unwrap_or(""))
}

/// The file with what was accepted here, None when nothing was yet.
pub fn kept(computer: &Computer, repo: &str) -> Result<Option<Table>> {
    let file = kept_file(computer, repo);
    let found = files::object(&file)?;
    match &found {
        Some(table) if !table.get("settings").is_some_and(Value::is_object) || !table.get("commit").is_some_and(Value::is_string) => {
            Err(Fault::new(format!("{} cannot be read", file.display())))
        }
        _ => Ok(found),
    }
}

/// The same, with the time zone among the settings. An acceptance from before 0.3.19 names none: it is the one of that commit.
fn accepted(computer: &Computer, clone: &Clone) -> Result<Option<Accepted>> {
    let Some(table) = kept(computer, &clone.repo)? else { return Ok(None) };
    let (commit, mut settings) = (tables::text(&table, "commit").to_string(), tables::table(&table, "settings").clone());
    let mut then = binding(clone, &commit).ok().unwrap_or_default();
    if let Some(waits) = then.remove(WAITS) {
        settings.insert(WAITS.into(), waits);
    }
    let zone = match table.get("timezone") {
        Some(zone) if !zone.is_null() => Some(zone.clone()),
        _ => then.remove(ZONE),
    };
    if let Some(zone) = zone.filter(|zone| tables::says(Some(zone))) {
        settings.insert(ZONE.into(), zone);
    }
    Ok(Some(Accepted { commit, settings }))
}

/// Write down what is accepted now. What an acceptance from before 0.3.19 says of agents stays, with the commit that it came from.
fn keep(computer: &Computer, repo: &str, commit: &str, now: &Table) -> Result<()> {
    let before = kept(computer, repo).ok().flatten().unwrap_or_default();
    let mut settings = tables::table(&before, "settings").clone();
    settings.retain(|name, _| !binds(name));
    let mut out = Table::new();
    if !settings.is_empty() {
        out.insert("agents_at".into(), before.get("agents_at").filter(|at| tables::says(Some(at))).unwrap_or(&before["commit"]).clone());
    }
    settings.extend(now.clone());
    settings.remove(WAITS); // the commit says it
    // The time zone stands beside the settings: an older runner would take a new line among them for a change.
    out.insert("timezone".into(), settings.remove(ZONE).unwrap_or_else(|| "".into()));
    out.insert("commit".into(), commit.into());
    out.insert("settings".into(), settings.into());
    files::write_whole(&kept_file(computer, repo), &format!("{:#}\n", json!(out)))?;
    trouble::note(computer, repo, KEY, "", None)
}

/// `config.toml` as this computer accepted it. Where nothing was accepted yet, it is that of the default branch, and nothing starts.
pub fn accepted_config(computer: &Computer, clone: &Clone) -> Result<Table> {
    accepted_state(computer, clone).map(|(_, config)| config)
}

/// The same with its commit: a session works on that one, whatever was merged since.
pub fn accepted_state(computer: &Computer, clone: &Clone) -> Result<(String, Table)> {
    let commit = kept(computer, &clone.repo)?.map_or_else(|| clone.main(), |table| tables::text(&table, "commit").to_string());
    // One start of git answers for both: it reads the file only of a commit that is here.
    let found = clone.show(&format!("{commit}^{{commit}}"), CONFIG);
    if found.is_none() && !clone.has(&format!("{commit}^{{commit}}")) {
        return fail(format!(
            "commit {commit}, whose settings were accepted here, is not on this computer. Run in a terminal: pulsar accept"
        ));
    }
    let config = tables::parse(&utf8(found.unwrap_or_default())?);
    let config = config.map_err(|error| Fault::new(format!("{CONFIG} is not valid TOML: {error}")))?;
    Ok((commit, config))
}

fn text_at(clone: &Clone, commit: &str) -> Result<String> {
    utf8(clone.show(commit, CONFIG).unwrap_or_default())
}

fn utf8(bytes: Vec<u8>) -> Result<String> {
    String::from_utf8(bytes).map_err(|_| Fault::new(format!("{CONFIG} is no text in UTF-8")))
}

/// How many signs the entries of one part of a changed list take, where a line is short.
const PART: usize = 80;
/// How many of them one entry takes there.
const ENTRY: usize = 60;

/// The names of the settings that are not as they were.
fn changed<'a>(old: &'a Table, new: &'a Table) -> Vec<&'a String> {
    let mut names: Vec<&String> = old.keys().chain(new.keys()).filter(|name| binds(name) && old.get(*name) != new.get(*name)).collect();
    names.sort();
    names.dedup();
    names
}

/// What the value of a setting was and is. `room` is how many signs the entries of one part of a changed list may take, for
/// a line that is cut later. None names each entry, for the person who says yes to them.
fn values(name: &str, old: Option<&Value>, new: Option<&Value>, room: Option<usize>) -> String {
    let said = |value: Option<&Value>| value.map_or_else(|| "nothing".into(), shown);
    match (old, new) {
        (Some(_), Some(_)) if name == CONFIG => "changed".into(),
        (None, _) if name == CONFIG => "is new".into(),
        (_, None) if name == CONFIG => "is gone".into(),
        (Some(Value::Array(old)), Some(Value::Array(new))) => of_a_list(old, new, room),
        (old, new) => format!("{} -> {}", said(old), said(new)),
    }
}

/// One line for each setting that is not as it was, for [`in_short`].
fn differs(old: &Table, new: &Table, room: Option<usize>) -> Vec<String> {
    let line = |name: &String| {
        let apart = if name == CONFIG { " " } else { ": " };
        format!("{name}{apart}{}", values(name, old.get(name), new.get(name), room))
    };
    changed(old, new).into_iter().map(line).collect()
}

/// The changes for one line of `most` signs. Each changed setting gets its share of the room.
fn in_short(old: &Table, new: &Table, most: usize) -> String {
    let changed = differs(old, new, None).len().max(1);
    as_written(&differs(old, new, Some(PART / changed)).join("; "), most)
}

/// What a changed list has less and more. The whole of a long one would hide that: a line is cut. So each part has its own
/// room, and what was taken away comes first.
fn of_a_list(old: &[Value], new: &[Value], room: Option<usize>) -> String {
    let only_in = |one: &[Value], other: &[Value]| one.iter().filter(|item| !other.contains(item)).map(shown).collect::<Vec<_>>();
    let parts = [("taken away", only_in(old, new)), ("added", only_in(new, old))];
    let parts: Vec<String> =
        parts.into_iter().filter(|(_, items)| !items.is_empty()).map(|(what, items)| format!("{what} {}", named(&items, room))).collect();
    if parts.is_empty() { "the same entries, in another order or number".into() } else { parts.join("; ") }
}

/// The entries of one part: all of them, or as many as have room, at least one, and how many more there are.
fn named(items: &[String], room: Option<usize>) -> String {
    let Some(room) = room else { return items.join(", ") };
    let mut out: Vec<String> = Vec::new();
    let mut taken = 0;
    for item in items {
        let item = cut(item, ENTRY.min(room));
        taken += item.chars().count() + 2;
        if !out.is_empty() && taken > room {
            break;
        }
        out.push(item);
    }
    let more = items.len() - out.len();
    let rest = if more > 0 { format!(" and {more} more") } else { String::new() };
    format!("{}{rest}", out.join(", "))
}

/// The newest commit of the default branch.
pub fn head_of(clone: &Clone) -> Result<String> {
    let main = clone.git(&["rev-parse", "--verify", "-q", &format!("{}^{{commit}}", clone.main())]);
    if main.ok { Ok(main.text()) } else { fail("git cannot read the default branch") }
}

/// All that binds in a commit, in the order of the file, so that a person finds each one there.
fn everything(clone: &Clone, commit: &str, settings: &Table) -> Vec<Change> {
    let bytes = clone.show(commit, CONFIG).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let place = |name: &str| {
        let (section, key) = name.split_once('.').unwrap_or((name, ""));
        (SECTIONS.iter().position(|one| *one == section), tables::written_order(&text, section).iter().position(|one| one == key))
    };
    let mut all: Vec<(&String, &Value)> = settings.iter().collect();
    all.sort_by_key(|(name, _)| if *name == ZONE { (usize::MAX, None) } else { (place(name).0.unwrap_or(usize::MAX), place(name).1) });
    all.into_iter().map(|(name, value)| Change::first(name, None, Some(value))).collect()
}

/// The text of a `config.toml` that cannot be read as settings, which is then all that can be shown of it.
fn unread(clone: &Clone, commit: &str) -> Vec<String> {
    let bytes = clone.show(commit, CONFIG).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let more = text.lines().count().saturating_sub(TEXT_LINES);
    let mut out = vec![format!("{CONFIG}:")];
    out.extend(text.lines().take(TEXT_LINES).map(|line| format!("    {line}")));
    if more > 0 {
        out.push(format!("    ... and {more} more lines: git show {}:{CONFIG}", commit.chars().take(10).collect::<String>()));
    }
    out.iter().map(|line| plain_line(line)).collect()
}

impl Shown {
    /// What a yes would accept now.
    pub fn of(computer: &Computer, clone: &Clone) -> Result<Shown> {
        Shown::at(computer, clone, head_of(clone)?)
    }

    /// The same for the files of a fresh copy as they are, which need not be committed. They become a commit on no branch, so a
    /// setting counts by its content there.
    pub fn of_files(computer: &Computer, copy: &Clone) -> Result<Shown> {
        must(copy.git(&["add", "--all"]), "git add --all")?;
        let tree = must(copy.git(&["write-tree"]), "git write-tree")?;
        let who = ["-c", "user.name=pulsar", "-c", "user.email=pulsar@localhost"];
        let commit = must(copy.git(&[&who[..], &["commit-tree", &tree, "-m", "verify"]].concat()), "git commit-tree")?;
        must(copy.git(&["reset", "--quiet"]), "git reset")?;
        Shown::at(computer, copy, commit)
    }

    fn at(computer: &Computer, clone: &Clone, commit: String) -> Result<Shown> {
        let settings = binding(clone, &commit)?;
        // An acceptance that cannot be read counts as none: the person sees everything.
        let before = accepted(computer, clone).ok().flatten();
        let first = before.is_none();
        let (changes, mut lines) = match before {
            None => {
                let changes = everything(clone, &commit, &settings);
                let line = |one: &Change| format!("{}: {}", one.name, one.after.as_ref().map_or_else(String::new, shown));
                let lines = changes.iter().map(line).map(|line| plain_line(&line)).collect();
                (changes, lines)
            }
            Some(before) => {
                let old = &before.settings;
                let mut changes: Vec<Change> =
                    changed(old, &settings).into_iter().map(|name| Change::from(name, old.get(name), settings.get(name))).collect();
                // What a file that cannot be read took away, nobody can tell.
                if settings.contains_key(CONFIG) {
                    changes.iter_mut().for_each(|one| one.opens = Opens::Maybe);
                }
                // A stable sort: the names stay in their order among those that open as much.
                changes.sort_by_key(|one| one.opens);
                (changes, differs(old, &settings, None).iter().map(|line| plain_line(line)).collect::<Vec<_>>())
            }
        };
        let text = if settings.contains_key(CONFIG) && !changes.is_empty() { unread(clone, &commit) } else { Vec::new() };
        if !text.is_empty() {
            // For a person who accepted nothing, the text is all that there is to see.
            if first {
                lines.clear();
            } else {
                lines.push(String::new());
            }
            lines.extend(text.iter().cloned());
        }
        Ok(Shown { commit, settings, changes, lines, text, first })
    }

    /// Each change with what it decides, as `pulsar accept` shows it.
    pub fn told(&self) -> Vec<String> {
        if self.first && !self.text.is_empty() {
            return self.text.clone();
        }
        let line = |one: &Change| match one.opens {
            Opens::First => one.line(&one.after.as_ref().map_or_else(String::new, shown)),
            _ => one.line(&values(&one.name, one.before.as_ref(), one.after.as_ref(), None)),
        };
        let mut told: Vec<String> = self.changes.iter().map(line).collect();
        if !self.text.is_empty() {
            told.push(String::new());
            told.extend(self.text.iter().cloned());
        }
        told
    }

    /// Name to value of each setting there that decides what runs here, the accepted ones too.
    pub fn settings(&self) -> &Table {
        &self.settings
    }

    /// The commit, as a person reads it.
    pub fn commit(&self) -> &str {
        self.commit.get(..10).unwrap_or(&self.commit)
    }

    /// The text of `config.toml` there.
    pub fn text(&self, clone: &Clone) -> Result<String> {
        text_at(clone, &self.commit)
    }

    /// The person said yes to it.
    pub fn accept(&self, computer: &Computer, clone: &Clone) -> Result<()> {
        keep(computer, &clone.repo, &self.commit, &self.settings)
    }
}

/// Who else changed these settings between two commits of the default branch, None when only the account of this computer's own
/// `gh` login did. It follows GitHub's record of pushes and merges back from `head`. A fault when it cannot be told.
fn not_mine(clone: &Clone, old: &str, head: &str) -> Result<Option<String>> {
    let (short, branch) = (|commit: &str| commit.chars().take(10).collect::<String>(), &clone.default);
    let silent = |fault: Fault| Fault::new(format!("GitHub did not say who changed them: {}", line_of(fault.first_line(), 160)));
    let me = github::ask(&clone.folder, "user").map_err(silent)?["id"].as_u64().filter(|id| *id != 0);
    let Some(me) = me else { return fail("GitHub did not say whose login this computer has") };
    let mut at = head.to_string();
    for page in github::record(&clone.folder, "{owner}/{repo}", branch, "") {
        for entry in &page.map_err(silent)? {
            let (Some(before), Some(after)) = (entry["before"].as_str(), entry["after"].as_str()) else {
                return fail("GitHub did not say who changed them: an entry of its record names no commit");
            };
            if at == head && after != head {
                continue; // it came after this computer's last fetch
            }
            if after != at {
                return fail(format!("GitHub's record of `{branch}` has a gap at commit {}", short(&at)));
            }
            if entry["actor"]["id"].as_u64() != Some(me) && binding(clone, before)? != binding(clone, after)? {
                let who = entry["actor"]["login"].as_str().filter(|login| !login.is_empty()).unwrap_or("somebody unknown");
                return Ok(Some(line_of(who, 60)));
            }
            at = before.to_string();
            if at == old {
                return Ok(None);
            }
        }
    }
    if at == head {
        return fail(format!("GitHub's record does not show commit {} yet", short(head)));
    }
    fail(format!("GitHub's record of `{branch}` does not go back to commit {}, which was accepted here", short(old)))
}

/// An install from before 0.3.17: its setup ended on this computer, or its routines are here. It takes the settings that it
/// finds once. A setup of today writes what was accepted before it is ready.
fn lived_here(computer: &Computer, repo: &str) -> bool {
    let ready = tables::says(files::note(&computer.state.join("setup").join(format!("{repo}.json"))).get("ready"));
    ready || routines::of(computer, repo).iter().any(|routine| routine.constellation().is_some())
}

/// Note that something waits for the person's yes, so the page and the app show it. The yes, or a later [`check`] that finds
/// nothing to accept, takes the note away.
pub(crate) fn waits(computer: &Computer, repo: &str, why: &str) -> Result<()> {
    trouble::note(computer, repo, KEY, why, None)
}

/// A fault when the settings on the default branch are not accepted on this computer: then nothing may start.
pub fn check(computer: &Computer, clone: &Clone) -> Result<()> {
    let repo = &clone.repo;
    let unknown = |fault: Fault| {
        Fault::new(format!(
            "the settings that decide what runs here could not be compared: {fault}. Nothing starts. Try again, or run in a terminal: pulsar accept"
        ))
    };
    let head = head_of(clone).map_err(unknown)?;
    let now = binding(clone, &head).map_err(unknown)?;
    let Some(before) = accepted(computer, clone).map_err(unknown)? else {
        if !lived_here(computer, repo) {
            return fail("the repository's settings are not accepted on this computer yet. Run in a terminal: pulsar accept");
        }
        return keep(computer, repo, &head, &now);
    };
    if differs(&before.settings, &now, None).is_empty() {
        if before.commit != head {
            keep(computer, repo, &head, &now)?;
        }
        return trouble::note(computer, repo, KEY, "", None);
    }
    let changed = in_short(&before.settings, &now, 300);
    if computer.as_fetched {
        // Only GitHub's record can say who changed them. So nothing is taken and nothing is noted here.
        return fail(format!("settings of the repository changed, and the next look at GitHub says by whom: {changed}"));
    }
    let why = match not_mine(clone, &before.commit, &head) {
        Ok(None) => {
            keep(computer, repo, &head, &now)?;
            let told = format!("This computer took the settings that you changed: {changed}");
            trouble::news(computer, repo, TOLD.0, &told, TOLD.1)?;
            computer.tell(told);
            return Ok(());
        }
        Ok(Some(who)) => format!("{who} changed settings of the repository"),
        Err(fault) => format!("settings of the repository changed, and it is not known by whom ({fault})"),
    };
    let refusal = format!(
        "{why}, and you did not accept that on this computer: {changed}. They decide what runs here, so nothing starts. \
         Look at them and say yes in a terminal: pulsar accept"
    );
    trouble::note(computer, repo, KEY, &refusal, None)?;
    Err(Fault::new(refusal))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn paths(value: Value) -> Table {
        Table::from_iter([("protect.paths".to_string(), value)])
    }

    fn told(old: Value, new: Value) -> Vec<String> {
        differs(&paths(old), &paths(new), None)
    }

    #[test]
    fn a_changed_list_tells_what_was_added_and_taken_away() {
        let long: Vec<String> = (0..80).map(|number| format!("src/file-{number}.rs")).collect();
        let mut new = long[1..].to_vec();
        new.push("docs/".into());
        assert_eq!(told(json!(long), json!(new)), [r#"protect.paths: taken away "src/file-0.rs"; added "docs/""#]);
        assert_eq!(told(json!(["a"]), json!(["a", "b", "c"])), [r#"protect.paths: added "b", "c""#]);
        assert_eq!(told(json!(["a", "b"]), json!(["b"])), [r#"protect.paths: taken away "a""#]);
        assert_eq!(told(json!(["a", "b"]), json!(["b", "a"])), ["protect.paths: the same entries, in another order or number"]);
        assert_eq!(told(json!(["a"]), json!("a")), [r#"protect.paths: ["a"] -> "a""#]);
    }

    #[test]
    fn many_added_entries_do_not_hide_what_was_taken_away() {
        let added: Vec<String> = (0..40).map(|number| format!("crates/desk/tests/fixed/case-{number}.json")).collect();
        let line = in_short(&paths(json!(["crates/desk/"])), &paths(json!(added)), 300);
        assert!(line.starts_with(r#"protect.paths: taken away "crates/desk/"; added "crates/desk/tests/fixed/case-0.json""#), "{line}");
        assert!(line.ends_with(" and 38 more"), "{line}");

        // Two long lists, and each says both of its parts.
        let long = |start: &str| (0..20).map(|number| format!("{start}/{}-{number}", "x".repeat(80))).collect::<Vec<_>>();
        let two = |one: &str, other: &str| {
            Table::from_iter([("protect.paths".to_string(), json!(long(one))), ("sandbox.read".to_string(), json!(long(other)))])
        };
        let line = in_short(&two("a", "b"), &two("c", "d"), 300);
        assert_eq!((line.matches("taken away").count(), line.matches("added").count()), (2, 2), "{line}");
        assert_eq!(line.matches(" and 19 more").count(), 4, "{line}");
    }
}
