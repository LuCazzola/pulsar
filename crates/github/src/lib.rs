//! GitHub: the tokens of the agents' app, and what a session and a person read and write there.
//!
//! - [`app`] makes a token for one session, over [`api`]. Only the runner uses it.
//! - [`newapp`] makes that app with the person, and [`app_checks`] says what it lacks.
//! - [`login`] is what a session gets of that token.
//! - Each command of a session or a person asks through [`gh`], with the login of whoever typed it.
//! - What a session may not do itself is a request to the runner: [`asking`].
//! - Each answer is read into a type of [`data`]. One in another form is a fault, and never a yes.
//! - [`runner`] is the runner's own way there. No command of a session has it.
//! - `guard` decides who is trusted. [`trust`] and [`writers`] bring it GitHub's answers. No other module asks it.
pub mod api;
pub mod app;
pub mod app_checks;
pub mod ask;
pub mod asking;
pub mod blocks;
pub mod collection;
pub mod data;
pub mod gh;
pub mod labels;
pub mod lines;
pub mod login;
pub mod milestones;
pub mod newapp;
pub mod notebook;
pub mod pushing;
pub mod reading;
pub mod records;
pub mod reply;
pub mod reviews;
pub mod rights;
pub mod runner;
pub mod session;
pub mod trust;
pub mod unblock;
pub mod waiting;
pub mod writers;
pub mod writing;

pub use gh::{Asks, Gh};
pub use runner::Runner;
pub use session::Session;
pub use trust::Policy;
