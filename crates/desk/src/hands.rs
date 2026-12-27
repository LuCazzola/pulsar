//! Git between GitHub and folders of the runner's own, with a token that is made for one act and ends after it.
//!
//! Other programs of this user can read the arguments and the environment of each program. So the token goes to git by a file
//! that only this user reads, and that is gone after the call.
use std::ffi::OsString;
use std::fs::{self, DirBuilder, File};
use std::io::Write;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use base::programs::{ASK, Said, answer_to_file, end_of};
use base::repository::{Clone, far};
use base::text::{cut, last_line, plain_line};
use base::{Computer, Fault, Result, fail};
use github::Runner;
use github::api::Api;
use github::app::App;
use tempfile::{NamedTempFile, TempDir};

const GITHUB: &str = "https://github.com/";
/// The longest that one try of a fetch may take, in seconds. The desk fetches its locks, which are small.
const FETCH_TRY: u64 = 60;
/// A fetch that failed is made again this often at most. With the usual waits, all tries take 187 seconds at most, and a
/// session waits 240 for its answer.
/// A new sign of a lock runs between the requests, under a limit of its own (`RENEW` in `desk.rs`), so a request waits for
/// that and its own fetch.
const FETCH_AGAIN: usize = 2;
/// What git says when a reference goes away while it fetches, such as a lock that another copy frees. The whole fetch fails
/// then, and the next one sees what is there.
const GONE: &str = "not our ref";
/// A try of a fetch that ends so is made again at once, this often at most, within the time of that try.
const AT_ONCE: usize = 2;
/// The owner's other ways to GitHub. Nothing that acts as the app has them.
const OWNERS_LOGIN: [&str; 5] = ["GH_TOKEN", "GITHUB_TOKEN", "GH_ENTERPRISE_TOKEN", "SSH_AUTH_SOCK", "SSH_ASKPASS"];
/// What git may keep of its own variables: the person's settings, and the way through their network. The others name another
/// repository, a program to start, or a file for a log of each call.
const GIT_KEEPS: [&str; 4] = ["GIT_CONFIG_", "GIT_SSL_", "GIT_HTTP_LOW_SPEED_", "GIT_PROXY_SSL_"];

/// The variables that the runner's git gets.
pub struct Environment(Vec<(OsString, OsString)>);

impl Environment {
    pub fn here() -> Environment {
        Environment::of(std::env::vars_os())
    }

    /// Of these variables, those that git may have here.
    pub fn of(all: impl IntoIterator<Item = (OsString, OsString)>) -> Environment {
        let good = |name: &str| {
            !OWNERS_LOGIN.contains(&name) && (!name.starts_with("GIT_") || GIT_KEEPS.iter().any(|start| name.starts_with(start)))
        };
        let mut kept: Vec<_> = all.into_iter().filter(|(name, _)| name.to_str().is_some_and(good)).collect();
        // Git's own words are read below, so they are in one language. And it asks nobody for a password.
        kept.extend([("LC_ALL", "C"), ("GIT_TERMINAL_PROMPT", "0")].map(|(name, value)| (name.into(), value.into())));
        Environment(kept)
    }
}

/// Why GitHub did not take a push.
#[derive(Debug)]
pub enum NotPushed {
    /// The reference is not where the push expected it.
    Moved,
    /// GitHub refuses such a push, whoever is first.
    Declined(String),
    /// It is not known whether GitHub took it.
    Failed(Fault),
}

/// What the runner acts with on GitHub for one request.
pub struct Hands {
    github: Runner,
    address: String,
    env: Environment,
    /// The waits between the tries of a fetch, in seconds.
    waits: Vec<u64>,
    /// When all calls to GitHub must have ended.
    end: Option<Instant>,
    /// In the runner's state, which no session reads.
    private: PathBuf,
}

impl Hands {
    pub fn open(computer: &Computer, repo: &str, url: &str) -> Result<Hands> {
        Hands::with(computer, repo, url, Api::here(), Environment::here())
    }

