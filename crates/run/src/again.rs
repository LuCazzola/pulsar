//! Where a session works: in a fresh copy, or in that of a session that was cut, with its conversation. After it the runner
//! notes a cut one for the next run, or takes away what a finished one left.
use std::fs;
use std::path::Path;

use base::repository::Clone;
use base::runs::How;
use base::{Computer, Fault, Result, Routine, fail, files};
use desk::hands::Hands;
use desk::locks::Locks;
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
) -> Result<(Option<GoesOn>, Option<String>)> {
    let taken = || Cut::kept(computer, routine.id())?.map(|cut| take_up(computer, routine, cut, clone, protected)).transpose();
    match taken() {
        Ok(goes_on) => Ok((goes_on, None)),
        Err(why) => {
            files::remove(&Cut::file(computer, routine.id()))?;
            computer.warn(format!("{}: the cut session is not taken up again, a new one starts: {why}", routine.id()));
            Ok((None, Some(why.to_string())))
        }
    }
}

fn take_up(computer: &Computer, routine: &Routine, cut: Cut, clone: &Clone, protected: &[String]) -> Result<GoesOn> {
    let mut held = false;
    let goes_on = cut.take_up(routine.text("harness"), clone, protected, |had| {
        held = !had.is_empty();
        let names = had.iter().map(|(name, sign)| Some((name.parse().ok()?, sign.as_str()?.to_string()))).collect::<Option<_>>();
        let (Some(names), Ok(mut locks)) = (names, Locks::of(computer, routine.repo(), routine.id())) else { return true };
        let hands = || Hands::open(computer, routine.repo(), routine.text("url"));
        let still = locks.still(names, hands);
        let _ = locks.free(hands); // one that stays is over after its time
        still
    })?;
    // Until the run gives new signs of a lock (#37), another computer could take the issue while this session works on it.
    if held { fail("it held a lock, and this pulsar cannot hold one during a session yet") } else { Ok(goes_on) }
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

    /// The session ended so. `lost` says that its conversation cannot be taken up again. The answer is the names of the large
    /// folders that went.
    pub fn end(self, computer: &Computer, routine: &Routine, how: How, lost: bool) -> Result<Vec<String>> {
        let _ = fs::remove_dir_all(self.around()?.join(CACHE)); // it is made again
        if matches!(how, How::Error | How::Timeout | How::Cut) && !lost {
            let cut = match self {
                Work::New { copy, conversation } => Cut::first(&copy, &conversation, base::Table::new(), routine.text("harness")),
                Work::Again(goes_on) => goes_on.cut_again(base::Table::new()),
            };
            return cut.keep(computer, routine.id()).map(|()| Vec::new());
        }
        files::remove(&Cut::file(computer, routine.id()))?;
        drop_big_folders(self.copy())
    }
}
