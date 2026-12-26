//! What the runner does on GitHub with its own token, and what it looks at there.
//!
//! - [`hands`] is git with that token. Nothing else in this crate reaches a repository on GitHub.
//! - [`desk`] serves one session: it reads each of its requests, does it or says why not, and gives the signs of its locks.
//!   [`request`] says what a request can be, `code`, `review` and `job` do them, and [`commits`] reads what a branch brings.
//! - [`after`] is what the runner does after a pass by itself.
//! - [`locks`] says who works on what, when several computers work on one project.
//! - [`clock`] says for how long this computer sees a thing. No other clock counts.
//! - [`watch`] finds a program that changed the default branch.
pub mod after;
pub mod clock;
mod code;
pub mod commits;
pub mod desk;
pub mod hands;
pub mod identity;
mod job;
pub mod locks;
pub mod project;
pub mod request;
mod review;
pub mod watch;

pub use clock::Moment;
pub use desk::Desk;
pub use hands::Hands;
pub use locks::{Locks, Name, NotTaken};
pub use project::Project;
