//! `pulsar open`: the local app in the browser of this computer, and what of pulsar the app reaches.
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::{Command as Process, Stdio};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use base::computer::{Hear, in_session_of_an_agent, variable};
use base::text::{one_spaced, plain_line};
use base::version::Version;
use base::{Computer, Result, claude_code, fail, install, release, routines, runs, told};
use github::download;
use page::medium::FileName;
use page::overview::{self, Ask, Kind};
use page::store::Store;
use serde_json::{Value, json};
use setup::doctor::{self, Act, Found, Line, Repair};

use crate::on_github::{board_of, handover};
use crate::repositories::Repositories;
use crate::{phones, tell, terminal, window};

/// The words with which this program serves the app in the background.
const SERVE: [&str; 2] = ["open", "--serve"];
/// How many runs of a squad the app shows, as `pulsar logs` does.
const RUNS: usize = 5;
/// How long the start screen waits for GitHub when it asks for fresh answers.
const GITHUB: Duration = Duration::from_secs(20);
/// How long what a look for repairs found holds. Each look asks GitHub many things.
const REPAIRS_HOLD: Duration = Duration::from_secs(10 * 60);
/// How long the installed program gets to open the app after it took the place of this one.
const OPEN: Duration = Duration::from_secs(30);

/// `in_browser`: the person wants no window.
pub fn open(computer: &Computer, in_browser: bool) -> Result<()> {
    let Some(browser) = terminal::browser() else {
        computer.tell("no screen here: run `pulsar open` at the computer where you sit, and the app opens in its browser");
        return Ok(());
    };
    if !in_browser && window::open(computer)? {
        computer.tell("the window of pulsar is open. It hides beside the clock");
        return Ok(());
    }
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
    app::serve(computer, &Here::new(computer, true)?, env!("CARGO_PKG_VERSION"), shorter.map_or(app::IDLE, |time| time.min(app::IDLE)))
}

/// The process behind the window of the Pulsar client: it answers on its own input and output.
pub fn pipe(computer: &Computer) -> Result<()> {
    app::pipe(computer, &Here::new(computer, false)?, env!("CARGO_PKG_VERSION"), std::io::stdin().lock(), std::io::stdout());
    Ok(())
}

/// The repairs that each repository can have now, with the words for the person.
type Repairs = BTreeMap<String, Vec<(Act, String)>>;

struct Here<'a> {
    computer: &'a Computer,
    program: PathBuf,
    /// Whether a new version opens its app in the browser. The window of the client starts the new program itself.
    opens: bool,
    repairs: Mutex<Repairs>,
    /// When the repairs were looked for last.
    looked: Mutex<Option<Instant>>,
    /// What the last look for an update found.
    update: Mutex<Option<install::Look>>,
    /// Held while the app hands a task over, tells a squad or gives an order: two presses do one act.
    acting: Mutex<()>,
    repositories: Repositories,
}

