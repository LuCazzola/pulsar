//! What the Pulsar client asks of this program, through the pipes to its child `pulsar open --pipe`. One line asks, one line
//! answers with the same number. Only who started the program holds its pipes, so there is no port and no session here.
use std::io::{BufRead, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread::{self, Scope};
use std::time::Duration;

use base::{Computer, Result, fail};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::itself::{self, Screen};
use crate::{Phones, Pulsar, Repos, accounts, places};

/// The longest line. A longer one ends the talk: nothing after it can be told from its rest.
const LINE_MOST: u64 = 20_000;
/// How many questions are worked on at once. One more is refused.
const AT_ONCE: usize = 8;

/// One line of the client. Another key makes it no question.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    id: u32,
    ask: Ask,
}

/// All that the client can ask for. A line with another word, or with one key more, is refused. It has no `Debug`: one of them
/// holds a token.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
enum Ask {
    /// The version of this program.
    Version,
    /// Each linked repository.
    Repositories,
    Pause {
        repo: String,
    },
    /// `reason`: pulsar's own reason that the window showed, "" for a person's pause.
    Resume {
        repo: String,
        reason: String,
    },
    /// The account of each linked repository, what was spent, and how long it waits.
    Accounts,
    /// Let the sessions of `repo` use another account, one that the window was offered.
    Account {
        repo: String,
        folder: String,
    },
    /// End the wait of the account of `repo` for its usage limit.
    Wait {
        repo: String,
    },
    /// Start the health check of each linked repository.
    Check,
    /// What the health check found so far.
    Health,
    /// Do one repair that the health check offered. `repo` is its full name, as the check says it.
    Repair {
        repo: String,
        act: String,
    },
    /// The devices that signed in from here.
    Phones,
    /// Which linked repositories are on the page.
    Page,
    /// Open GitHub's form for the token of a new device in the browser.
    Form {
        name: String,
    },
    /// Sign a device in. The answer is the drawn code, and never the token or the letters.
    AddPhone {
        name: String,
        token: String,
        letters: String,
    },
    /// What a lock-out of this device would end.
    WhatFollows {
        name: String,
    },
    LockOut {
        name: String,
    },
    /// `create` and `code`: what the person said to an earlier answer, "" before.
    PutOn {
        repo: String,
        create: String,
        code: String,
    },
    TakeOff {
        repo: String,
    },
    /// The places for jobs, and the lines of the test that runs or ran last.
    Places,
    /// One act on a place. A test starts, and `Places` says what it found so far.
    Place(places::Act),
    /// The versions, what the last look for an update found, and the lines of the act that runs or ran last.
    Versions,
    /// The git projects of the home folder that are not linked.
    Found,
    /// The repositories on GitHub that the person may administer.
    FromGithub,
    /// Which folder a clone of `repo` would make, and what is there.
    Where {
        repo: String,
    },
    /// Clone one of the last list from GitHub, and link it.
    Clone {
        repo: String,
    },
    /// Start a link of the repository in this folder.
    Link {
        folder: String,
    },
    /// The steps of the link, and the question that waits.
    Linking,
    Answer {
        question: String,
        yes: bool,
    },
    StopLink,
    OpenMerge,
    /// The settings that wait for a yes. Each change is opened by itself, and then they are accepted.
    Look {
        repo: String,
    },
    Open {
        look: String,
        change: usize,
    },
    Accept {
        look: String,
        branch: String,
    },
    /// What goes and what stays when `repo` is taken off this computer. `seen` is the hash of that text.
    WhatGoes {
        repo: String,
    },
    Remove {
        repo: String,
        seen: String,
    },
    /// Start a look for an update, the update or the way back. `Versions` says how it goes.
    Change(itself::Act),
}

/// What the questions reach.
struct Reach<'a> {
    computer: &'a Computer,
    pulsar: &'a dyn Pulsar,
    version: &'a str,
    own: Screen,
    places: places::Acts,
}

