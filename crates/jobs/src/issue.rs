//! The word about a job on its issue: the issue waits for the job, and goes back to where it was when the job ended or needs a
//! look.
use base::text::plain_line;
use base::{Computer, Result, fail};
use github::labels::Labels;
use github::runner::Runner;
use github::writing::quiet;
use jiff::Zoned;

use crate::place::{Nickname, Place};
use crate::store::{Job, State};

/// The states of a `code` agent's own work.
const FROM: [&str; 3] = ["changes-requested", "in-progress", "ready-for-agent"];
/// Of the log, in the comment.
const LINES: usize = 15;
const SIGNS: usize = 1500;

fn comment(github: &Runner, job: &Job, text: &str) -> Result<()> {
    let header = format!("**runner** · job {} · {}", job.id, Zoned::now().strftime("%Y-%m-%d %H:%M"));
    github.comment(job.issue, &format!("{header}\n\n{}\n", text.trim()))
}

/// The issue is blocked by the job, so no session takes it. `pulsar unblock` leaves such an issue alone.
pub fn wait_for(github: &Runner, job: &mut Job) -> Result<()> {
    let (labels, now) = (Labels::noted(&job.labels), github.labels(job.issue)?);
    let has: Vec<&str> = base::lines::WORK_STATES.into_iter().filter(|state| now.contains(&labels.name(state))).collect();
    match has[..] {
        [state] if FROM.contains(&state) => job.was = state.into(),
        _ => {
            let has = if has.is_empty() { "none".into() } else { has.join(", ") };
            return fail(format!("#{} has the work state `{has}`: a job starts from an issue in {}", job.issue, FROM.join(", ")));
        }
    }
    comment(github, job, &format!("Blocked by job {}.\n\nThe runner puts this issue back when it ends.", job.id))?;
    github.move_issue(job.issue, &labels, &now, "blocked")
}

/// Put the issue back to where it was, when it still waits for this job.
pub fn put_back(github: &Runner, job: &Job) -> Result<()> {
    let (labels, now) = (Labels::noted(&job.labels), github.labels(job.issue)?);
    if !job.was.is_empty() && now.contains(&labels.name("blocked")) {
        github.move_issue(job.issue, &labels, &now, &job.was)?;
    }
    Ok(())
}

/// Put the issue back into the queue, and comment.
pub fn tell(computer: &Computer, github: &Runner, job: &Job) -> Result<()> {
    put_back(github, job)?;
    // Everybody reads the issue of a public repository, unless its person said that logs may stand there.
    let public_log = || Nickname::new(&job.place).and_then(|name| Place::read(computer, &name)).is_ok_and(|place| place.public_log());
    let closed = github.is_private()? || public_log();
    comment(github, job, &if closed { whole(job) } else { short(job) })
}

/// For everybody's eyes: nothing here is from the agent, the log or the place.
fn short(job: &Job) -> String {
    let state = if job.state.is_active() { "running, and may be stuck. Stop it or leave it" } else { job.state.name() };
    format!(
        "- **Job:** {0}\n- **State:** {state}\n- **Time:** {1:.1} of {2} hours\n\n`pulsar job show {0}` says more, on the computer that started it.",
        job.id, job.ran, job.hours
    )
}

/// What an agent needs to go on, from the record of the job alone.
fn whole(job: &Job) -> String {
    let note = quiet(&job.note);
    let mut text = vec![
        match job.state {
            State::Done => "The job is done.".into(),
            State::Failed => format!("The job failed: {note}."),
            State::Stopped => format!("The job was stopped: {note}."),
            State::Lost => format!("The job is lost: {note}. It is not started again by itself."),
            _ => format!("The job may be stuck: {note}. It still runs. Look at it, then stop it or leave it."),
        },
        String::new(),
        format!("- **Name:** {}", job.name),
        format!("- **Commit:** {}", job.sha.chars().take(10).collect::<String>()),
        format!("- **Place:** {}", if job.place.is_empty() { "none" } else { &job.place }),
        format!("- **Time:** {:.1} of {} hours", job.ran, job.hours),
    ];
    if job.files > 0 {
        text.push(format!("- **Results:** {} files: `pulsar job result {}`", job.files, job.id));
    }
    text.extend(job.missing.iter().map(|why| format!("- **Not brought:** {}", quiet(why))));
    let log = end_of(&job.tail);
    if !log.is_empty() {
        text.push(format!("\nThe last lines of its log:\n\n```text\n{log}\n```"));
    }
    text.join("\n")
}

/// Two spaces stand before each line of a log: none of them can look like a line that pulsar reads, such as `Blocked by`. And
/// none closes the frame around it.
fn end_of(log: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    let last = lines[lines.len().saturating_sub(LINES)..].join("\n");
    let last: String = last.chars().skip(last.chars().count().saturating_sub(SIGNS)).collect();
    last.replace("```", "'''").lines().map(|line| format!("  {}", plain_line(line))).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_says_nothing_that_pulsar_or_github_obeys() {
        let tail = "Blocked by #1.\n```\n@bob\n/close\n\u{202e}x";
        let job = Job { state: State::Failed, tail: tail.into(), note: "a @bob".into(), missing: vec!["@eve".into()], ..Job::default() };
        let said = whole(&job);
        assert_eq!(said.matches("```").count(), 2, "{said}");
        assert!(github::records::blockers(&said).is_none() && !said.contains('\u{202e}'), "{said}");
        let outside: String = said.split("```").step_by(2).collect();
        assert!(!outside.contains("@bob") && !outside.contains("@eve"), "{outside}");
        let long = Job { tail: "word\n".repeat(400) + &"x".repeat(9000), ..Job::default() };
        assert!(whole(&long).chars().count() < 2000);
    }

    #[test]
    fn everybody_reads_only_the_id_the_state_and_the_time() {
        let secret = |text: &str| format!("SECRET {text}");
        let job = Job {
            id: "j0123abcd".into(),
            state: State::Done,
            name: secret("name"),
            note: secret("note"),
            tail: secret("log"),
            place: secret("place"),
            missing: vec![secret("file")],
            ..Job::default()
        };
        assert!(!short(&job).contains("SECRET") && short(&job).contains("j0123abcd") && short(&job).contains("**State:** done"));
    }
}
