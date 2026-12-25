//! A long command in a closed box, here, on another computer or on a cluster.
//!
//! A [`Place`](place::Place) is the person's file, read strictly. A [`Way`](reach::Way) is the one line there, on which only
//! the text of `far.sh` runs. [`There`](there::There) asks a place and remembers what it said, and gives out no private word.
//! A job goes there only with a [`Cleared`](there::Cleared), which nothing but the test of the box brings about.
//! [`step`] takes one job from its start to its end, and [`watcher`] does it for all of them. [`issue`] is the word on GitHub.
//! What a session asks for becomes a [`Wanted`](asked::Wanted) first, which has no field for an option of `ssh`, `sbatch` or a box.
//!
//! Files, folders and answers keep the form of pulsar 0.3.22, so its watcher can take each job on.
pub mod asked;
pub mod choose;
mod issue;
mod launcher;
pub mod names;
pub mod place;
pub mod reach;
pub mod results;
pub mod step;
pub mod store;
pub mod there;
pub mod trial;
pub mod view;
pub mod watcher;
