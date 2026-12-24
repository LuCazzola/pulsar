//! The coding agent Claude Code: all that this crate knows of it. Another one gets a module with the same names.
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use crate::text::pattern;
use crate::{Computer, Result, files};

/// As in `harness = "<id>"` of an agent's file. One with no `harness` runs with this one.
pub const ID: &str = "claude-code";
pub const NAME: &str = "Claude Code";
/// How a work branch begins that it names by itself.
pub const BRANCHES: &str = "claude/";
/// Lowest first.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
/// A model to go on with when the present one belongs to another coding agent.
pub const MODEL: &str = "opus";
pub const ALIASES: [&str; 9] = ["default", "best", "fable", "opus", "sonnet", "haiku", "opus[1m]", "sonnet[1m]", "opusplan"];

pub fn knows_model(model: &str) -> bool {
    static FULL: LazyLock<Regex> = LazyLock::new(|| pattern(r"^claude-[a-z0-9][a-z0-9.-]*(\[1m\])?$"));
    ALIASES.contains(&model) || FULL.is_match(model)
}

/// Its configuration folder, which is also the login. Claude Code's own default is not named to it: that would move a file.
fn default_account(computer: &Computer) -> PathBuf {
    computer.home.join(".claude")
}

/// The account of the terminal or the session that runs this command.
fn session_account(computer: &Computer) -> PathBuf {
    crate::computer::variable("CLAUDE_CONFIG_DIR").map_or_else(|| default_account(computer), |folder| computer.full(&folder))
}

/// The account that a repository's sessions use: set with `pulsar account`, else the default.
pub fn account(computer: &Computer, repo: &str) -> Result<PathBuf> {
    let chosen = files::text(&computer.state.join("accounts").join(repo))?;
    Ok(match chosen.as_deref().map(str::trim) {
        None | Some("" | "default") => default_account(computer),
        Some(folder) => folder.into(),
    })
}

fn same(one: &Path, other: &Path) -> bool {
    one == other || one.canonicalize().is_ok_and(|one| other.canonicalize().is_ok_and(|other| one == other))
}

/// The variables that make a process use the account of a repository.
pub fn account_env(computer: &Computer, repo: &str) -> Result<Vec<(String, String)>> {
    let folder = account(computer, repo)?;
    let named = !same(&folder, &default_account(computer));
    Ok(named.then(|| ("CLAUDE_CONFIG_DIR".to_string(), folder.display().to_string())).into_iter().collect())
}

/// A line when this terminal uses another account than the repository's runs.
pub fn account_mismatch(computer: &Computer, repo: &str) -> Result<Option<String>> {
    let (here, runs) = (session_account(computer), account(computer, repo)?);
    let (here, runs, same) = (here.display(), runs.display(), same(&here, &runs));
    Ok((!same).then(|| {
        format!(
            "this session uses the Claude account in {here}, and pulsar's runs for {repo} use the one in {runs}. \
             Nothing changed. To move the runs: pulsar account {here}"
        )
    }))
}

/// Every folder that can hold its logins: no setting opens one of them to a session.
pub fn private_folders(computer: &Computer) -> Vec<PathBuf> {
    let there = std::fs::read_dir(&computer.home).into_iter().flatten().flatten().map(|entry| entry.path());
    let own = |path: &PathBuf| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(".claude"));
    std::iter::once(default_account(computer)).chain(there.filter(own)).collect()
}

/// Whether a folder of the PATH belongs to one session or one version, and will go away.
pub fn own_folder(computer: &Computer, folder: &Path) -> bool {
    let home = session_account(computer);
    let home = home.canonicalize().unwrap_or(home);
    format!("{}/", folder.display()).contains("/plugins/cache/") || folder.starts_with(home) && !folder.join("claude").exists()
}
