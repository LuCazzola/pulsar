//! The outside test suite of pulsar.
//!
//! A case makes a [`World`]: a temporary folder with a home, a repository, a GitHub and a coding agent of its own.
//! It starts the program that `PULSAR_BIN` names in it, then looks at the exit code, the output, the files, the
//! requests to GitHub, and what the coding agent saw. No case calls code of pulsar.
pub mod github;
pub mod guards;
pub mod program;
pub mod world;

pub use github::GitHub;
pub use world::{Ran, World, json_file};

/// A [`World`] for one case: `world!()`, or `world!(config)` with another `.skills/pulsar/config.toml`.
#[macro_export]
macro_rules! world {
    () => {
        $crate::world!($crate::world::CONFIG)
    };
    ($config:expr) => {
        $crate::World::new(env!("CARGO_BIN_EXE_stand-in"), $config)
    };
}
