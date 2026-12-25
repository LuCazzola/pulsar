//! `pulsar show`, in an agent's session: it copies a picture, a clip or a chart into the session's own folder. It runs in the
//! sandbox of the session, so its checks help the agent and hold nobody back. [`crate::store`] checks all of it again.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use base::text::{json, plain_text};
use base::{Fault, Result, fail, files, github};
use guard::note::Note;
use guard::trust::{Account, Policy};
use guard::writing::mention;
use rustix::fs::CWD;

use crate::chart::Chart;
use crate::item::{Item, What};
use crate::medium::{FILE_BYTES, Medium, read_plain};
use crate::{FILES_MOST, FOLDER, NOTE_BYTES, SCRATCH};

/// What the agent asked for. A path counts from the folder in which it stands.
pub struct Wish<'a> {
    pub file: Option<&'a Path>,
    pub before: Option<&'a Path>,
    pub chart: Option<&'a Path>,
    pub title: &'a str,
    pub text: &'a str,
    pub task: u64,
}

/// Show it with its task. `work` is the working copy of the session.
pub fn show(work: &Path, wish: &Wish) -> Result<()> {
    let media = [wish.before, wish.file].into_iter().flatten().map(|given| {
        let called = given.display().to_string();
        Medium::of(read_plain(CWD, &in_project(given, work)?, FILE_BYTES)?, &called)
    });
    let media: Vec<Medium> = media.collect::<Result<_>>()?;
    let what = match (&media[..], wish.file, wish.chart) {
        ([file], Some(_), None) => What::File(file.name().clone()),
        ([before, after], Some(_), None) => What::Compare { before: before.name().clone(), after: after.name().clone() },
        ([], None, Some(given)) => {
            let bytes = read_plain(CWD, &in_project(given, work)?, NOTE_BYTES)?;
            What::Chart(Chart::of_agent(&bytes, &given.display().to_string())?)
        }
        (_, None, Some(_)) => return fail("--before goes with a picture: a chart shows the two as two series"),
        _ => return fail("give one file, or --chart with a file of numbers"),
    };
    let (title, text) = (plain_text(wish.title), plain_text(wish.text));
    if let Some(why) = mention(&format!("{title} {text}")) {
        return fail(why);
    }
    let item = Item::new(wish.task, title, text, what)?;
    let (folder, id) = (work.join(SCRATCH).join(FOLDER), item.id());
    let shown = shown_here(&folder);
    if shown.iter().any(|(known, _)| *known == id) {
        return Ok(());
    }
    if shown.iter().map(|(_, item)| item.what().counts()).sum::<usize>() + item.what().counts() > FILES_MOST {
        return fail(format!("this run has shown {FILES_MOST} files, the most there can be"));
    }
    is_of_somebody_trusted(work, wish.task)?;
    for medium in &media {
        files::write_bytes(&folder.join(medium.name().to_string()), medium.bytes())?;
    }
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_err(|_| Fault::new("the clock is before 1970"))?;
    files::write_whole(&folder.join(format!("{}-{id}.json", now.as_nanos())), &json(&item))
}

/// The real path of a file that an agent names, inside its working copy.
fn in_project(given: &Path, work: &Path) -> Result<PathBuf> {
    let real = |path: &Path| path.canonicalize().map_err(|error| Fault::at(path, error));
    let path = real(given)?;
    if !path.starts_with(real(work)?) {
        return fail(format!("{} is outside the working copy: only a file of this project is shown", given.display()));
    }
    Ok(path)
}

/// What this working copy holds already, with the id of each.
fn shown_here(folder: &Path) -> Vec<(String, Item)> {
    let read = |note: PathBuf| {
        let (_, id) = note.file_stem()?.to_str()?.split_once('-')?;
        let mut table = serde_json::from_slice::<base::Table>(&fs::read(&note).ok()?).ok()?;
        table.remove("asked"); // `pulsar ask` puts it there
        Some((id.to_string(), Item::read(&table).ok()?))
    };
    files::with_ending(folder, "json").into_iter().filter_map(read).collect()
}

/// GitHub is asked about the repository in the runner's note, so no git setting of the session names another one.
fn is_of_somebody_trusted(work: &Path, task: u64) -> Result<()> {
    let note = Note::of(work).map_err(|why| Fault::new(why.to_string()))?;
    let ask = |path: &str| github::ask(work, &format!("repos/{}{path}", note.repository));
    let about = ask(&format!("/issues/{task}"))?;
    let policy = Policy::of(&note, Account::of(&ask("")?["owner"]));
    if policy.standing(&Account::of(&about["user"])).is_none() {
        return fail(format!("#{task} was opened by somebody who is not trusted"));
    }
    Ok(())
}
