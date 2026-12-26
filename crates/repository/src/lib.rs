//! What pulsar puts into a repository and takes out of it.
//!
//! The templates and the hashes of what earlier versions wrote are built in. No write follows a link: a repository can hold
//! one under any name.
pub mod cleanup;
pub mod compare;
mod diff;
pub mod templates;
pub mod workflow;
