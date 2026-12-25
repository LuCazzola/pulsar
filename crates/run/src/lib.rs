//! A constellation from its start to its end, and what holds it back.
//!
//! - [`passes`] runs its agents in their order, after [`preflight`] found nothing against it. [`waiting`] says which of its lines
//!   have work, and [`after`] brings its approved work in. [`restless`] repeats such a pass for hours, and [`review`] starts the
//!   reviewer alone.
//! - [`one`] is one session, from the fresh copy to its record. Meanwhile [`beside`] keeps its login, and the desk of `desk` serves
//!   it. Nothing else starts a desk.
//! - [`stop`], [`spend`] and [`disk`] are a person's stop, the budget and the disk.
//!
//! Each answer that lets a session start is an `Ok`. A reason against it is a fault, and so is a file that cannot be read: no
//! caller can take one for "nothing is in the way".
pub mod after;
pub mod beside;
pub mod disk;
pub mod one;
pub mod passes;
pub mod preflight;
mod prompt;
pub mod restless;
pub mod review;
pub mod spend;
pub mod stop;
pub mod waiting;
