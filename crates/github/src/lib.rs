//! GitHub: the tokens of the agents' app, and what a session and a person read and write there.
//!
//! - [`app`] makes a token for one session, over [`api`]. Only the runner uses it.
//! - [`newapp`] makes that app with the person, and [`app_checks`] says what it lacks.
//! - [`login`] is what a session gets of that token.
//! - Each command of a session or a person asks through [`gh`], with the login of whoever typed it.
//! - What a session may not do itself is a request to the runner: [`asking`].
//! - [`board`] is the whole repository at a look: who works on what, and which open changes touch the same files.
//! - [`branches`] is what a person is shown of the branches of each goal.
//! - [`loops`] runs the tries of a loop on one number, and keeps the better ones.
//! - Each answer is read into a type of [`data`]. One in another form is a fault, and never a yes.
//! - [`runner`] is the runner's own way there. No command of a session has it.
//! - [`download`] brings a file of a release, with no token.
//! - `guard` decides who is trusted. [`trust`] and [`writers`] bring it GitHub's answers. No other module asks it.
//!
//! ## Decisions
//!
//! - **The page that takes the app's key hands on, and decides nothing.** `newapp` in `github` listens on `127.0.0.1`
//!   during this one step. Each answer goes to the one loop that uses the code, so a code is used once. The form is at a
//!   secret address, because it holds the `state`.
//! - **A check of the app has three ends.** It passed, it is wrong with its repair, or GitHub did not say. `app_checks`
//!   gives these as data, and "not known" is never a pass.
pub mod api;
pub mod app;
pub mod app_checks;
pub mod ask;
pub mod asking;
pub mod blocks;
pub mod board;
pub mod branches;
pub mod checks;
pub mod chores;
pub mod collection;
pub mod data;
pub mod download;
pub mod due;
pub mod gh;
pub mod labels;
pub mod lines;
pub mod login;
mod loop_form;
mod loop_tree;
pub mod loops;
pub mod milestones;
pub mod newapp;
pub mod notebook;
pub mod order;
pub mod pushing;
pub mod reading;
pub mod records;
pub mod reply;
pub mod reviews;
pub mod rights;
pub mod runner;
pub mod session;
pub mod struggles;
pub mod takeback;
pub mod trust;
pub mod unblock;
pub mod waiting;
pub mod way;
pub mod writers;
pub mod writing;

pub use gh::{Asks, Gh};
pub use runner::Runner;
pub use session::Session;
pub use trust::Policy;

/// A lock that is let go by name, and not only by the close of its file: a program that another thread starts just now holds
/// the file for a moment too, and the lock with it.
pub(crate) struct Held(pub(crate) std::fs::File);

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.unlock(); // it ends with the program at the latest
    }
}
