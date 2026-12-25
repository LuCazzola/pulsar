//! The login of one session: a configuration of `gh` that holds the token of the app, and git that asks this `gh`.
use std::collections::VecDeque;
use std::fs::{self, DirBuilder, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use base::programs::{git, must};
use base::{Fault, Result, fail, files, routines};

use crate::app::Token;

/// Variables that lead to a login of the person. The bus of the desktop leads to its keyring.
const OF_THE_PERSON: [&str; 8] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "SSH_AUTH_SOCK",
    "GIT_ASKPASS",
    "SSH_ASKPASS",
    "GIT_SSH_COMMAND",
    "DBUS_SESSION_BUS_ADDRESS",
];

/// Whether a session that acts as the app may not have this variable.
pub fn is_the_persons(variable: &str) -> bool {
    OF_THE_PERSON.contains(&variable)
}

/// The folder from which the session's `gh` reads its token. When this value goes, the folder goes, and the token opens
/// nothing any more, so a copy that the session made is worth nothing.
pub struct Login {
    folder: PathBuf,
    user: String,
    /// The one in use comes last. A call that began just before a renewal still has the one before it.
    tokens: VecDeque<Token>,
}

impl Login {
    /// `user` is the app as GitHub names it, such as `demo[bot]`. The folder is new, and only this person can read it.
    pub fn write(token: Token, user: &str, folder: &Path) -> Result<Login> {
        // Both stand in a file that `gh` reads line by line.
        if user.is_empty() || !user.bytes().all(|sign| sign.is_ascii_alphanumeric() || b"-_[]".contains(&sign)) {
            return fail(format!("`identity.github_app` names no app of GitHub: {}", base::text::plain_line(user)));
        }
        DirBuilder::new().mode(0o700).create(folder).map_err(|error| Fault::at(folder, error))?;
        let login = Login { folder: folder.into(), user: user.into(), tokens: [token].into() }; // from here on a fault takes both away
        login.put(&login.tokens[0])?;
        Ok(login)
    }

    /// Go on with a new token: GitHub ends each one after an hour. One that cannot be written ends at once, and the login goes on
    /// with the one that it has.
    pub fn renew(&mut self, token: Token) -> Result<()> {
        self.put(&token)?;
        self.tokens.push_back(token);
        if self.tokens.len() > 2
            && let Some(oldest) = self.tokens.pop_front()
        {
            oldest.over(); // two renewals later its hour is over
        }
        Ok(())
    }

    /// Write the files anew, each in one step: a call of the session at this moment finds the old token or the new one.
    fn put(&self, token: &Token) -> Result<()> {
        let (user, secret) = (&self.user, token.secret());
        let hosts = format!(
            "github.com:\n    users:\n        {user}:\n            oauth_token: {secret}\n    oauth_token: {secret}\n    \
             git_protocol: https\n    user: {user}\n"
        );
        for (name, text) in [("config.yml", "version: \"1\"\ngit_protocol: https\nprompt: disabled\n"), ("hosts.yml", &hosts)] {
            let path = self.folder.join(name);
            // The new content keeps the mode of the file.
            OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(&path).map_err(|error| Fault::at(&path, error))?;
            files::write_whole(&path, text)?;
        }
        Ok(())
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder); // the token ends right after it, and is worth nothing then
    }
}

/// Let git in this fresh copy ask the session's `gh` for its password, and nothing that the person's settings name. A fault
/// when those settings send a push elsewhere, such as over SSH with the person's own key.
pub fn act_as_the_app(copy: &Path, url: &str) -> Result<()> {
    let Some((owner, name)) = routines::github_name(url) else { return fail(format!("the remote is not on GitHub: {url}")) };
    let there = format!("https://github.com/{owner}/{name}.git");
    for args in [
        &["remote", "set-url", "origin", &there][..],
        &["config", "--local", "--replace-all", "credential.helper", ""], // an empty one drops those of the person
        &["config", "--local", "--add", "credential.helper", "!gh auth git-credential"],
    ] {
        must(git(copy, args), &format!("git {}", args[0]))?;
    }
    let pushes = must(git(copy, &["remote", "get-url", "--push", "origin"]), "git remote get-url --push origin")?;
    // A folder of this computer needs no login: a test has one in the place of GitHub.
    if pushes.starts_with("https://github.com/") || Path::new(&pushes).is_dir() {
        return Ok(());
    }
    fail(format!(
        "your git settings send a push to {there} to another place, where it would use your own login: take the `insteadOf` for \
         https://github.com/ out of them"
    ))
}
