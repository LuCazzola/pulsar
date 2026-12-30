//! What a session can ask of the runner. A request is data from the session: a word too many, one that is there twice, or one
//! of another type is refused before anything looks at GitHub.
use std::fmt;

use base::{Fault, Result, fail};
use serde::Deserialize;
use serde::de::{Deserializer, Error, MapAccess, Visitor};
use serde_json::{Map, Value};

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase", deny_unknown_fields)]
pub enum Request {
    /// Put a commit on a work branch of this agent.
    Push {
        branch: String,
        /// The whole id. "" only for a trial of the way itself.
        sha: String,
        /// Where the session saw the branch on GitHub, "" for nowhere.
        was: String,
        /// Whether the commits come with the request.
        new: bool,
        force: bool,
        dry: bool,
    },
    Pull {
        branch: String,
        title: String,
        body: String,
    },
    Verdict {
        number: u64,
        /// The commit that the reviewer named.
        sha: Option<String>,
        approve: bool,
        /// Why a send-back is no review round.
        reason: Option<String>,
        body: String,
    },
    Merge {
        number: u64,
    },
    Drop {
        branch: String,
    },
    Comment {
        number: u64,
        body: String,
    },
    Challenge {
        number: u64,
        body: String,
    },
    /// The lock of what the session starts on.
    Take {
        what: String,
    },
    /// What others work on.
    Held {},
    /// Whether a pause or a planned stop is there, which ends a loop.
    Goes {},
    /// Whether pulsar sends the person a message of its own, so that a question does not call them itself. It only reads.
    Calls {},
    /// The overview, for a supervisor. This and the eleven below are its acts, and no other role has them.
    Look {},
    /// A text of the supervisor to a squad about a task.
    Instruct {
        squad: String,
        task: u64,
        kind: String,
        text: String,
        why: String,
    },
    /// The supervisor makes one task wait for another.
    Order {
        task: u64,
        first: u64,
        why: String,
    },
    /// A team for one task: a squad, or agents by name.
    Send {
        /// 0 with a goal.
        task: u64,
        /// The number of a milestone, 0 with a task.
        #[serde(default)]
        goal: u64,
        squad: String,
        agents: Vec<String>,
        why: String,
        done: String,
        hours: u32,
    },
    /// The end of a team that it sent.
    #[serde(rename = "call-back")]
    CallBack {
        id: u64,
    },
    /// A squad that stopped for a reason that is gone.
    Start {
        squad: String,
    },
    /// Whether something new is there since it looked last.
    Wait {},
    /// Advice on the open question of a task. `sum` names the words that it is about.
    Advise {
        number: u64,
        sum: String,
        text: String,
    },
    /// The reply to a message that the person wrote to the supervisor.
    Reply {
        id: u64,
        text: String,
    },
    /// A text that the runner keeps for the next session of the supervisor.
    Note {
        text: String,
    },
    /// What the supervisor tells the person, once.
    Report {
        decided: String,
        waiting: String,
        wrong: String,
    },
    /// A task for the cause of a trouble that repeats, which the runner opens in a goal.
    File {
        goal: u64,
        title: String,
        text: String,
        cause: String,
    },
    /// What the person told this squad and the session does not have yet. It is an answer of its own, so that no other
    /// answer changes.
    Heard {},
    /// The end of the log of each failed job of a run of the CI, or with `find` each line of its log that holds these words.
    Log {
        run: u64,
        #[serde(default)]
        find: Option<String>,
    },
    /// A long command for a place that the person connected. `jobs` reads its words.
    Job(Words),
    /// A question about the places and the jobs, or the stop of a job. It asks nothing of GitHub.
    Jobs {
        act: String,
        #[serde(default)]
        id: String,
    },
}

/// The words of a request that another crate reads. None is there twice.
#[derive(Debug)]
pub struct Words(pub Value);

impl<'de> Deserialize<'de> for Words {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Words, D::Error> {
        struct Once;
        impl<'de> Visitor<'de> for Once {
            type Value = Words;

            fn expecting(&self, to: &mut fmt::Formatter) -> fmt::Result {
                to.write_str("the words of a request")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut given: A) -> Result<Words, A::Error> {
                let mut words = Map::new();
                while let Some((key, value)) = given.next_entry::<String, Value>()? {
                    if words.contains_key(&key) {
                        return Err(A::Error::custom(format!("`{}` is there twice", key.escape_debug())));
                    }
                    words.insert(key, value);
                }
                Ok(Words(words.into()))
            }
        }
        from.deserialize_map(Once)
    }
}

