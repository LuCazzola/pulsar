//! What holds a run back or ends it: a person's stop, the budget and the disk.
//!
//! Each answer that lets a session start is an `Ok`. A reason against it is a fault, and so is a file that cannot be read: no
//! caller can take one for "nothing is in the way".
pub mod disk;
pub mod spend;
pub mod stop;
