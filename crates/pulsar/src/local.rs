//! `pulsar open`: the local app in the browser of this computer, and what of pulsar the app reaches.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command as Process, Stdio};
use std::sync::{Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use base::computer::variable;
use base::{Computer, Result, fail, routines};
use page::medium::FileName;
use page::overview::{self, Ask};
use page::store::Store;
use serde_json::{Value, json};
use setup::doctor::{self, Act};

use crate::repositories::Repositories;
use crate::{phones, terminal};

/// The words with which this program serves the app in the background.
const SERVE: [&str; 2] = ["open", "--serve"];
/// How long the start screen waits for GitHub when it asks for fresh answers.
const GITHUB: Duration = Duration::from_secs(20);
/// How long what a look for repairs found holds. Each look asks GitHub many things.
const REPAIRS_HOLD: Duration = Duration::from_secs(10 * 60);

pub fn open(computer: &Computer) -> Result<()> {
    let Some(browser) = terminal::browser() else {
        computer.tell("no screen here: run `pulsar open` at the computer where you sit, and the app opens in its browser");
        return Ok(());
    };
    let port = app::start(computer, &computer.running()?, &SERVE)?;
    let page = app::ticket(computer, port)?;
    // The browser gets the name of the file, never the code: each user can read a command line.
    if !terminal::open(&browser, &page.display().to_string()) {
        app::forget(computer, &page)?;
        return fail(format!("{} did not open. Set BROWSER to the program of your browser, then run `pulsar open` again", browser[0]));
    }
    computer.tell("the app is open in your browser");
    Ok(())
}

/// The process behind `open`. A test can make its time shorter, never longer.
pub fn serve(computer: &Computer) -> Result<()> {
    let shorter = variable("PULSAR_APP_IDLE_SECONDS").and_then(|seconds| seconds.parse().ok()).map(Duration::from_secs);
    let here = Here {
        computer,
        program: computer.running()?,
        repairs: Mutex::default(),
        looked: Mutex::default(),
        repositories: Repositories::new(),
    };
    app::serve(computer, &here, env!("CARGO_PKG_VERSION"), shorter.map_or(app::IDLE, |time| time.min(app::IDLE)))
}

/// The repairs that each repository can have now, with the words for the person.
type Repairs = BTreeMap<String, Vec<(Act, String)>>;

struct Here<'a> {
    computer: &'a Computer,
    program: PathBuf,
    repairs: Mutex<Repairs>,
    /// When the repairs were looked for last.
    looked: Mutex<Option<Instant>>,
    repositories: Repositories,
}

/// The word of each repair in an address of the app.
fn word(act: Act) -> &'static str {
    match act {
        Act::Labels => "labels",
        Act::Milestone => "milestone",
        Act::State => "state",
        Act::PageTimer => "page-timer",
    }
}

impl Here<'_> {
    /// The clone of a linked repository that pulsar keeps here.
    fn checkout(&self, repo: &str) -> PathBuf {
        self.computer.state.join("repos").join(repo).join("base")
    }

    fn found(&self) -> std::sync::MutexGuard<'_, Repairs> {
        // A thread that panicked left whole values: each is written in one step.
        self.repairs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl app::Pulsar for Here<'_> {
    fn start(&self, fresh: bool) -> Value {
        let all = if fresh {
            overview::look(self.computer, &Ask { program: &self.program, within: GITHUB })
        } else {
            overview::kept(self.computer)
        };
        let since = |time: Option<jiff::Timestamp>| time.map(|time| time.to_string());
        let needs = all.needs.iter().map(|one| json!({"repo": one.repo, "text": one.text, "since": since(one.since), "next": one.next}));
        let news = all.news.iter().map(|one| json!({"repo": one.repo, "text": one.text, "news": one.note.0, "since": one.note.1}));
        let repos = all.repos.iter().map(|one| {
            json!({"name": one.name, "on": one.on, "constellations": one.constellations, "at_work": one.at_work,
                   "paused": one.paused, "waits_until": since(one.waits_until), "faults": one.faults})
        });
        let repairs: Vec<Value> = self
            .found()
            .iter()
            .flat_map(|(repo, all)| all.iter().map(move |(act, words)| json!({"repo": repo, "act": word(*act), "words": words})))
            .collect();
        json!({"needs": needs.collect::<Vec<_>>(), "news": news.collect::<Vec<_>>(), "repos": repos.collect::<Vec<_>>(),
               "repairs": repairs, "unread": all.unread})
    }

    fn look_for_repairs(&self) {
        // Held during the look. Another tab does not wait for it: it finds what it brought at its next read.
        let mut looked = match self.looked.try_lock() {
            Ok(looked) => looked,
            Err(TryLockError::Poisoned(broken)) => broken.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        if looked.is_some_and(|then| then.elapsed() < REPAIRS_HOLD) {
            return;
        }
        for (_, repo) in self.repositories() {
            // A look that fails leaves what was found before: the trouble is told by `status`.
            if let Ok(found) = doctor::repairable(self.computer, &self.checkout(&repo)) {
                self.found().insert(repo, found);
            }
        }
        *looked = Some(Instant::now());
    }

    fn repos(&self, asked: app::Repos) -> Result<Value> {
        self.repositories.answer(self.computer, asked)
    }

    fn linking(&self) -> bool {
        self.repositories.busy()
    }

    fn phones(&self, asked: app::Phones<'_>) -> Result<Value> {
        phones::answer(self.computer, asked)
    }

    fn repositories(&self) -> Vec<(String, String)> {
        let mut all = BTreeMap::new();
        for routine in routines::all(self.computer) {
            let full = routines::full_name(routine.text("url"));
            if !full.is_empty() {
                all.insert(full, routine.repo().to_string());
            }
        }
        all.into_iter().collect()
    }

    fn state(&self, repo: &str) -> Result<Value> {
        page::state_here(self.computer, repo)
    }

    fn media(&self, repo: &str, name: &str) -> Option<Vec<u8>> {
        // A name of any other form, such as a path, is none.
        let file = Store::of(self.computer, repo).place_of(&FileName::read(name)?);
        std::fs::read(file).ok()
    }

    fn request(&self, repo: &str, body: &[u8]) -> std::result::Result<String, String> {
        requests::local_request(self.computer, repo, body).map_err(|no| no.0)
    }

    fn repair(&self, repo: &str, act: &str) -> std::result::Result<(), String> {
        let asked = self.found().get(repo).and_then(|all| all.iter().map(|(one, _)| *one).find(|one| word(*one) == act));
        let Some(asked) = asked else { return Err("Nothing of this kind waits for a repair.".into()) };
        doctor::repair(self.computer, &self.checkout(repo), asked).map_err(|fault| fault.first_line().to_string())?;
        if let Some(all) = self.found().get_mut(repo) {
            all.retain(|(one, _)| *one != asked);
        }
        Ok(())
    }

    fn refresh(&self, repo: &str) {
        // The page's loop writes the same files while it holds this lock. The process ends itself when its input closes.
        let Ok(Some(_alone)) = page::PageLock::hold(self.computer, false) else { return };
        let mut command = Process::new(&self.program);
        command.args(["status", "--all", "--refresh", repo]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        if let Ok(mut child) = command.spawn() {
            let _ = base::programs::ends_by(&mut child, Instant::now() + GITHUB);
            let _ = child.kill(); // one that ended needs none
            let _ = child.wait();
        }
    }

    fn page_file(&self, name: &str) -> Option<Vec<u8>> {
        page::site::files_of("").remove(name)
    }
}