    /// The same with another GitHub and another environment.
    pub fn with(computer: &Computer, repo: &str, url: &str, api: Api, env: Environment) -> Result<Hands> {
        let private = computer.state.join("desk");
        DirBuilder::new().recursive(true).mode(0o700).create(&private).map_err(|error| Fault::at(&private, error))?;
        let github = Runner::new(&App::of(computer, repo)?, api, url)?;
        let waits = computer.fetch_retries.iter().copied().take(FETCH_AGAIN).collect();
        Ok(Hands { address: format!("{GITHUB}{}.git", github.repository()), github, env, waits, end: None, private })
    }

    /// The same, where all calls to GitHub end by `end`, and none waits for a later try.
    pub(crate) fn until(mut self, end: Instant) -> Hands {
        (self.end, self.waits) = (Some(end), Vec::new());
        self
    }

    /// The repository on GitHub, besides its commits.
    pub fn github(&self) -> &Runner {
        &self.github
    }

    /// An empty repository of the runner's own, which goes away with its value.
    pub fn tray(&self) -> Result<Tray<'_>> {
        let folder = tempfile::Builder::new().prefix("pulsar-desk-").tempdir();
        let folder = folder.map_err(|error| Fault::new(format!("no temporary folder could be made: {error}")))?;
        let tray = Tray { hands: self, folder };
        tray.git(&["init", "-q", "--bare", "--template=", "--object-format=sha1"])?;
        // The person's git config can send a call somewhere else, such as over SSH with their own key: it would not act as the app.
        let said = tray.git(&["-c", &format!("remote.origin.url={}", self.address), "remote", "-v"])?;
        let ends = |line: &str| Some(line.strip_prefix("origin\t")?.rsplit_once(" (")?.0.to_string());
        let to: Vec<String> = said.lines().filter_map(ends).collect();
        // A local folder carries no login: the tests put one in the place of GitHub.
        let strange = to.iter().find(|to| !to.starts_with(GITHUB) && !Path::new(to).is_dir());
        if to.len() != 2 || strange.is_some() {
            return fail(format!(
                "your git config sends calls to {} to {}, so they would leave with your own login: \
                 remove that `insteadOf` rewrite for {GITHUB}",
                self.address,
                strange.map_or("more than one place", String::as_str)
            ));
        }
        Ok(tray)
    }
}

/// A bare repository of the runner's own, for one act.
pub struct Tray<'a> {
    hands: &'a Hands,
    folder: TempDir,
}

