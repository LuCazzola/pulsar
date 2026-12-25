//! Where a session works: in a fresh copy, or in that of a session that was cut, with its conversation. After it the runner
//! notes a cut one for the next run, or takes away what a finished one left.
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use base::repository::Clone;
use base::runs::How;
use base::{Computer, Fault, Result, Routine, Table, files};
use desk::{Hands, Locks, Name};
use github::asking::new_name;
use session::WorkingCopy;
use session::agent::Conversation;
use session::cut::{Cut, GoesOn};
use session::reach::CACHE;

use crate::disk::drop_big_folders;

pub(crate) enum Work {
    New { copy: WorkingCopy, conversation: String },
    Again(GoesOn),
}

/// The cut session of a routine, when it may go on, or why a new one starts. Both are None when none was cut. The note of one
/// that may not go on is gone after this.
pub(crate) fn cut_one(
    computer: &Computer,
    routine: &Routine,
    clone: &Clone,
    protected: &[String],
    locks: &mut Locks,
) -> Result<(Option<GoesOn>, Option<String>)> {
    let mut taken = || Cut::kept(computer, routine.id())?.map(|cut| take_up(computer, routine, cut, clone, protected, locks)).transpose();
    match taken() {
        Ok(goes_on) => Ok((goes_on, None)),
        Err(why) => {
            files::remove(&Cut::file(computer, routine.id()))?;
            computer.warn(format!("{}: the cut session is not taken up again, a new one starts: {why}", routine.id()));
            Ok((None, Some(why.to_string())))
        }
    }
}

/// The locks of the note get new signs in `locks`, which then has them for the session.
fn take_up(computer: &Computer, routine: &Routine, cut: Cut, clone: &Clone, protected: &[String], locks: &mut Locks) -> Result<GoesOn> {
    cut.take_up(routine.text("harness"), clone, protected, |had| {
        let names = had.iter().map(|(name, sign)| Some((name.parse().ok()?, sign.as_str()?.to_string()))).collect::<Option<_>>();
        names.is_some_and(|names| locks.still(names, || Hands::open(computer, routine.repo(), routine.text("url"))))
    })
}

/// The locks as the note of a cut session has them.
pub(crate) fn noted(locks: &BTreeMap<Name, String>) -> Table {
    locks.iter().map(|(name, sign)| (name.to_string(), sign.as_str().into())).collect()
}

/// Whether a session that ended so was cut, so that the next run goes on with it. `lost` says that its conversation cannot be
/// taken up again.
pub(crate) fn is_cut(how: How, lost: bool) -> bool {
    matches!(how, How::Error | How::Timeout | How::Cut) && !lost
}

impl Work {
    pub fn new(copy: WorkingCopy) -> Result<Work> {
        Ok(Work::New { copy, conversation: new_name()? })
    }

    pub fn copy(&self) -> &WorkingCopy {
        match self {
            Work::New { copy, .. } => copy,
            Work::Again(goes_on) => goes_on.copy(),
        }
    }

    pub fn goes_on(&self) -> bool {
        matches!(self, Work::Again(_))
    }

    pub fn conversation(&self) -> Conversation {
        match self {
            Work::New { conversation, .. } => Conversation::New(conversation.clone()),
            Work::Again(goes_on) => goes_on.conversation(),
        }
    }

    /// The folder around the copy, with all that belongs to the session and that it cannot write.
    pub fn around(&self) -> Result<&Path> {
        let copy = self.copy().folder();
        copy.parent().ok_or_else(|| Fault::at(copy, "has no folder above it"))
    }

    /// The session is over. `cut` has the locks of one that was cut, and is None for one that the next run does not take up. The
    /// answer is the names of the large folders that went.
    pub fn end(self, computer: &Computer, routine: &Routine, cut: Option<Table>) -> Result<Vec<String>> {
        let _ = fs::remove_dir_all(self.around()?.join(CACHE)); // it is made again
        if let Some(locks) = cut {
            let cut = match self {
                Work::New { copy, conversation } => Cut::first(&copy, &conversation, locks, routine.text("harness")),
                Work::Again(goes_on) => goes_on.cut_again(locks),
            };
            return cut.keep(computer, routine.id()).map(|()| Vec::new());
        }
        files::remove(&Cut::file(computer, routine.id()))?;
        drop_big_folders(self.copy())
    }
}
