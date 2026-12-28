//! Copies of a constellation that run beside it, each with a letter: `dev-squad-b` with the agents `builder-b`.
//!
//! A copy is there only as long as the restless run that a person started for it. It has a note, and routines that are
//! rebuilt from those of the original at each sync, with no timer. So it has the rights and the settings of its original
//! from one source, and its names give it its own locks, branches and history.
//!
//! A team is made the same way out of single agents: `team-b` with the agents `scientist-b` and `builder-b`. Its note names
//! them, so no constellation is its original.
use std::fs::File;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::lines::Line;
use crate::repository::COLLECT;
use crate::routines::{self, Routine, agent_in};
use crate::runs::Process;
use crate::text::slug;
use crate::{Computer, Fault, Result, fail, files, local, runs, text, told};

/// How many of a constellation run at once without a setting, the original among them.
const USUAL: u64 = 4;

#[derive(Serialize, Deserialize)]
struct Note {
    /// The name of the original constellation.
    constellation: String,
    letter: char,
    /// The agents of a team, in the order that the person named. Empty for a copy of a constellation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    team: Vec<String>,
    /// The process of its run. An update keeps it, and gives the lock back for a moment.
    #[serde(flatten)]
    process: Option<Process>,
}

/// A copy that began. Its run holds the lock as long as this is there.
pub struct Begun {
    pub routine: Routine,
    pub lock: File,
}

/// The name that each team has in place of a constellation's: `team-b`, and `demo-team` counts what all of them cost.
const TEAM: &str = "team";

/// Whether a routine is that of a team.
pub fn is_team(routine: &Routine) -> bool {
    routine.0.get(TEAM).and_then(serde_json::Value::as_bool).unwrap_or(false)
}

fn folder(computer: &Computer, repo: &str) -> PathBuf {
    computer.state.join("copies").join(repo)
}

fn id(repo: &str, name: &str) -> String {
    format!("{repo}-{}", slug(name))
}

fn note_path(computer: &Computer, repo: &str, constellation: &str, letter: char) -> PathBuf {
    folder(computer, repo).join(format!("{}-{letter}.json", slug(constellation)))
}

fn notes(computer: &Computer, repo: &str) -> Vec<Note> {
    let all = files::with_ending(&folder(computer, repo), "json").into_iter();
    all.filter_map(|path| serde_json::from_str(&files::text(&path).ok()??).ok()).collect()
}

/// One process at a time gives a letter, or takes one back.
fn alone(computer: &Computer, repo: &str) -> Result<Option<File>> {
    files::lock(computer, &format!("copies-{repo}.lock"), true)
}

/// Whether its run is over.
fn is_over(computer: &Computer, repo: &str, note: &Note) -> Result<bool> {
    let name = format!("{}-{}", note.constellation, note.letter);
    Ok(runs::over(computer, &id(repo, &name), || note.process)?.is_some())
}

/// How many of a constellation run at once at most, the original among them. The person alone sets it.
pub fn most(computer: &Computer, repo: &str) -> Result<u64> {
    Ok(local::read(computer, repo)?.copies.unwrap_or(USUAL))
}

/// The copies of `original` that ran here and are gone, as routines by which their history is read.
pub fn ended(computer: &Computer, original: &Routine) -> Vec<Routine> {
    let (repo, Some(name)) = (original.repo(), original.constellation()) else { return Vec::new() };
    let gone = |letter: char| {
        let new = format!("{name}-{letter}");
        let id = id(repo, &new);
        if routines::path_of(computer, &id).exists() || !runs::folder(computer, &id).is_dir() {
            return None;
        }
        let mut table = original.0.clone();
        table.insert("id".into(), id.into());
        table.insert("constellation".into(), new.into());
        table.insert("copy".into(), letter.to_string().into());
        table.insert("schedule".into(), "".into());
        Some(Routine(table))
    };
    ('b'..='z').filter_map(gone).collect()
}

/// An agent's routine under the name it has in the copy or team with this letter.
fn renamed_copy(repo: &str, routine: &Routine, key: &str, name: &str, letter: char) -> Routine {
    let mut table = routine.0.clone();
    let new = format!("{name}-{letter}");
    table.insert("id".into(), id(repo, &new).into());
    table.insert(key.into(), new.into());
    table.insert("of".into(), name.into());
    table.insert("copy".into(), letter.to_string().into());
    table.insert("schedule".into(), "".into());
    Routine(table)
}

