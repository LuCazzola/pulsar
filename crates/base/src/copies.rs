//! Copies of a constellation that run beside it, each with a letter: `dev-squad-b` with the agents `builder-b`.
//!
//! A copy is there only as long as the restless run that a person started for it. It has a note, and routines that are
//! rebuilt from those of the original at each sync, with no timer. So it has the rights and the settings of its original
//! from one source, and its names give it its own locks, branches and history.
use std::fs::{self, File};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::lines::Line;
use crate::routines::{self, Routine, agent_in};
use crate::text::slug;
use crate::{Computer, Fault, Result, fail, files, local, runs, text};

/// How many of a constellation run at once without a setting, the original among them.
const USUAL: u64 = 4;

#[derive(Serialize, Deserialize)]
struct Note {
    /// The name of the original constellation.
    constellation: String,
    letter: char,
    /// The process of its run. An update keeps it, and gives the lock back for a moment.
    pid: u32,
}

/// A copy that began. Its run holds the lock as long as this is there.
pub struct Begun {
    pub routine: Routine,
    pub lock: File,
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

/// Whether its run is over: nobody holds its lock, and its process is gone.
fn is_over(computer: &Computer, repo: &str, note: &Note) -> Result<bool> {
    let name = format!("{}.lock", id(repo, &format!("{}-{}", note.constellation, note.letter)));
    if files::lock(computer, &name, false)?.is_none() {
        return Ok(false);
    }
    let words = fs::read(format!("/proc/{}/cmdline", note.pid)).unwrap_or_default();
    Ok(!words.split(|byte| *byte == 0).any(|word| word == b"restless"))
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

/// The routines of a copy, made out of those of its original. Empty when the original is gone.
fn made(computer: &Computer, repo: &str, note: &Note) -> Vec<Routine> {
    let Ok(original) = routines::load(computer, &id(repo, &note.constellation)) else { return Vec::new() };
    let Some(constellation) = original.constellation().map(str::to_string) else { return Vec::new() };
    let letter = note.letter;
    let renamed = |member: &str| {
        let name = agent_in(member);
        format!("{name}-{letter}{}", &member[name.len()..])
    };
    let copy = |routine: &Routine, key: &str, name: &str| {
        let mut table = routine.0.clone();
        let new = format!("{name}-{letter}");
        table.insert("id".into(), id(repo, &new).into());
        table.insert(key.into(), new.into());
        table.insert("of".into(), name.into());
        table.insert("copy".into(), letter.to_string().into());
        table.insert("schedule".into(), "".into());
        Routine(table)
    };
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
        let Some(lock) = files::lock(computer, &format!("{}.lock", id(repo, &format!("{name}-{letter}"))), false)? else {
            continue;
        };
        let note = Note { constellation: name.into(), letter, pid: std::process::id() };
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

/// The run of a copy is over.
pub fn end(computer: &Computer, routine: &Routine) -> Result<()> {
    let repo = routine.repo();
    let Some(letter) = routine.copy().and_then(|letter| letter.chars().next()) else { return Ok(()) };
    let _alone = alone(computer, repo)?;
    let constellation = routine.original().to_string();
    take_away(computer, repo, &Note { constellation, letter, pid: 0 })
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