impl<'a> Here<'a> {
    fn new(computer: &'a Computer, opens: bool) -> Result<Here<'a>> {
        Ok(Here {
            computer,
            program: computer.running()?,
            opens,
            repairs: Mutex::default(),
            looked: Mutex::default(),
            update: Mutex::default(),
            acting: Mutex::default(),
            repositories: Repositories::new(),
        })
    }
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

    fn acting(&self) -> std::sync::MutexGuard<'_, ()> {
        self.acting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn update(&self) -> std::sync::MutexGuard<'_, Option<install::Look>> {
        self.update.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Change the version. `own` tells its lines to `hear`, and so does a program that it starts.
    fn changed(&self, own: &Computer, act: app::Act, hear: &Hear) -> Result<()> {
        let mut said = |line: &str| hear(&plain_line(line));
        let before = install::installed_version(own);
        // The file of the program that is installed before this act: it can take its own version back.
        let was = own.installed().canonicalize().ok();
        let done = match act {
            app::Act::LookForUpdate {} => {
                *self.update() = None;
                if let Some(missing) = install::plugin_missing(own) {
                    return fail(missing);
                }
                install::look(own, release::KEYS, Some(&mut said)).map(|found| {
                    own.tell("the plugin is up to date now. No program was installed");
                    *self.update() = Some(found);
                })
            }
            app::Act::Update {} => {
                let Some(found) = self.update().take().filter(|found| found.newer.is_some()) else {
                    return fail("no newer version was found: look for an update first");
                };
                own.tell("downloads and installs the program");
                let done = install::take(own, &found, &download::file, release::KEYS, Some(&mut said));
                if done.is_err() {
                    *self.update() = Some(found);
                }
                done
            }
            app::Act::GoBack {} => {
                *self.update() = None;
                install::back(own)
            }
            app::Act::Health {} => Ok(()),
        };
        // Also after a fault: the program can be in its place, and only what follows it failed.
        let now = install::installed_version(own);
        if now != before {
            self.open_installed(before.zip(was), now, hear);
        }
        done
    }

    /// The app of the program that is installed now, in a new tab. This app goes on with the old program. `was` is the
    /// version before the act, with the file of its program.
    fn open_installed(&self, was: Option<(Version, PathBuf)>, now: Option<Version>, hear: &Hear) {
        // A version that is older than the one before can have no app, and no `open`.
        let back = was.filter(|(was, _)| now.as_ref().is_some_and(|now| now < was));
        let now = now.map_or_else(|| "that is installed".to_string(), |now| now.to_string());
        if !self.opens {
            if let Some((was, program)) = back {
                let program = program.display();
                hear(&format!(
                    "version {now} may not know this window. To take version {was} again, run `{program} update --back` in a terminal"
                ));
            }
            return;
        }
        let mut command = Process::new(self.computer.installed());
        command.arg("open").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let opened = command.spawn().is_ok_and(|mut child| {
            let _ = base::programs::ends_by(&mut child, Instant::now() + OPEN);
            let _ = child.kill(); // one that ended needs none
            child.wait().is_ok_and(|status| status.success())
        });
        hear(&match back {
            _ if opened => format!("the app of version {now} opens in a new tab. Close this tab"),
            Some((was, program)) => format!(
                "the app of version {now} did not open: that version may have no app. Close this tab. To take version {was} \
                 again, run `{} update --back` in a terminal, and then `pulsar open`",
                program.display()
            ),
            None => format!("the app of version {now} did not open. Close this tab, and run `pulsar open` in a terminal"),
        });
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
        let needs = all.needs.iter().map(|one| {
            // A summary and a title are text that an agent can write, so no command of theirs is copied.
            let own = one.squad.is_none() && one.kind != Kind::Question;
            let unquoted: Vec<String> = one.squad.iter().flat_map(|_| app::mentioned(&one.text)).collect();
            let commands = app::quoted(&one.text).chain(unquoted.iter().map(String::as_str)).chain([one.next.as_str()]);
            let steps = app::steps(commands, own);
            let squad = one.squad.as_ref().map(|squad| json!({"id": squad.id, "name": squad.name}));
            json!({"repo": one.repo, "text": one.text, "since": since(one.since), "next": one.next, "squad": squad,
                   "screens": steps.screens, "commands": steps.commands})
        });
        let news = all.news.iter().map(|one| {
            let steps = app::steps(app::quoted(&one.text), true);
            json!({"repo": one.repo, "text": one.text, "news": one.note.0, "since": one.note.1,
                   "screens": steps.screens, "commands": steps.commands})
        });
        let repos = all.repos.iter().map(|one| {
            let steps = app::steps(one.faults.iter().flat_map(|fault| app::quoted(fault)), true);
            json!({"name": one.name, "on": one.on, "constellations": one.constellations, "at_work": one.at_work,
                   "paused": one.paused, "waits_until": since(one.waits_until), "faults": one.faults,
                   "screens": steps.screens, "commands": steps.commands})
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

    fn board(&self, repo: &str) -> Result<Value> {
        // The app of a person alone: a session is told by `pulsar board` what its role may see.
        if in_session_of_an_agent() {
            return fail("the board of this computer is the owner's; an agent's session does not read it");
        }
        let board = board_of(self.computer, &self.checkout(repo), Some(repo), None)?;
        // Each squad can be told something. A task can go only to one with a builder.
        let routines = routines::of(self.computer, repo);
        let squads: BTreeSet<&str> = routines.iter().filter_map(|routine| routine.constellation()).collect();
        let builders: Vec<Value> = routines
            .iter()
            .filter_map(|routine| {
                let members = routines::members(self.computer, routine).ok()?;
                let builder = members.iter().find(|member| member.text("can") == "code")?;
                Some(json!({"squad": routine.constellation()?, "agent": builder.agent()?}))
            })
            .collect();
        Ok(json!({
            "when": jiff::Timestamp::now().to_string(),
            "struggling": board.struggles.iter().map(|one| one.line().trim().to_string()).collect::<Vec<_>>(),
            "repeating": board.repeats.iter().map(|one| one.line().trim().to_string()).collect::<Vec<_>>(),
            "builders": builders,
            "squads": squads,
            "most": told::MOST,
            "board": board,
        }))
    }

    fn hand_over(&self, repo: &str, task: u64, squad: &str, why: &str) -> Result<Vec<String>> {
        if why.trim().is_empty() || why.contains(char::is_control) {
            return fail("give the reason in one line");
        }
        // One at a time: a second press waits, and then finds that the task has moved.
        let _one = self.acting();
        handover(self.computer, repo, task, squad, why.trim())
    }

    fn tell(&self, repo: &str, task: u64, squad: &str, text: &str) -> Result<Vec<String>> {
        if in_session_of_an_agent() {
            return fail("what a squad is told is the owner's to say; an agent's session tells none");
        }
        let _one = self.acting();
        // The same text of the person that holds still is not told twice. One of the supervisor is none of theirs.
        let line = plain_line(&one_spaced(text));
        let held = told::holding(self.computer, repo)?
            .into_iter()
            .find(|one| one.supervisor.is_none() && one.task == task && one.squad == squad && one.text == line);
        let id = match held {
            Some(one) => one.id,
            None => tell::note(self.computer, repo, squad, task, text)?,
        };
        Ok(vec![format!(
            "{id}: {squad} hears it about #{task}. A new session has it at once, and a session that runs gets it with its next \
             request. \"Take it back\" in Squads, under \"Work\", takes it back"
        )])
    }

    fn order(&self, repo: &str, task: u64, first: u64) -> Result<Vec<String>> {
        if in_session_of_an_agent() {
            return fail("which task goes first is the owner's to say; an agent's session orders none");
        }
        let _one = self.acting();
        page::order(self.computer, repo, task, first, false).map(|line| vec![line])
    }

    fn runs(&self, repo: &str, squad: &str) -> Option<Value> {
        // Only the id of a squad of this repository reaches a file.
        let routine = routines::of(self.computer, repo).into_iter().find(|routine| routine.id() == squad)?;
        let all = runs::of(self.computer, routine.id());
        let shown = all.iter().rev().take(RUNS).map(|folder| {
            let started = || {
                let name = folder.file_name().unwrap_or_default().to_string_lossy();
                runs::start_of(&name).map(|then| runs::time(&then))
            };
            match runs::record(folder) {
                Ok(Some(run)) => {
                    let summary: Vec<String> = run.text("summary").split('\n').map(plain_line).collect();
                    json!({"started": run.text("started"), "outcome": plain_line(run.text("outcome")), "summary": summary.join("\n")})
                }
                Ok(None) => json!({"started": started(), "outcome": "running or interrupted", "summary": ""}),
                Err(fault) => json!({"started": started(), "outcome": "cannot be read", "summary": plain_line(fault.first_line())}),
            }
        });
        Some(json!({"runs": shown.collect::<Vec<_>>()}))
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
        // It takes the repository's own lock, so the page's loop holds it up only while it asks about this one. The process
        // ends itself when its input closes.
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

    fn versions(&self) -> Value {
        let found = self.update().as_ref().map(
            |found| json!({"there": found.there.to_string(), "newer": found.newer.as_ref().map(ToString::to_string), "news": found.news}),
        );
        let installed = install::installed_version(self.computer);
        // With an older version installed, the command that takes the newer one again.
        let again = installed
            .as_ref()
            .filter(|installed| **installed < Version::mine())
            .and_then(|_| install::program_before(self.computer))
            .map(|program| format!("{} update --back", program.display()));
        json!({
            "running": env!("CARGO_PKG_VERSION"),
            "installed": installed.map(|version| version.to_string()),
            "again": again,
            "back": install::version_before(self.computer),
            "account": claude_code::session_account(self.computer).display().to_string(),
            "found": found,
        })
    }

    fn change_version(&self, act: app::Act, hear: &Hear) -> Result<()> {
        if in_session_of_an_agent() {
            return fail("an update is the owner's; an agent's session does not run it");
        }
        let mut own = self.computer.apart();
        let told = hear.clone();
        own.tell_to(Arc::new(move |line| told(&plain_line(line))));
        self.changed(&own, act, hear)
    }

    fn health(&self, hear: &mut dyn FnMut(app::Item)) {
        let own = self.computer.apart();
        for (full, repo) in self.repositories() {
            let item = |name: String, found, words, repair| app::Item { repo: full.clone(), name, found, words, repair };
            let mut heard = |Line { item: name, found }| {
                let (found, words, repair) = match found {
                    Found::Good(words) => ("good", words, None),
                    Found::Note(words) => ("note", words, None),
                    Found::Repaired => ("good", "repaired".to_string(), None),
                    Found::Wrong(Repair::Person(words)) => ("wrong", words, None),
                    Found::Wrong(Repair::Pulsar(act, words)) => {
                        // [`app::Pulsar::repair`] does only what stands here.
                        let mut all = self.found();
                        let mine = all.entry(repo.clone()).or_default();
                        if !mine.iter().any(|(one, _)| *one == act) {
                            mine.push((act, format!("{name}: {words}")));
                        }
                        ("wrong", words, Some(word(act)))
                    }
                };
                hear(item(name, found, words, repair));
            };
            // It listens so that no line goes to a terminal that is not there.
            let done = own.listening(|| doctor::look(&own, &self.checkout(&repo), None, false, &mut heard));
            if let Err(fault) = done {
                hear(item("the health check".into(), "wrong", fault.to_string(), None));
            }
        }
    }
}
