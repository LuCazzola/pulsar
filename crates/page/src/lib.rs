//! The control page's side of this computer: what an agent shows a person, and the code that signs a phone in.
//!
//! An agent shows a picture, a clip or a chart in its session ([`show`]). After the session the runner takes it from there
//! ([`store`]), and trusts nothing that the session wrote. Both sides make their values with the same checks: a
//! [`medium::Medium`] has the type that its bytes earn, and an [`item::Item`] has the words and the numbers that the page takes.
//!
//! The state that the page shows is one JSON file. `known` reads GitHub's part of it, `report` says what came of each task,
//! `state` puts the whole together, and [`publish`] writes it into the private repository of [`statebox`], sealed with the
//! [`secret`] that GitHub never gets. [`connect`] sets all that up.
//!
//! A phone gets a token that opens the state repository and nothing else. [`token`] finds that out. Only a token that passed
//! goes into a [`seal::Link`], which [`qr`] draws.
//!
//! ## Decisions
//!
//! - **What an agent shows is checked twice, by the same code.** `pulsar show` in the session and `Store::collect` in the
//!   runner both make a `Medium` and an `Item`, and nothing else can make them. The runner opens each folder of the session
//!   by its handle, so a link that comes later leads nowhere.
//! - **The token of a phone cannot be printed.** `Token`, `Phone` and `Link` have no `Debug` and no `Display`. Only a token
//!   that passed the check becomes a `Phone`, and a `Link` takes nothing else. Only 403 and 404 say that a permission is
//!   missing. GitHub's limit, a fault of its server and each other answer leave a doubt, and no token passes with one.
pub mod chart;
pub mod connect;
pub mod devices;
mod github_api;
mod goal;
pub mod item;
mod jobs_view;
pub mod keep;
mod known;
pub mod medium;
mod merge_ask;
pub mod messages;
mod order;
pub mod overview;
mod plain;
pub mod publish;
pub mod qr;
mod remote;
mod report;
pub mod seal;
pub mod secret;
pub mod setup;
pub mod show;
pub mod site;
mod standing;
mod state;
pub mod statebox;
pub mod store;
mod times;
pub mod token;
mod week;
mod words;

pub use goal::{Cause, Goal};
pub use jobs_view::facts_of as job_facts;
pub use jobs_view::without_private as job_text;
pub use known::{Age, first_goal, note_question, open_questions};
pub use order::{acted_back, order};
pub use publish::{PageLock, PageLoop, Work};
pub use state::{available, here as state_here, shown_talks};

/// The folder in a working copy that is the session's own, and the one in it with what the session shows.
const SCRATCH: &str = ".pulsar-run";
const FOLDER: &str = "show";

/// The most files that one session shows. A chart counts as one.
const FILES_MOST: usize = 20;
/// The most bytes of a note, and of a file with the numbers of a chart.
const NOTE_BYTES: u64 = 200_000;
