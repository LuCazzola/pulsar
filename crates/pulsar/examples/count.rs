//! `cargo run -q --example count -p pulsar`: the lines of code, of tests and of comments of each crate, and in total.
//! A folder of crates as the only word counts that one, so an older commit can be counted too.
#[path = "../tests/size/source.rs"]
mod source;

use source::{Count, Source};
use std::path::PathBuf;

fn main() {
    let root = std::env::args_os().nth(1).map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".."), PathBuf::from);
    let mut total = Count::default();
    println!("{:<12}{:>8}{:>8}{:>10}", "crate", "code", "tests", "comments");
    for package in source::crates(&root) {
        let mut sum = Count::default();
        package.sources.iter().map(Source::count).for_each(|count| sum.add(count));
        total.add(sum);
        println!("{:<12}{:>8}{:>8}{:>10}", package.name, sum.code, sum.tests, sum.comments);
    }
    println!("{:<12}{:>8}{:>8}{:>10}", "total", total.code, total.tests, total.comments);
}
