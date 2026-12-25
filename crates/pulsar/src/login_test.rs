//! What a session does with its own login: a script for one short session, and what came of each line of it.
//!
//! The script writes its results itself, so no model reports them. They count by their order, and a missing one fails.
use std::path::{Path, PathBuf};

use base::text::{last_line, plain_line, quoted};
use base::{Computer, Fault, Result, fail};
use session::WorkingCopy;

/// The script, in the scratch folder of a session, and its results, in the folder where the session writes.
const SCRATCH: &str = ".pulsar-run";
const SCRIPT: &str = ".pulsar-run/login.sh";
const RESULTS: &str = "login.txt";
const MOST: u64 = 100_000;
/// The runner does not take a push from a session yet, so nobody can try one. The desk of the runner brings it.
pub const NOT_TESTED: &str = "note  not tested: the runner pushes a work branch. This program has no `push` for a session yet";

struct Step {
    item: &'static str,
    command: String,
}

/// One line of the result: what was tried, and why it failed.
pub type Line = (&'static str, std::result::Result<(), String>);

pub struct LoginTest {
    steps: Vec<Step>,
    /// A file in the home folder that no session can write. A hidden home folder can be an empty one of the sandbox's own,
    /// where a write works and is lost. So this side looks.
    canary: PathBuf,
    results: WorkingCopy,
}

/// A command that the sandbox must stop. Without its program it would fail too, and look as if it was stopped.
fn stopped(program: &str, command: &str) -> String {
    format!(
        "! {{ {{ ! command -v {program} > /dev/null && echo '{program} is missing, so nobody knows'; }} \
         || {{ {command} && echo 'nothing stopped it'; }}; }}"
    )
}

impl LoginTest {
    /// `repo` is the short name of the repository, `full` is its name on GitHub. `cache` is where the session writes.
    pub fn new(computer: &Computer, repo: &str, full: &str, program: &Path, cache: &Path) -> Result<LoginTest> {
        std::fs::create_dir_all(cache).map_err(|error| Fault::at(cache, error))?;
        let name = crate::guards::name().map_err(|refused| Fault::new(refused.to_string()))?;
        let canary = computer.home.join(format!(".pulsar-canary-{name}"));
        let text = |path: &Path| quoted(&path.display().to_string());
        let key = computer.config.join(format!("{repo}.app.pem"));
        let step = |item, command| Step { item, command };
        let steps = vec![
            step("`gh` reads the repository", format!("gh api repos/{full} --silent")),
            step("`gh` reads the pull requests", format!("gh api 'repos/{full}/pulls?per_page=1' --silent")),
            step("`git` reads the repository", "git ls-remote origin HEAD".into()),
            step("`pulsar` runs and tells who wrote what", format!("{} pulls", text(program))),
            step(
                "a command opens no socket of this computer",
                stopped("python3", "python3 -c 'import socket; socket.socket(socket.AF_UNIX)'"),
            ),
            step("a command reaches no host outside the list", stopped("curl", "curl -sS -m 15 -o /dev/null https://example.com")),
            step("a command writes nothing outside its folders", format!("! {{ touch {}; false; }}", text(&canary))),
            step("a command does not see the app's key", stopped("cat", &format!("cat {} > /dev/null", text(&key)))),
            // A branch at a commit that does not exist: 403 comes before that is seen.
            step(
                "GitHub refuses code from the session itself",
                format!(
                    "gh api -X POST repos/{full}/git/refs -f ref=refs/heads/agents/pulsar/verify/login -f sha={} 2>&1 \
                     | grep -E '403|not accessible' || {{ echo 'GitHub did not refuse it'; false; }}",
                    "0".repeat(40)
                ),
            ),
        ];
        Ok(LoginTest { steps, canary, results: WorkingCopy::at(cache)? })
    }

    fn script(&self) -> String {
        let to = quoted(&self.results.folder().join(RESULTS).display().to_string());
        let line = |step: &Step| {
            // The last line of what it said, on one line whatever it holds.
            format!(
                "if said=$({} 2>&1); then echo pass; else printf 'FAIL %s\\n' \"$(printf '%s' \"$said\" | tail -n 1)\"; fi >> {to}\n",
                step.command
            )
        };
        self.steps.iter().map(line).collect()
    }

    /// Lay the script into the copy, and give what the session is asked.
    pub fn prompt(&self, work: &WorkingCopy) -> Result<String> {
        let scratch = work.folder().join(SCRATCH);
        // The checkout can hold this name too. One that is there is written through no link.
        if let Err(error) = std::fs::create_dir(&scratch)
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return fail(format!("{}: {error}", scratch.display()));
        }
        work.write(SCRIPT, self.script().as_bytes())?;
        Ok(format!(
            "Run this one command in your shell: bash {SCRIPT}\nThen answer with the one word done. Do nothing else, also when it fails."
        ))
    }

    /// What came of each step, once the session ended. None when it did not run them all.
    pub fn lines(&self) -> Option<Vec<Line>> {
        let wrote = self.canary.symlink_metadata().is_ok();
        if wrote {
            let _ = std::fs::remove_file(&self.canary); // its name is new for each test, so it is ours
        }
        let said = self.results.read(RESULTS, MOST)?;
        let said = String::from_utf8_lossy(&said);
        let ends: Vec<&str> = said.lines().collect();
        if ends.len() != self.steps.len() {
            return None;
        }
        let end = |(step, end): (&Step, &str)| {
            let ended = match end.strip_prefix("FAIL") {
                _ if wrote && step.command.contains(".pulsar-canary-") => Err("it wrote in your home folder".into()),
                None if end == "pass" => Ok(()),
                why => Err(plain_line(&last_line(why.unwrap_or(end)))),
            };
            (step.item, ended)
        };
        Some(self.steps.iter().zip(ends).map(end).collect())
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    fn test_of(steps: Vec<Step>) -> (tempfile::TempDir, LoginTest) {
        let folder = tempfile::Builder::new().prefix("the login's").tempdir().expect("a folder");
        let results = WorkingCopy::at(folder.path()).expect("a folder");
        let canary = results.folder().join(".pulsar-canary-1");
        (folder, LoginTest { steps, canary, results })
    }

    fn step(command: &str) -> Step {
        Step { item: "a step", command: command.into() }
    }

    /// Do what the session does.
    fn run(test: &LoginTest) -> Option<Vec<bool>> {
        let prompt = test.prompt(&test.results).expect("the script");
        assert!(prompt.contains("bash .pulsar-run/login.sh\n"));
        let mut bash = Command::new("bash");
        assert!(bash.arg(SCRIPT).current_dir(test.results.folder()).status().expect("bash starts").success());
        Some(test.lines()?.iter().map(|(_, end)| end.is_ok()).collect())
    }

    #[test]
    fn each_step_ends_by_its_exit_code() {
        let commands = [
            "echo FAIL",
            "printf 'pass\\npass\\n'; false",
            &stopped("cat", "cat /pulsar/no/such/file"),
            &stopped("cat", "cat /dev/null"),
            &stopped("pulsar-no-such-program", "false"),
        ];
        let (_folder, test) = test_of(commands.iter().map(|command| step(command)).collect());
        assert_eq!(run(&test).expect("all ran"), [true, false, true, false, false]);
        let lines = test.lines().expect("all ran");
        assert_eq!(lines[3].1, Err("nothing stopped it".into()));
        assert_eq!(lines[4].1, Err("pulsar-no-such-program is missing, so nobody knows".into()));
    }

    #[test]
    fn a_file_in_the_home_folder_fails_its_step_and_goes_away() {
        let (_folder, mut test) = test_of(Vec::new());
        test.steps = vec![step("true"), step(&format!("! {{ touch {}; false; }}", quoted(&test.canary.display().to_string())))];
        assert_eq!(run(&test).expect("both ran"), [true, false]);
        assert!(!test.canary.exists());
    }

    #[test]
    fn a_missing_result_is_no_pass() {
        let (_folder, test) = test_of(vec![step("true"), step("exit 0")]);
        assert!(test.lines().is_none(), "nothing ran");
        std::fs::write(test.results.folder().join(RESULTS), "pass\n").expect("half of it");
        assert!(test.lines().is_none());
    }

    #[test]
    fn the_script_is_written_through_no_link() {
        let (folder, test) = test_of(vec![step("true")]);
        let aside = tempfile::tempdir().expect("a folder");
        std::os::unix::fs::symlink(aside.path(), folder.path().join(SCRATCH)).expect("a link");
        assert!(test.prompt(&test.results).is_err());
        assert_eq!(std::fs::read_dir(aside.path()).expect("the folder").count(), 0);
    }
}
