//! `pulsar doctor`: one line for each item of an install.
use std::path::Path;

use base::{Computer, Result, computer, fail};
use setup::doctor::{self, Found, Line, Repair};

/// Whether nothing failed. `repair`: do each repair that pulsar can do alone.
pub fn doctor(computer: &Computer, checkout: &Path, plugin: Option<&Path>, repair: bool) -> Result<bool> {
    if repair && computer::in_session_of_an_agent() {
        return fail("`pulsar doctor --repair` is the owner's; an agent session does not repair an install");
    }
    let (mut failed, mut mendable) = (Vec::new(), Vec::new());
    doctor::look(computer, checkout, plugin, repair, &mut |Line { item, found }| {
        let (word, more) = match found {
            Found::Good(found) => ("pass", found),
            Found::Note(text) => ("note", text),
            Found::Repaired => ("repaired", String::new()),
            Found::Wrong(wrong) => {
                failed.push(item.clone());
                if matches!(wrong, Repair::Pulsar(..)) {
                    mendable.push(item.clone());
                }
                ("FAIL", wrong.words().to_string())
            }
        };
        let more = if more.is_empty() { more } else { format!(": {more}") };
        computer.tell(format!("{word}  {item}{more}"));
    })?;
    let names = if failed.is_empty() { String::new() } else { format!(": {}", failed.join(", ")) };
    computer.tell(format!("\n{} failed{names}", failed.len()));
    if !repair && !mendable.is_empty() {
        computer.tell(format!("`pulsar doctor --repair` repairs: {}", mendable.join(", ")));
    }
    Ok(failed.is_empty())
}