impl Ask {
    fn done<'s>(self, scope: &'s Scope<'s, '_>, reach: &'s Reach<'_>) -> Result<Value> {
        let Reach { computer, pulsar, version, own, places } = reach;
        let of_account = |act| accounts::act_on(computer, act).map(|said| json!({"done": said}));
        match self {
            Ask::Version => Ok(json!({"version": version})),
            Ask::Repositories => pulsar.repos(Repos::List),
            Ask::Pause { repo } => pulsar.repos(Repos::Pause { repo }),
            Ask::Resume { repo, reason } => pulsar.repos(Repos::Resume { repo, reason }),
            Ask::Accounts => Ok(accounts::view(computer)),
            Ask::Account { repo, folder } => of_account(accounts::Act::Account { repo, folder }),
            Ask::Wait { repo } => of_account(accounts::Act::Wait { repo }),
            // The loop started it already.
            Ask::Check | Ask::Health => Ok(own.checked()),
            Ask::Repair { repo, act } => {
                let Some((_, short)) = pulsar.repositories().into_iter().find(|(full, _)| *full == repo) else {
                    return fail("this repository is not linked on this computer");
                };
                pulsar.repair(&short, &act).map_or_else(fail, |()| Ok(json!({"done": "Repaired."})))
            }
            Ask::Phones => pulsar.phones(Phones::List),
            Ask::Page => pulsar.phones(Phones::Page),
            Ask::Form { name } => pulsar.phones(Phones::Form { name: &name, open: true }),
            Ask::AddPhone { name, token, letters } => pulsar.phones(Phones::Add { name: &name, token: &token, letters: &letters }),
            Ask::WhatFollows { name } => pulsar.phones(Phones::WhatFollows { name: &name }),
            Ask::LockOut { name } => pulsar.phones(Phones::LockOut { name: &name }),
            // The computer keeps the name that it has, or gets a free one.
            Ask::PutOn { repo, create, code } => pulsar.phones(Phones::PutOn { repo, name: String::new(), create, code }),
            Ask::TakeOff { repo } => pulsar.phones(Phones::TakeOff { repo }),
            Ask::Versions => Ok(own.view(*pulsar)),
            // The loop started it already.
            Ask::Change(_) => Ok(json!({"started": true})),
            Ask::Found => pulsar.repos(Repos::Found),
            Ask::FromGithub => pulsar.repos(Repos::FromGithub),
            Ask::Where { repo } => pulsar.repos(Repos::Where { repo }),
            Ask::Clone { repo } => pulsar.repos(Repos::Clone { repo }),
            Ask::Link { folder } => pulsar.repos(Repos::Link { folder }),
            Ask::Linking => pulsar.repos(Repos::Progress),
            Ask::Answer { question, yes } => pulsar.repos(Repos::Answer { question, yes }),
            Ask::StopLink => pulsar.repos(Repos::StopLink),
            Ask::OpenMerge => pulsar.repos(Repos::OpenMerge),
            Ask::Look { repo } => pulsar.repos(Repos::Look { repo }),
            Ask::Open { look, change } => pulsar.repos(Repos::Open { look, change }),
            Ask::Accept { look, branch } => pulsar.repos(Repos::Accept { look, branch }),
            Ask::WhatGoes { repo } => pulsar.repos(Repos::WhatGoes { repo }),
            Ask::Remove { repo, seen } => pulsar.repos(Repos::Remove { repo, seen }),
            Ask::Places => Ok(places.view(computer)),
            Ask::Place(act) => {
                let began = places.begin(scope, computer, act);
                let lines: Vec<&str> = began["lines"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                if began["ok"] == true { Ok(json!({"done": lines.join("\n")})) } else { fail(lines.join("\n")) }
            }
        }
    }
}

/// Answer each line of `input` on `output`, until the client closes its end. A slow answer keeps no other one waiting.
pub fn pipe(computer: &Computer, pulsar: &dyn Pulsar, version: &str, input: impl BufRead, output: impl Write + Send) {
    let (mut input, output, working) = (input, Mutex::new(output), AtomicUsize::new(0));
    let reach = Reach { computer, pulsar, version, own: Screen::default(), places: places::Acts::default() };
    let say = |answer: Value| {
        let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
        // A client that is gone reads nothing, and the loop below ends by itself.
        let _ = output.write_all(format!("{answer}\n").as_bytes()).and_then(|()| output.flush());
    };
    thread::scope(|scope| {
        loop {
            let mut line = Vec::new();
            match input.by_ref().take(LINE_MOST).read_until(b'\n', &mut line) {
                Ok(1..) if line.ends_with(b"\n") => {}
                _ => return, // the end, half a line, or one that is too long
            }
            let Ok(Line { id, ask }) = serde_json::from_slice(&line) else {
                say(json!({"id": null, "fault": "this pulsar does not know that question"}));
                continue;
            };
            if working.fetch_add(1, Ordering::SeqCst) >= AT_ONCE {
                working.fetch_sub(1, Ordering::SeqCst);
                say(json!({"id": id, "fault": "too much at once: try again"}));
                continue;
            }
            // Only this loop starts one of these, so no two run at once.
            let start = match &ask {
                Ask::Check => Some(itself::Act::Health {}),
                Ask::Change(act) => Some(*act),
                _ => None,
            };
            if let Some(act) = start {
                let began = reach.own.act(scope, pulsar, act);
                if began["ok"] != true {
                    say(json!({"id": id, "fault": began["lines"][0]}));
                    working.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
            }
            let (say, working, reach) = (&say, &working, &reach);
            scope.spawn(move || {
                say(match ask.done(scope, reach) {
                    Ok(answer) => json!({"id": id, "answer": answer}),
                    Err(fault) => json!({"id": id, "fault": fault.to_string()}),
                });
                working.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    // A link has a thread of its own. It stops where it waits, and a step that it does now ends first.
    if pulsar.linking() {
        let _ = pulsar.repos(Repos::StopLink);
    }
    while pulsar.linking() {
        thread::sleep(Duration::from_millis(100));
    }
}
