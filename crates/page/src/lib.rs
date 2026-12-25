//! The control page's side of this computer: what an agent shows a person, and the code that signs a phone in.
//!
//! An agent shows a picture, a clip or a chart in its session ([`show`]). After the session the runner takes it from there
//! ([`store`]), and trusts nothing that the session wrote. Both sides make their values with the same checks: a
//! [`medium::Medium`] has the type that its bytes earn, and an [`item::Item`] has the words and the numbers that the page takes.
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
pub mod item;
pub mod medium;
pub mod qr;
pub mod seal;
pub mod show;
pub mod store;
pub mod token;
mod words;

/// The folder in a working copy that is the session's own, and the one in it with what the session shows.
const SCRATCH: &str = ".pulsar-run";
const FOLDER: &str = "show";

/// The most files that one session shows. A chart counts as one.
const FILES_MOST: usize = 20;
/// The most bytes of a note, and of a file with the numbers of a chart.
const NOTE_BYTES: u64 = 200_000;

fn sha256(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}
