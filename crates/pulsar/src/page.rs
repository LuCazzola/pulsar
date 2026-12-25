//! The commands of the control page.
use std::path::PathBuf;

use base::{Computer, Fault, Result, computer, fail};
use clap::Args;
use page::publish::{self, Outcome};
use page::show::{self, Wish};

/// One for each task: the control page shows the last one. A question that you ask later on the same issue carries it too.
#[derive(Args)]
pub struct Show {
    /// png, jpg, webp, gif, mp4 or webm, from the working copy, 8 MB at most
    file: Option<PathBuf>,
    /// The same picture before the change
    #[arg(long, value_name = "FILE")]
    before: Option<PathBuf>,
    /// Numbers that the page draws: {"type": "line" or "bar", "unit": "s", "x": ["Mon", "Tue"], "series": [{"name": "a", "values": [1, 2], "main": true}]}
    #[arg(long, value_name = "FILE")]
    chart: Option<PathBuf>,
    /// 10 words at most
    #[arg(long)]
    title: String,
    /// One plain sentence: what the person sees in it
    #[arg(long)]
    text: String,
    /// The issue
    #[arg(long, value_name = "N")]
    task: u64,
}

pub fn show(computer: &Computer, asked: &Show) -> Result<()> {
    let Some(note) = computer::variable("PULSAR_SESSION").map(PathBuf::from) else {
        return fail("`pulsar show` works in an agent session, and this is not one");
    };
    let wish = Wish {
        file: asked.file.as_deref(),
        before: asked.before.as_deref(),
        chart: asked.chart.as_deref(),
        title: &asked.title,
        text: &asked.text,
        task: asked.task,
    };
    show::show(&note.with_file_name("work"), &wish).map_err(|why| Fault::new(format!("nothing is shown: {}", why.first_line())))?;
    computer.tell(format!("it goes on the page with #{} after this session. The page shows the last one of each task", asked.task));
    Ok(())
}

/// Returns whether nothing failed.
pub fn publish(computer: &Computer, repo: &str) -> bool {
    let outcome = publish::publish(computer, repo);
    computer.tell(format!("{repo}: state {outcome}"));
    !matches!(outcome, Outcome::Failed(_))
}