/// The constellation of a team, which no file makes. The agents go round in the named order while one finds work.
fn team_whole(repo: &str, url: &str, letter: char, agents: &[String]) -> Routine {
    let members: Vec<String> = agents.iter().map(|name| format!("{name}-{letter}")).collect();
    let name = format!("{TEAM}-{letter}");
    let whole = json!({
        "id": id(repo, &name), "repo": repo, "url": url, "constellation": name, "of": TEAM, "copy": letter.to_string(),
        "description": format!("A team of {}", agents.join(", ")), "agents": members, "loop": members, "max_rounds": 3,
        "target": COLLECT, "runs": 1, "prefer": [], "schedule": "", TEAM: true,
    });
    let Value::Object(table) = whole else { return Routine::default() };
    Routine(table)
}

/// The routines of a team. Empty when one of its agents is gone.
fn made_team(computer: &Computer, repo: &str, note: &Note) -> Vec<Routine> {
    let (mut all, mut url) = (Vec::new(), String::new());
    for name in &note.team {
        let Ok(agent) = routines::load(computer, &id(repo, name)) else { return Vec::new() };
        url = agent.text("url").to_string();
        all.push(renamed_copy(repo, &agent, "agent", name, note.letter));
    }
    all.insert(0, team_whole(repo, &url, note.letter, &note.team));
    all
}

/// The teams that ran here and are gone, as routines by which their history is read.
pub fn ended_teams(computer: &Computer, repo: &str) -> Vec<Routine> {
    if routines::path_of(computer, &id(repo, TEAM)).exists() {
        return Vec::new();
    }
    let gone = |letter: char| {
        let id = id(repo, &format!("{TEAM}-{letter}"));
        let is_gone = !routines::path_of(computer, &id).exists() && runs::folder(computer, &id).is_dir();
        is_gone.then(|| team_whole(repo, "", letter, &[]))
    };
    ('b'..='z').filter_map(gone).collect()
}

/// The routines of a copy, made out of those of its original. Empty when the original is gone.
fn made(computer: &Computer, repo: &str, note: &Note) -> Vec<Routine> {
    if !note.team.is_empty() {
        return made_team(computer, repo, note);
    }
    let Ok(original) = routines::load(computer, &id(repo, &note.constellation)) else { return Vec::new() };
    let Some(constellation) = original.constellation().map(str::to_string) else { return Vec::new() };
    let letter = note.letter;
    let renamed = |member: &str| {
        let name = agent_in(member);
        format!("{name}-{letter}{}", &member[name.len()..])
    };
    let copy = |routine: &Routine, key: &str, name: &str| renamed_copy(repo, routine, key, name, letter);
    let mut whole = copy(&original, "constellation", &constellation);
    for key in ["agents", "first", "loop"] {
        if whole.0.contains_key(key) {
            let names: Vec<String> = original.names(key).iter().map(|member| renamed(member)).collect();
            whole.0.insert(key.into(), names.into());
        }
    }
    let lines: Vec<Line> = original.lines();
    if !lines.is_empty() {
        let lines: Vec<Line> = lines
            .into_iter()
            .map(|mut line| {
                line.agents = line.agents.iter().map(|member| renamed(member)).collect();
                line
            })
            .collect();
        whole.0.insert("lines".into(), serde_json::to_value(lines).unwrap_or_default());
    }
    let mut all = vec![whole];
    for member in original.names("agents") {
        let name = agent_in(&member);
        let Ok(agent) = routines::load(computer, &id(repo, name)) else { return Vec::new() };
        all.push(copy(&agent, "agent", name));
    }
    all
}

/// Take away the routines of one copy.
fn remove_routines(computer: &Computer, repo: &str, note: &Note) -> Result<()> {
    let (letter, squad) = (note.letter.to_string(), slug(&note.constellation));
    for routine in routines::of(computer, repo) {
        if routine.copy() == Some(letter.as_str()) && routine.text("squad") == squad {
            files::remove(&routines::path_of(computer, routine.id()))?;
        }
    }
    Ok(())
}

/// The copy is gone: its routines and its note.
fn take_away(computer: &Computer, repo: &str, note: &Note) -> Result<()> {
    remove_routines(computer, repo, note)?;
    told::end_squad(computer, repo, &format!("{}-{}", note.constellation, note.letter))?;
    files::remove(&note_path(computer, repo, &note.constellation, note.letter))
}

