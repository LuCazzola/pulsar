//! The setup of a repository, up to the person's yes: what the repository says by itself, the answers, the exact plan, and the
//! files that pulsar writes after it.
//!
//! The repository is material of an attacker here. Its files are read, and nothing in them is started. Each word of it
//! that a person sees went through `plain_line` first.
pub mod answers;
pub mod facts;
pub mod files;
mod material;
pub mod plan;
pub mod project;
pub mod protection;
pub mod yes;
