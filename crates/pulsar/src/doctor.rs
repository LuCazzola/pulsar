//! `pulsar doctor`: one line for each item of an install.
use std::path::Path;

use base::{Computer, Result};
use setup::doctor::{self, Found, Line};

/// Whether nothing failed.
pub fn doctor(computer: &Computer, checkout: &Path, plugin: Option<&Path>) -> Result<bool> {
    let mut failed = Vec::new();
    doctor::look(computer, checkout, plugin, &mut |Line { item, found }| {
        let (word, more) = match found {
            Found::Good(found) => ("pass", found),
            Found::Note(text) => ("note", text),
            Found::Wrong(repair) => {
                failed.push(item.clone());
                ("FAIL", repair)
            }
        };
        let more = if more.is_empty() { more } else { format!(": {more}") };
        computer.tell(format!("{word}  {item}{more}"));
    })?;
    let names = if failed.is_empty() { String::new() } else { format!(": {}", failed.join(", ")) };
    computer.tell(format!("\n{} failed{names}", failed.len()));
    Ok(failed.is_empty())
}
