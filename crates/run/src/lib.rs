//! A constellation from its start to its end, and what holds it back.
//!
//! - [`passes`] runs its agents in their order, after [`preflight`] found nothing against it.
//! - [`one`] is one session, from the fresh copy to its record. Meanwhile [`beside`] keeps its login and answers its requests.
//! - [`stop`], [`spend`] and [`disk`] are a person's stop, the budget and the disk.
//!
//! Each answer that lets a session start is an `Ok`. A reason against it is a fault, and so is a file that cannot be read: no
//! caller can take one for "nothing is in the way".
mod beside;
pub mod disk;
pub mod one;
pub mod passes;
pub mod preflight;
mod prompt;
pub mod spend;
pub mod stop;
