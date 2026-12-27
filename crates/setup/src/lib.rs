//! The setup of a repository, whole in [`link`]. Up to the person's yes: what the repository says by itself, the answers, the exact plan, and the
//! files that pulsar writes after it. After the yes: the [`gates`]. And the install of a repository on this computer: [`doctor`] says whether it is whole, and
//! what repairs it. [`account`] reads and changes the account of its sessions.
//!
//! The repository is material of an attacker here. Its files are read, and nothing in them is started. Each word of it
//! that a person sees went through `plain_line` first.
pub mod accept;
pub mod account;
pub mod answers;
pub mod doctor;
pub mod facts;
pub mod files;
pub mod find;
pub mod gates;
pub mod link;
mod material;
pub mod plan;
pub mod project;
pub mod protection;
pub mod record;
pub mod remove;
pub mod yes;

/// What an agent's session hears when it asks for a setup.
pub const OWNERS: &str = "`pulsar setup` is the owner's; an agent session does not run it";
