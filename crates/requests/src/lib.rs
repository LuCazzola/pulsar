//! What the control page asks of this computer.
//!
//! Who has the page's token can write any file into the state repository, so each one is material of an attacker until it passed
//! three questions:
//!
//! - Who sent it? [`inbox`] asks GitHub's record of pushes, never the request and never the author of a commit.
//! - Is it one of the fixed list, in its exact form? [`shape`] alone makes an [`Act`] of it. No act holds a command, a path, a
//!   trusted person, a protected file, an account or a token.
//! - Was it done already? [`book`] writes each one down before it runs.
//!
//! Then [`acts`] calls the function of the command that a person would type. What a person wrote goes out in [`person`], which
//! also starts the planner for it. [`handle`] is one look at all that waits in one repository, and [`page_look`] is the loop
//! that the timer starts.
//!
//! [`local_request`] is the other way in, for the person at this computer: the same list, read by the same code, done at once.
use std::fmt;

mod acts;
mod book;
mod handle;
mod in_state;
pub mod inbox;
mod local;
mod page_loop;
mod person;
pub mod shape;
mod take_back;

pub use acts::Offer;
pub use handle::{Desk, Handled};
pub use local::local_request;
pub use page::PageLock;
pub use page_loop::page_look;
pub use person::planner_soon;
pub use shape::{Act, Request};

/// Why a request is not done, in words for the person who sent it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct No(pub String);

impl No {
    pub(crate) fn because<T>(why: impl Into<String>) -> Result<T, No> {
        Err(No(why.into()))
    }
}

impl fmt::Display for No {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        to.write_str(&self.0)
    }
}
