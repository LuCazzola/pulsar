//! The stand-in for `gh api` of the crate `github`, built with the tests of this one.
#[path = "../../github/examples/gh-of-github.rs"]
mod gh;

fn main() {
    gh::main();
}