fn write(computer: &Computer, repo: &str, note: &Note) -> Result<Vec<Routine>> {
    let mut all = made(computer, repo, note);
    for routine in &mut all {
        routine.0.insert("squad".into(), slug(&note.constellation).into());
        let path = routines::path_of(computer, routine.id());
        // A name that the team took meanwhile stays the team's.
        if !path.exists() || routines::load(computer, routine.id()).is_ok_and(|there| there.copy().is_some()) {
            files::write_whole(&path, &text::json(&routine.0))?;
        }
    }
    Ok(all)
}

/// Make the routines of each copy as their originals are now. A copy whose run is over goes, and one that was killed leaves
/// a record that says so. Its letter is then free.
pub fn refresh(computer: &Computer, repo: &str) -> Result<()> {
    if !folder(computer, repo).is_dir() {
        return Ok(());
    }
    let _alone = alone(computer, repo)?;
    refresh_alone(computer, repo)
}

fn refresh_alone(computer: &Computer, repo: &str) -> Result<()> {
    for note in notes(computer, repo) {
        if is_over(computer, repo, &note)? {
            let whole = id(repo, &format!("{}-{}", note.constellation, note.letter));
            if let Ok(routine) = routines::load(computer, &whole) {
                runs::active(computer, &routine)?; // the record of a run that died
            }
            take_away(computer, repo, &note)?;
        } else if write(computer, repo, &note)?.is_empty() {
            remove_routines(computer, repo, &note)?; // its original is gone, and its run ends at its next look
        }
    }
    Ok(())
}

/// Start one more copy of `original`, with the first letter whose names nobody has.
pub fn begin(computer: &Computer, original: &Routine) -> Result<Begun> {
    let repo = original.repo();
    let Some(name) = original.constellation() else { return fail(format!("'{}' is no constellation", original.id())) };
    let _alone = alone(computer, repo)?;
    refresh_alone(computer, repo)?;
    let most = most(computer, repo)?;
    let running = notes(computer, repo).iter().filter(|note| slug(&note.constellation) == slug(name)).count() as u64;
    if running + 1 >= most {
        return fail(format!(
            "{most} of {name} run at once at most, the first among them, so no further one starts. To change that, set \
             `copies = <number>` at the top of {}",
            local::path(computer, repo).display()
        ));
    }
    for letter in 'b'..='z' {
        let members = original.names("agents");
        let names = std::iter::once(name).chain(members.iter().map(|member| agent_in(member)));
        if names.into_iter().any(|one| routines::path_of(computer, &id(repo, &format!("{one}-{letter}"))).exists()) {
            continue;
        }
        if notes(computer, repo).iter().any(|note| !note.team.is_empty() && note.letter == letter) {
            continue;
        }
        let Some(lock) = files::lock(computer, &format!("{}.lock", id(repo, &format!("{name}-{letter}"))), false)? else {
            continue;
        };
        let note = Note { constellation: name.into(), letter, team: Vec::new(), process: Process::this() };
        told::end_squad(computer, repo, &format!("{name}-{letter}"))?;
        files::write_whole(&note_path(computer, repo, name, letter), &text::json(&note))?;
        let routine = write(computer, repo, &note)?.into_iter().next();
        let Some(routine) = routine else {
            take_away(computer, repo, &note)?;
            return fail(format!("an agent of {name} is not there any more: run `pulsar sync`"));
        };
        return Ok(Begun { routine, lock });
    }
    Err(Fault::new(format!("no letter is free for a copy of {name}")))
}