impl Tray<'_> {
    fn command(&self) -> Command {
        let mut git = Command::new("git");
        git.env_clear().envs(self.hands.env.0.iter().map(|(name, value)| (name, value)));
        git.arg("-C").arg(self.folder.path()).args(["-c", "core.hooksPath=/dev/null"]);
        git
    }

    pub fn folder(&self) -> &Path {
        self.folder.path()
    }

    /// Give this folder the commits of the clone, and its branches of GitHub. What comes in here stays out of the clone.
    pub fn borrow(&self, clone: &Clone) -> Result<()> {
        let at = clone.git(&["rev-parse", "--path-format=absolute", "--git-common-dir"]);
        let refs = clone.git(&["for-each-ref", "--format=%(objectname) %(refname)", "refs/remotes/origin"]);
        if !at.ok || !refs.ok {
            return fail(format!("the clone {} cannot be read: {}{}", clone.folder.display(), at.err, refs.err));
        }
        let refs: String =
            refs.text().lines().filter(|line| !line.ends_with(" refs/remotes/origin/HEAD")).map(|line| format!("{line}\n")).collect();
        let info = self.folder().join("objects/info");
        fs::create_dir_all(&info).map_err(|error| Fault::at(&info, error))?;
        for (file, text) in [(info.join("alternates"), format!("{}/objects\n", at.text())), (self.folder().join("packed-refs"), refs)] {
            fs::write(&file, text).map_err(|error| Fault::at(&file, error))?;
        }
        Ok(())
    }

    /// The same as [`Tray::git`], with what git printed as it is, also when it fails.
    pub fn said(&self, args: &[&str]) -> Said {
        let mut git = self.command();
        git.args(args);
        end_of(git, Some(ASK))
    }

    /// The same with what is left of an open file as its input.
    pub fn said_to(&self, args: &[&str], input: File) -> Said {
        let mut git = self.command();
        git.args(args);
        answer_to_file(git, input, Some(ASK))
    }

    /// What git answers in this folder. It reaches nobody.
    pub fn git(&self, args: &[&str]) -> Result<String> {
        let said = self.said(args);
        if said.ok { Ok(said.text()) } else { fail(format!("git failed ({}): {}", args.join(" "), last_line(&said.err))) }
    }

    /// A call of git to GitHub, with one more try after each of the `waits` while it fails ([`far`]). A try that ends with
    /// [`GONE`] is made again at once, `again` times at most. None starts after the end of the hands.
    fn far(&self, args: &[&str], spec: &str, waits: &[u64], seconds: u64, again: usize) -> Result<Said> {
        let (private, secret) = (&self.hands.private, self.hands.github.secret());
        let lost = |error: std::io::Error| Fault::at(private, error);
        let mut login = tempfile::Builder::new().prefix("login-").tempfile_in(private).map_err(lost)?;
        login.write_all(format!("username=x-access-token\npassword={secret}\n").as_bytes()).map_err(lost)?;
        let call = |until: Instant| {
            let until = self.hands.end.map_or(until, |end| end.min(until));
            let left = until.saturating_duration_since(Instant::now()).as_secs_f64().ceil() as u64;
            if left == 0 {
                return Said { err: "the time for the calls to GitHub is over".into(), ..Said::default() };
            }
            let mut git = self.command();
            // The empty one takes away the person's own. The other answers for GitHub alone.
            git.args(["-c", "credential.helper=", "-c", &format!("credential.{GITHUB}.helper={}", helper(&login))]);
            git.args(args).args([&self.hands.address, spec]);
            end_of(git, Some(left))
        };
        let mut said = far(waits, || {
            let until = Instant::now() + Duration::from_secs(seconds);
            let mut said = call(until);
            for _ in 0..again {
                if said.ok || !said.err.contains(GONE) {
                    break;
                }
                said = call(until);
            }
            said
        });
        said.err = said.err.replace(secret, "(hidden)"); // git has no reason to say it
        Ok(said)
    }

    /// Bring what `spec` names from GitHub. A call that failed is made again: it changes nothing there.
    pub fn fetch(&self, spec: &str) -> Result<()> {
        let said = self.far(&["fetch", "-q", "--no-tags"], spec, &self.hands.waits, FETCH_TRY, AT_ONCE)?;
        if said.ok { Ok(()) } else { fail(format!("git fetch failed: {}", last_line(&said.err))) }
    }

    /// Put `commit` at the reference `to` on GitHub, only if it is still at `lease` there. "" is no commit, for both.
    pub fn push(&self, commit: &str, to: &str, lease: &str) -> Result<(), NotPushed> {
        self.pushed(commit, to, lease, &[])
    }

    /// Whether GitHub would take that push. It changes nothing there.
    pub fn try_push(&self, commit: &str, to: &str, lease: &str) -> Result<(), NotPushed> {
        self.pushed(commit, to, lease, &["--dry-run"])
    }

    fn pushed(&self, commit: &str, to: &str, lease: &str, more: &[&str]) -> Result<(), NotPushed> {
        let lease = format!("--force-with-lease={to}:{lease}");
        // One try: after a cut line nobody knows whether GitHub took it, and a second push would call that one another's.
        let said = self.far(&[&["push", "-q", &lease], more].concat(), &format!("{commit}:{to}"), &[], ASK, 0);
        let said = said.map_err(NotPushed::Failed)?;
        if said.ok { Ok(()) } else { Err(refusal(&said.err)) }
    }
}

/// The line that git starts for a login: a shell function, which prints the file.
fn helper(login: &NamedTempFile) -> String {
    format!("!f() {{ cat '{}'; }}; f", login.path().display().to_string().replace('\'', r"'\''"))
}

