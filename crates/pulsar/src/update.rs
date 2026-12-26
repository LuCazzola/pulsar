//! What a person sees of an update: the second half of `pulsar update`, `pulsar compare` and `pulsar setup clean`.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use base::text::plain_line;
use base::{Computer, Fault, Result, fail, files, routines};
use clap::Args;
use repository::cleanup::{self, Cleanup, SINCE};
use repository::compare::{Installed, State, VERSION};
use repository::workflow::{self, Brought};

use crate::terminal::says_yes;

/// A choice on a safety setting that a release asks of the person. Until the person says yes, the stricter value holds.
struct Choice {
    name: &'static str,
    question: &'static str,
    /// What holds without a yes.
    stricter: &'static str,
}

/// No release asks one yet.
const CHOICES: &[Choice] = &[];

/// Ask each choice that has no answer on this computer. Without a terminal it waits, and nothing is noted.
fn settle(computer: &Computer, choices: &[Choice], ask: Option<&dyn Fn(&str) -> bool>) -> Result<()> {
    let file = computer.state.join("choices.json");
    let mut answers = files::object(&file)?.unwrap_or_default();
    for choice in choices.iter().filter(|choice| !answers.contains_key(choice.name)).collect::<Vec<_>>() {
        let Some(ask) = ask else {
            let (question, stricter) = (choice.question, choice.stricter);
            computer.tell(format!("waits for you: {question} Until you say yes, {stricter}. `pulsar update` in a terminal asks you"));
            continue;
        };
        answers.insert(choice.name.into(), ask(choice.question).into());
        files::write_whole(&file, &format!("{}\n", serde_json::Value::Object(answers.clone())))?;
    }
    Ok(())
}

/// The second half of `pulsar update`, by the new program: the person's choices, and the workflow of each linked repository.
pub fn after(computer: &Computer) -> Result<()> {
    let ask: &dyn Fn(&str) -> bool = &says_yes;
    settle(computer, CHOICES, crate::at_terminal().then_some(ask))?;
    let linked: BTreeMap<String, String> =
        routines::all(computer).iter().map(|routine| (routine.repo().to_string(), routine.text("url").to_string())).collect();
    let mut missed = false;
    for (repo, url) in linked {
        match workflow::bring(computer, &repo, &url) {
            Ok(Brought::Same) => {}
            Ok(Brought::Opened(address)) => computer.tell(format!("{repo}: merge this to take the new workflow: {address}")),
            Ok(Brought::Waits(address)) => computer.tell(format!("{repo}: the new workflow waits for your merge: {address}")),
            Ok(Brought::Left(why)) => computer.tell(format!("{repo}: {}", plain_line(&why))),
            Err(fault) => {
                missed = true;
                computer.warn(format!("{repo}: its workflow was not looked at: {fault}"));
            }
        }
    }
    if missed {
        return fail("run `pulsar update` again for the repositories above");
    }
    Ok(())
}

#[derive(Args)]
pub struct Compare {
    #[arg(default_value = ".")]
    repo: PathBuf,
    #[command(flatten)]
    act: Act,
}

/// One of these, or the report.
#[derive(Args)]
#[group(multiple = false)]
struct Act {
    /// The report, for another program
    #[arg(long)]
    json: bool,
    /// The installed file against its template
    #[arg(long, value_name = "PATH")]
    diff: Option<String>,
    /// Replace installed files with their templates
    #[arg(long, value_name = "PATH", num_args = 1..)]
    apply: Option<Vec<String>>,
    /// Take out what the program has itself now (from before 0.3.19), in this checkout
    #[arg(long)]
    clean: bool,
    /// Record this version in the repository's config.toml
    #[arg(long)]
    stamp: bool,
}

pub fn compare(computer: &Computer, Compare { repo, act }: &Compare) -> Result<()> {
    let here = Installed::at(repo)?;
    if let Some(name) = &act.diff {
        here.diff(name)?.lines().for_each(|line| computer.tell(plain_line(line)));
    } else if let Some(names) = &act.apply {
        for name in names {
            computer.tell(format!("replaced {}", here.apply(name)?));
        }
    } else if act.clean {
        let notes = match routines::address_in(here.root()) {
            Some(url) => cleanup::notes_taken(computer, &routines::short_name(computer, &url)?)?,
            None => Vec::new(),
        };
        let lines = cleanup::clean(here.root(), &notes)?;
        computer.tell(if lines.is_empty() { "nothing to take out".into() } else { lines.join("\n") });
    } else if act.stamp {
        here.stamp()?;
        computer.tell(format!("{}: version = \"{VERSION}\"", base::repository::CONFIG));
    } else if act.json {
        let text = serde_json::to_string_pretty(&here.report()?).map_err(|error| Fault::new(error.to_string()))?;
        computer.tell(text);
    } else {
        let mut report = here.report()?;
        computer.tell(format!("installed: {}    pulsar: {}", report.installed.as_deref().unwrap_or("no version recorded"), report.plugin));
        report.files.sort_by_key(|one| (one.state == State::Same, one.state.name(), one.path.clone()));
        report.files.iter().for_each(|one| computer.tell(format!("{:8} {}", one.state.name(), plain_line(&one.path))));
        if !report.keys.is_empty() {
            computer.tell(format!("\nkeys the template has and {} lacks:\n  {}", base::repository::CONFIG, report.keys.join("\n  ")));
        }
    }
    Ok(())
}

pub fn clean(computer: &Computer, folder: &Path) -> Result<()> {
    if base::computer::in_session_of_an_agent() {
        return fail("`pulsar setup` is the owner's; an agent session does not run it");
    }
    let Some(cleanup) = Cleanup::of(computer, folder)? else {
        computer.tell("nothing is left of an older pulsar");
        return Ok(());
    };
    let lines: Vec<String> = cleanup.lines.iter().map(|line| format!("- {line}")).collect();
    computer.tell(format!("This goes to GitHub, on the branch `{}`:\n\n{}\n", cleanup.branch(), lines.join("\n")));
    if !cleanup.waiting.is_empty() {
        let waiting = cleanup.waiting.join(", ");
        computer.tell(format!("Not in it, because you did not say yes to the text yet (`pulsar accept`): {waiting}\n"));
    }
    if !crate::at_terminal() {
        return fail("nothing was pushed: a person says yes to this. Run `pulsar setup clean` in a terminal");
    }
    if !says_yes("Push it, and open the pull request?") {
        return fail("nothing was pushed");
    }
    let address = cleanup.open()?;
    computer.tell(format!("read this pull request, and merge it when everybody here has pulsar {SINCE} or later: {address}"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use base::systemd::Systemd;

    use super::*;

    #[test]
    fn a_new_choice_is_asked_in_a_terminal_once_and_waits_without_one() {
        let folder = tempfile::tempdir().expect("a folder");
        let timer = Systemd { units: folder.path().join("units"), live: false };
        let here = Computer::at(folder.path(), folder.path().join("state"), folder.path().join("config"), timer, vec![]);
        let invented = [Choice { name: "invented", question: "Open it?", stricter: "it stays closed" }];
        let (asked, file) = (Cell::new(0), here.state.join("choices.json"));
        settle(&here, &invented, None).expect("it waits");
        assert!(!file.exists(), "without a terminal nothing is noted, so the stricter value holds");
        let yes = |_: &str| {
            asked.set(asked.get() + 1);
            true
        };
        for _ in 0..2 {
            settle(&here, &invented, Some(&yes)).expect("it is asked");
        }
        assert_eq!((asked.get(), files::object(&file).expect("the file").expect("answers")["invented"].as_bool()), (1, Some(true)));
    }
}
