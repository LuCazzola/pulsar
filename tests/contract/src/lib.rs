//! The outside test suite of pulsar.
//!
//! A case makes a [`World`]: a temporary folder with a home, a repository, a GitHub and a coding agent of its own.
//! It starts the program that `PULSAR_BIN` names in it, then looks at the exit code, the output, the files, the
//! requests to GitHub, and what the coding agent saw. No case calls code of pulsar.
pub mod earlier;
mod fixed;
pub mod github;
pub mod guards;
pub mod kept;
pub mod page;
pub mod program;
pub mod session;
pub mod stage;
pub mod world;

pub use fixed::{answer, fixed};
pub use github::GitHub;
pub use stage::Stage;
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

/// A [`World`] whose program makes real boxes: ask [`program::box_for`] first. Its folder is in cargo's `target`.
#[macro_export]
macro_rules! world_with_boxes {
    ($config:expr) => {
        $crate::World::with_boxes(env!("CARGO_TARGET_TMPDIR"), env!("CARGO_BIN_EXE_stand-in"), $config)
    };
}