/// What git's words after a push mean. Only a clear refusal is one: after all others nobody knows what GitHub has.
fn refusal(said: &str) -> NotPushed {
    const MOVED: [&str; 6] =
        ["stale info", "already exists", "fetch first", "cannot lock ref", "incorrect old value", "failed to update ref"];
    const TROUBLE: [&str; 6] = ["internal server error", "internal error", "timeout", "timed out", "unavailable", "unpacker error"];
    if MOVED.iter().any(|sign| said.contains(sign)) {
        return NotPushed::Moved;
    }
    let tells = |line: &&str| ["rejected", "remote:", "fatal:", "error:"].iter().any(|sign| line.contains(sign));
    let lines: Vec<&str> = said.lines().map(str::trim).filter(tells).collect();
    // With no such line, neither git nor GitHub said why: these are the words of what started or stopped git.
    if lines.is_empty() {
        let words = if said.trim().is_empty() { "git said nothing".into() } else { last_line(said) };
        return NotPushed::Failed(Fault::new(format!("the push failed: {}", plain_line(&words))));
    }
    let why = lines[lines.len().saturating_sub(3)..].join("; ");
    let why = format!("GitHub refused the push: {}", cut(&plain_line(&why), 400));
    let low = said.to_lowercase();
    if said.contains("[remote rejected]") && !TROUBLE.iter().any(|sign| low.contains(sign)) {
        NotPushed::Declined(why)
    } else {
        NotPushed::Failed(Fault::new(why))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_refusal_is_one() {
        let kind = |said: &str| match refusal(said) {
            NotPushed::Moved => "moved",
            NotPushed::Declined(_) => "declined",
            NotPushed::Failed(_) => "failed",
        };
        for (said, is) in [
            (" ! [rejected]        a -> b (stale info)\nerror: failed to push some refs", "moved"),
            (" ! [remote rejected] a -> b (cannot lock ref 'b': reference already exists)", "moved"),
            ("remote: hidden ref\n ! [remote rejected] a -> b (hook declined)", "declined"),
            (" ! [remote rejected] a -> b (Internal Server Error)", "failed"),
            ("fatal: the remote end hung up unexpectedly", "failed"),
            ("", "failed"),
        ] {
            assert_eq!(kind(said), is, "{said}");
        }
    }

    /// The words of `far` and of `base::programs` for a push that GitHub never answered.
    #[test]
    fn what_nobody_at_github_said_is_no_refusal_of_github() {
        for said in [
            "the time for the calls to GitHub is over",
            "no end after 10 minutes, so it was stopped",
            "git: No such file or directory (os error 2)",
            "",
        ] {
            let NotPushed::Failed(fault) = refusal(said) else { panic!("{said}: not a failure") };
            let why = fault.to_string();
            let words = if said.is_empty() { "git said nothing" } else { said };
            assert_eq!(why, format!("the push failed: {words}"));
        }
    }

    #[test]
    fn a_refusal_keeps_the_reason_that_github_gave() {
        let NotPushed::Declined(why) = refusal("remote: hidden ref\n ! [remote rejected] a -> b (hook declined)") else {
            panic!("not declined")
        };
        assert_eq!(why, "GitHub refused the push: remote: hidden ref; ! [remote rejected] a -> b (hook declined)");
    }

    #[test]
    fn git_gets_the_persons_settings_and_none_of_their_logins() {
        let all = ["PATH", "GIT_CONFIG_GLOBAL", "GIT_SSL_CAINFO", "GIT_DIR", "GIT_TRACE_CURL", "GIT_ASKPASS", "GIT_SSH_COMMAND"];
        let kept = Environment::of(all.iter().chain(&OWNERS_LOGIN).map(|name| (name.into(), "x".into())));
        let names: Vec<&str> = kept.0.iter().filter_map(|(name, _)| name.to_str()).collect();
        assert_eq!(names, ["PATH", "GIT_CONFIG_GLOBAL", "GIT_SSL_CAINFO", "LC_ALL", "GIT_TERMINAL_PROMPT"]);
    }
}
