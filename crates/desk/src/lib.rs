//! What the runner does on GitHub with its own token, and what it looks at there.
//!
//! - [`hands`] is git with that token. Nothing else in this crate reaches a repository on GitHub.
//! - [`locks`] says who works on what, when several computers work on one project.
//! - [`clock`] says for how long this computer sees a thing. No other clock counts.
//! - [`watch`] finds a program that changed the default branch.
pub mod clock;
pub mod hands;
pub mod identity;
pub mod locks;
pub mod watch;

pub use clock::Moment;
pub use hands::Hands;
pub use locks::{Locks, Name, NotTaken};
