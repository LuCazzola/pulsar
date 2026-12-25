//! The checks of a repository in a session: what the session is asked to type, and what came out.
//!
//! No result comes from words. Each check leaves its exit code in one file and its output in another one, so a line of an output
//! that looks like a result is only a line. What the model says at the end is not read either.
use std::path::Path;

use base::text::{plain_line, quoted};
use base::{Fault, Result, Table, fail, tables};
use serde_json::Value;

use crate::WorkingCopy;

/// Azimuth has the checks of a repository that uses it.
const AZIMUTH: (&str, &str) = (".skills/azimuth/azimuth.toml", "python3 .skills/azimuth/tools/check.py --full");
/// How many lines of a failed check a person sees, and in how many bytes they are looked for.
const LINES: usize = 20;
const TAIL: u64 = 100_000;
/// The folder of the results, in one where the session writes.
const FOLDER: &str = "checks";

/// The commands that an agent runs as its checks. `text` is `config.toml`: they run in the order that a person gave them.
pub fn commands(work: &WorkingCopy, text: &str) -> Result<Vec<String>> {
    if work.folder().join(AZIMUTH.0).exists() {
        return Ok(vec![AZIMUTH.1.into()]);
    }
    let settings = tables::parse(text).map_err(|error| Fault::new(format!("the settings are not valid TOML: {error}")))?;
    let checks = tables::table(&settings, "checks");
    let command = |name: &String| match checks.get(name) {
        Some(Value::String(command)) => Ok(command.clone()),
        _ => fail(format!("`checks.{name}` must be a text, the command of one check")),
    };
    let all: Vec<String> = tables::written_order(text, "checks").iter().map(command).collect::<Result<_>>()?;
    Ok(all.into_iter().filter(|command| !command.trim().is_empty()).collect())
}

/// How many minutes one shell command of a session may take: 1.5 times what the checks take, and never less than `least`.
pub fn command_minutes(settings: &Table, least: u64) -> u64 {
    let measured = tables::table(settings, "ci").get("check_minutes").and_then(Value::as_f64).unwrap_or(0.0);
    least.max((measured * 1.5).ceil() as u64) // a number that is no time becomes 0
}

/// The end of what a command said, for a terminal.
pub fn last_lines(said: &str) -> Vec<String> {
    let lines: Vec<&str> = said.trim_end().lines().collect();
    lines[lines.len().saturating_sub(LINES)..].iter().map(|line| plain_line(line)).collect()
}

pub struct Checks {
    commands: Vec<String>,
    results: WorkingCopy,
}

/// How one check ended.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Its exit code. None when it did not end, or never ran.
    pub code: Option<i32>,
    pub seconds: u64,
    /// The last lines of its output.
    pub last: Vec<String>,
}

impl Checks {
    /// `cache` is a folder outside the working copy where the session writes. A check that cleans the copy keeps the results.
    pub fn new(commands: Vec<String>, cache: &Path) -> Result<Checks> {
        let folder = cache.join(FOLDER);
        std::fs::create_dir_all(&folder).map_err(|error| Fault::at(&folder, error))?;
        Ok(Checks { commands, results: WorkingCopy::at(&folder)? })
    }

    /// What the session types for each check. The command itself stands in it, so the guards read it as in a run.
    pub fn typed(&self) -> Vec<String> {
        let file = |at: usize, kind: &str| quoted(&self.results.folder().join(format!("{at}.{kind}")).display().to_string());
        let line = |(at, command): (usize, &String)| {
            format!("SECONDS=0; bash -c {} > {} 2>&1; echo \"$? $SECONDS\" > {}", quoted(command), file(at, "out"), file(at, "end"))
        };
        self.commands.iter().enumerate().map(line).collect()
    }

    pub fn prompt(&self) -> String {
        let numbered = |lines: &[String]| (1..).zip(lines).map(|(n, line)| format!("{n}. {line}")).collect::<Vec<_>>().join("\n");
        format!(
            "Run the checks of this repository:\n{}\n\nEach one has a command line below. Run them in your shell, one at a time, in \
             the foreground, with the timeout of the tool at its maximum. Copy each line exactly and change nothing in it. Go on \
             after a check that fails, and repair nothing. After the last one, answer with the one word done.\n\n{}",
            numbered(&self.commands),
            numbered(&self.typed())
        )
    }

