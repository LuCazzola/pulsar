//! `page.json`: which repositories of this computer the control page shows, and where their state goes. No session reads it.
use std::path::PathBuf;
use std::sync::LazyLock;

use base::text::pattern;
use base::{Computer, Fault, Result, Table, files, tables};
use github::api::Api;
use github::app::{App, Role};
use regex::Regex;

/// The settings of the page, with the keys that this version does not know.
#[derive(Debug, Clone, Default)]
pub struct Setup(pub Table);

impl Setup {
    pub fn file(computer: &Computer) -> PathBuf {
        computer.config.join("page.json")
    }

    /// None when the page is not set up here. A file that says nothing is not the same as no page.
    pub fn read(computer: &Computer) -> Result<Option<Setup>> {
        static NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+\z"));
        let file = Setup::file(computer);
        let strange = || {
            let why = "cannot be read, so it is not known where the control page's requests are: set up the page again with `pulsar page`, or \
                       delete the file";
            Fault::at(&file, why)
        };
        let Some(table) = files::object(&file).map_err(|_| strange())? else { return Ok(None) };
        let texts = |value: &serde_json::Value| serde_json::from_value::<Vec<String>>(value.clone()).is_ok();
        if !NAME.is_match(tables::text(&table, "state_repo")) || !table.get("repos").is_none_or(texts) {
            return Err(strange());
        }
        Ok(Some(Setup(table)))
    }

    pub fn write(&self, computer: &Computer) -> Result<()> {
        let text = serde_json::to_string_pretty(&self.0).map_err(|error| Fault::new(error.to_string()))?;
        files::write_whole(&Setup::file(computer), &format!("{text}\n"))
    }

    /// Change the file while no other process does: the page's loop writes it also while a person signs in.
    pub fn update(computer: &Computer, change: impl FnOnce(&mut Setup)) -> Result<Setup> {
        let _alone = files::lock(computer, "page-setup.lock", true)?;
        let gone = || Fault::new("the control page is not set up here any more");
        let mut setup = Setup::read(computer)?.ok_or_else(gone)?;
        change(&mut setup);
        setup.write(computer)?;
        Ok(setup)
    }

    /// The state repository, as `<owner>/<name>`.
    pub fn state_repo(&self) -> &str {
        tables::text(&self.0, "state_repo")
    }

    /// The repositories of this computer that are on the page, by their short names.
    pub fn repos(&self) -> Vec<String> {
        tables::get(&self.0, "repos")
    }

    pub fn shows(&self, repo: &str) -> bool {
        self.repos().iter().any(|one| one == repo)
    }
}

/// The kinds of session whose token reads the state repository `theirs`. A request there counts as the person's, so it must be
/// none. A fault means that it is not known.
pub fn readers(computer: &Computer, repo: &str, url: &str, theirs: &str) -> Result<Vec<&'static str>> {
    let app = App::of(computer, repo)?;
    let mut found = Vec::new();
    for role in Role::ALL {
        let reads = app.token(Api::here(), url, role).and_then(|token| token.reads(theirs));
        if reads.map_err(|fault| fault.after("it is not known whether an agent session reaches the control page's repository"))? {
            found.push(role.name());
        }
    }
    Ok(found)
}
