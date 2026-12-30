//! The repairs that pulsar does alone, from a closed list. Each one makes only what `pulsar setup` and `pulsar page` made here
//! before, after the person's yes. None weakens a guard, spends money, changes a setting or needs a login.
use std::path::Path;

use base::repository::Clone;
use base::{Computer, Result, fail, routines};
use github::gh::Gh;
use page::publish::{self, Outcome};
use page::setup::Setup;
use run::preflight;

use super::project::AZIMUTH;
use crate::gates::hosted;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// The labels of the work states that are not there.
    Labels,
    /// The milestone for what no other one holds: made, or opened again.
    Milestone,
    /// The state that this computer never wrote to the control page.
    State,
    /// The timer that looks for the page's requests.
    PageTimer,
}

/// Do one act for the repository that `checkout` belongs to.
pub fn repair(computer: &Computer, checkout: &Path, act: Act) -> Result<()> {
    let url = super::address(checkout)?;
    let repo = routines::short_name(computer, &url)?;
    // Only for a repository that is on the page already: no repair connects a new one.
    let on_page = || match Setup::read(computer)?.filter(|setup| setup.shows(&repo)) {
        Some(_) => Ok(()),
        None => fail("the control page is not set up for this repository: run `pulsar page`"),
    };
    match act {
        Act::Labels => {
            let clone = Clone::open(computer, &repo, &url)?;
            let azimuth = clone.has(&format!("{}:{AZIMUTH}", clone.main()));
            hosted::create_labels(&Gh::at(&clone.folder), azimuth)
        }
        Act::Milestone => hosted::create_bucket(&Gh::at(&Clone::open(computer, &repo, &url)?.folder)),
        Act::State => {
            on_page()?;
            preflight::page_is_closed(computer, &repo, &url)?;
            match publish::publish(computer, &repo) {
                Outcome::Written(_) => Ok(()),
                Outcome::Failed(fault) => Err(fault),
                other => fail(format!("nothing is written now: {other}. Try again in a minute")),
            }
        }
        Act::PageTimer => {
            on_page()?;
            page::connect::keep_looking(computer)
        }
    }
}