impl Request {
    pub fn read(words: &[u8]) -> Result<Request> {
        serde_json::from_slice(words).map_err(|error| Fault::new(format!("this is no request that pulsar knows: {error}")))
    }

    pub(crate) fn is_job(&self) -> bool {
        matches!(self, Request::Job(_))
    }

    /// Whether each session may ask it, whatever its role is: it only reads, or holds a lock.
    pub fn is_for_all(&self) -> bool {
        matches!(self, Request::Take { .. } | Request::Held {} | Request::Log { .. })
    }
}

/// The branch that the agents' pull requests merge into. It is never the default branch: no other way makes this value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target(String);

impl Target {
    /// `default` is the default branch of the repository.
    pub fn of(branch: &str, default: &str) -> Result<Target> {
        // GitHub also takes the whole name of a branch.
        let short = branch.strip_prefix("refs/heads/").unwrap_or(branch);
        if branch.is_empty() || default.is_empty() || short == default || branch.starts_with("refs/") || branch == "HEAD" {
            return fail(
                "this session has no target branch of the agents, so it opens, approves and merges no agent's pull request. Start it as a \
                 part of a constellation",
            );
        }
        Ok(Target(branch.into()))
    }

    pub fn branch(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_has_its_own_words_and_no_other() {
        for good in [
            r#"{"do": "push", "branch": "a", "sha": "", "was": "", "new": false, "force": false, "dry": true}"#,
            r#"{"number": 9, "sha": null, "approve": true, "body": "x", "do": "verdict"}"#,
            r#"{"do": "held"}"#,
            r#"{"do": "calls"}"#,
            r#"{"do": "heard"}"#,
            r#"{"do": "jobs", "act": "state", "id": "x"}"#,
            r#"{"do": "jobs", "act": "places"}"#,
            r#"{"do": "job", "sha": "x", "run": ["true"]}"#,
        ] {
            Request::read(good.as_bytes()).unwrap_or_else(|fault| panic!("{good}: {fault}"));
        }
        for bad in [
            "",
            "[]",
            "{}",
            r#"{"do": "merge"}"#,
            r#"{"do": "delete", "branch": "main"}"#,
            // `no_answer_while_it_may_only_advise`: there is no act that answers.
            r#"{"do": "answer", "number": 5, "sum": "x", "text": "yes"}"#,
            r#"{"do": "Merge", "number": 9}"#,
            r#"{"do": ["merge"], "number": 9}"#,
            r#"{"do": "merge", "number": 9, "base": "main"}"#,
            r#"{"do": "merge", "number": 9, "number": 10}"#,
            r#"{"do": "merge", "do": "held", "number": 9}"#,
            r#"{"do": "held", "do": "held"}"#,
            r#"{"do": "held", "number": 9}"#,
            r#"{"do": "calls", "on": false}"#,
            r#"{"do": "jobs", "act": "stop", "id": "x", "id": "y"}"#,
            r#"{"do": "jobs", "act": "stop", "id": "x", "place": "y"}"#,
            r#"{"do": "job", "sha": "x", "sha": "y"}"#,
            r#"{"do": "merge", "number": "9"}"#,
            r#"{"do": "merge", "number": true}"#,
            r#"{"do": "merge", "number": 9.0}"#,
            r#"{"do": "merge", "number": -9}"#,
            r#"{"do": "merge", "number": 9} {"do": "merge", "number": 10}"#,
            r#"{"do": "drop", "branch": ["main"]}"#,
            r#"{"do": "drop", "branch": "half a sign \ud800"}"#,
        ] {
            assert!(Request::read(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_default_branch_is_no_target() {
        assert_eq!(Target::of("agents/pulsar/main", "main").expect("a target").branch(), "agents/pulsar/main");
        for branch in ["main", "", "refs/heads/main", "refs/heads/agents/pulsar/main", "HEAD"] {
            assert!(Target::of(branch, "main").is_err(), "{branch}");
        }
        assert!(Target::of("agents/pulsar/main", "").is_err(), "it is not known what the default branch is");
    }
}