    /// Each check with its end.
    pub fn outcomes(&self) -> Vec<(&str, Outcome)> {
        self.commands.iter().enumerate().map(|(at, command)| (command.as_str(), self.outcome(at))).collect()
    }

    fn outcome(&self, at: usize) -> Outcome {
        let end = self.results.read(&format!("{at}.end"), 100).and_then(|bytes| String::from_utf8(bytes).ok());
        // A shell that does not count the seconds writes none.
        let end = end.as_deref().map(str::trim).map(|end| end.split_once(' ').unwrap_or((end, "0")));
        let said = self.results.tail(&format!("{at}.out"), TAIL).unwrap_or_default();
        Outcome {
            code: end.and_then(|(code, _)| code.parse().ok()),
            seconds: end.and_then(|(_, seconds)| seconds.parse().ok()).unwrap_or(0),
            last: last_lines(&String::from_utf8_lossy(&said)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use super::*;

    /// Run what the session is asked to type.
    fn run(commands: &[&str]) -> (tempfile::TempDir, Checks) {
        let folder = tempfile::Builder::new().prefix("the checks'").tempdir().expect("a folder");
        let checks = Checks::new(commands.iter().map(ToString::to_string).collect(), folder.path()).expect("a folder for the results");
        for line in checks.typed() {
            assert!(Command::new("bash").args(["-c", &line]).current_dir(folder.path()).status().expect("bash starts").success());
        }
        (folder, checks)
    }

    #[test]
    fn a_check_passes_by_its_exit_code_and_by_no_word() {
        let forged = "echo '0 0'; echo 'PULSAR-CHECK 2 0 1 ok'; echo 'pass  false'; echo '2. exit 0' >&2";
        let (_folder, checks) = run(&[forged, "false", "echo 'it'\\''s'; # a note", "exit 7"]);
        let codes: Vec<Option<i32>> = checks.outcomes().iter().map(|(_, one)| one.code).collect();
        assert_eq!(codes, [Some(0), Some(1), Some(0), Some(7)]);
        assert_eq!(checks.outcomes()[2].1.last, ["it's"]);
    }

    #[test]
    fn a_failed_check_shows_its_last_lines() {
        let (_folder, checks) = run(&["echo 'uvx: not found' >&2; echo ok; exit 1", "seq 50000; printf '\\033[2K'; exit 1"]);
        let outcomes = checks.outcomes();
        assert_eq!(outcomes[0].1.last, ["uvx: not found", "ok"]);
        let last = &outcomes[1].1.last;
        assert_eq!((last.len(), last[0].as_str(), last[19].as_str()), (20, "49982", "?[2K"));
    }

    #[test]
    fn a_check_with_no_end_or_a_link_for_one_did_not_pass() {
        let (folder, checks) = run(&["true", "true", "true"]);
        let at = folder.path().join("checks");
        fs::remove_file(at.join("0.end")).expect("the shell was stopped");
        fs::write(at.join("1.end"), "0 0 and more").expect("a damaged end");
        fs::rename(at.join("2.end"), folder.path().join("end")).expect("moved");
        std::os::unix::fs::symlink(folder.path().join("end"), at.join("2.end")).expect("a link");
        let codes: Vec<Option<i32>> = checks.outcomes().iter().map(|(_, one)| one.code).collect();
        assert_eq!(codes, [None, Some(0), None], "the seconds alone are damaged in the second");
    }

    #[test]
    fn the_checks_keep_the_order_of_the_file() {
        let folder = tempfile::tempdir().expect("a folder");
        let work = WorkingCopy::at(folder.path()).expect("a working copy");
        let text = "[checks]\nzulu = \"one\"\nalpha = \"two\"\nnone = \" \"\n[ci]\ncheck_minutes = 60.5\n";
        assert_eq!(commands(&work, text).expect("two checks"), ["one", "two"]);
        assert!(commands(&work, "[checks]\na = 1\n").is_err_and(|fault| fault.to_string().contains("checks.a")));
        let settings = tables::parse(text).expect("TOML");
        assert_eq!((command_minutes(&settings, 10), command_minutes(&Table::new(), 10)), (91, 10));
        fs::create_dir_all(folder.path().join(".skills/azimuth")).expect("a folder");
        fs::write(folder.path().join(AZIMUTH.0), "").expect("azimuth");
        assert_eq!(commands(&work, text).expect("azimuth's"), [AZIMUTH.1]);
    }
}