/// Put these agents of the repository together for one run, under a letter that nobody else has.
/// Refuse a team that could not be put together. The caller holds [`alone`].
fn may_team(computer: &Computer, repo: &str, agents: &[String]) -> Result<()> {
    let there: Vec<String> = routines::of(computer, repo)
        .iter()
        .filter(|routine| routine.copy().is_none())
        .filter_map(|routine| routine.agent().map(str::to_string))
        .collect();
    let listed = || if there.is_empty() { "none".to_string() } else { there.join(", ") };
    if agents.is_empty() {
        return fail(format!("a team needs an agent: name some of {}", listed()));
    }
    for (at, name) in agents.iter().enumerate() {
        if !there.contains(name) {
            return fail(format!("there is no agent {name:?} of '{repo}' on this computer, only {}", listed()));
        }
        if agents[..at].contains(name) {
            return fail(format!("{name} is named twice: name each agent of the team once"));
        }
    }
    refresh_alone(computer, repo)?;
    if routines::path_of(computer, &id(repo, TEAM)).exists() {
        return fail(format!("'{TEAM}' is a name of yours in '{repo}', and a team takes it: rename that constellation or agent"));
    }
    let most = most(computer, repo)?;
    let running = notes(computer, repo).iter().filter(|note| !note.team.is_empty()).count() as u64;
    if running >= most {
        return fail(format!(
            "{most} teams run at once at most, so no further one starts. To change that, set `copies = <number>` at the top of {}",
            local::path(computer, repo).display()
        ));
    }
    Ok(())
}

/// The first letter whose names nobody has, for a team of these agents.
fn team_letters<'a>(computer: &'a Computer, repo: &'a str, agents: &'a [String]) -> impl Iterator<Item = char> + 'a {
    let taken: Vec<Routine> = routines::of(computer, repo);
    ('b'..='z').filter(move |&letter| {
        let names = std::iter::once(TEAM).chain(agents.iter().map(String::as_str));
        !(names.into_iter().any(|one| routines::path_of(computer, &id(repo, &format!("{one}-{letter}"))).exists())
            || taken.iter().any(|routine| routine.copy() == Some(letter.to_string().as_str()))
            || notes(computer, repo).iter().any(|note| note.letter == letter))
    })
}

/// The team as [`begin_team`] would put it together now, with nothing written: for a look before a start.
pub fn team_as_asked(computer: &Computer, repo: &str, agents: &[String]) -> Result<Routine> {
    let _alone = alone(computer, repo)?;
    may_team(computer, repo, agents)?;
    let letter = team_letters(computer, repo, agents).next().ok_or_else(|| Fault::new("no letter is free for a team"))?;
    let url = routines::load(computer, &id(repo, &agents[0]))?.text("url").to_string();
    Ok(team_whole(repo, &url, letter, agents))
}

pub fn begin_team(computer: &Computer, repo: &str, agents: &[String]) -> Result<Begun> {
    let _alone = alone(computer, repo)?;
    may_team(computer, repo, agents)?;
    for letter in team_letters(computer, repo, agents) {
        let name = format!("{TEAM}-{letter}");
        let Some(lock) = files::lock(computer, &format!("{}.lock", id(repo, &name)), false)? else { continue };
        let note = Note { constellation: TEAM.into(), letter, team: agents.to_vec(), process: Process::this() };
        told::end_squad(computer, repo, &name)?; // what was told to an earlier team with this letter is not for this one
        files::write_whole(&note_path(computer, repo, TEAM, letter), &text::json(&note))?;
        let routine = write(computer, repo, &note)?.into_iter().next();
        let Some(routine) = routine else {
            take_away(computer, repo, &note)?;
            return fail("an agent of the team is not there any more: run `pulsar sync`");
        };
        return Ok(Begun { routine, lock });
    }
    Err(Fault::new("no letter is free for a team"))
}

/// The run of a copy or a team is over.
pub fn end(computer: &Computer, routine: &Routine) -> Result<()> {
    let repo = routine.repo();
    let Some(letter) = routine.copy().and_then(|letter| letter.chars().next()) else { return Ok(()) };
    let _alone = alone(computer, repo)?;
    let constellation = routine.original().to_string();
    take_away(computer, repo, &Note { constellation, letter, team: Vec::new(), process: None })
}

/// The id of the original of the constellation with the id `id`, which counts what all its copies cost.
pub fn family(computer: &Computer, constellation: &str) -> String {
    match routines::load(computer, constellation) {
        Ok(routine) if routine.copy().is_some() => id(routine.repo(), routine.original()),
        _ => constellation.to_string(),
    }
}

/// The ids of the original and of each copy of it that runs now.
pub fn running(computer: &Computer, routine: &Routine) -> Vec<String> {
    let (repo, name) = (routine.repo(), routine.original());
    let copies = notes(computer, repo).into_iter().filter(|note| slug(&note.constellation) == slug(name));
    let copies = copies.map(|note| id(repo, &format!("{}-{}", note.constellation, note.letter)));
    std::iter::once(id(repo, name)).chain(copies).collect()
}
