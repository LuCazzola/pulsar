//! `pulsar compare` and `pulsar setup clean`: what a person sees of an update of a repository.
use std::path::{Path, PathBuf};

use base::text::plain_line;
use base::{Computer, Fault, Result, fail, routines};
use clap::Args;
use repository::cleanup::{self, Cleanup, SINCE};
use repository::compare::{Installed, State, VERSION};

use crate::terminal::says_yes;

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
