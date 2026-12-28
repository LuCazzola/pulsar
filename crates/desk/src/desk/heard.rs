//! What a person told the squad of a session: `base::told` keeps it, and the session gets it from here.
use base::{Result, told};
use github::Asks;
use guard::note::Role;
use serde_json::Value;

use super::Desk;

impl Desk<'_> {
    /// The session runs as a part of this constellation. Without one it hears nothing.
    pub fn of_squad(mut self, squad: Option<String>) -> Self {
        self.squad = squad;
        self
    }

    /// The lines for this session, "" for none. With `all`, each text that holds: a prompt has them whole. A reviewer and a
    /// challenger hear nothing, so no text talks a change through its review.
    pub fn heard(&mut self, all: bool) -> Result<String> {
        let Some(squad) = &self.squad else { return Ok(String::new()) };
        if !matches!(self.can, Role::Code | Role::Plan | Role::Research) {
            return Ok(String::new());
        }
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        let holding = told::holding(computer, repo)?;
        let tasks: Vec<u64> = holding.iter().filter(|one| one.squad == *squad).map(|one| one.task).collect();
        // A task that GitHub does not show now keeps its text: the next look asks again.
        if !tasks.is_empty()
            && let Ok(now) = self.project.open()
        {
            let closed =
                |task: &u64| now.hands.github().get::<Value>(&format!("/issues/{task}")).is_ok_and(|issue| issue["state"] == "closed");
            told::close(computer, repo, &tasks.into_iter().filter(closed).collect::<Vec<_>>())?;
        }
        let session = self.beside().display().to_string();
        Ok(told::hear(computer, repo, squad, &session, all)?.join("\n"))
    }
}
