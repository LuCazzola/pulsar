//! `pulsar sync`: the routines and timers here, as this person's team and the repository's settings say.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

use crate::local::{self, Local};
use crate::repository::{COLLECT, CONFIG, Clone, collection};
use crate::routines::{self, Routine, agent_in};
use crate::team::{self, AGENTS, CONSTELLATIONS, Constellation, ROLES};
use crate::text::{first_sentence, one_spaced, pattern, slug};
use crate::{Computer, Fault, Result, Table, claude_code, consent, copies, fail, files, lines, places, tables};

/// What all routines of one sync have in common.
struct Sync<'a> {
    computer: &'a Computer,
    clone: &'a Clone,
    url: &'a str,
    /// `[schedule] timezone`, which each time without a zone of its own gets.
    zone: String,
    methods: Vec<String>,
    /// The branches that no agent merges into.
    owner_branches: Vec<String>,
}

type Wanted = BTreeMap<String, Routine>;

/// The command, in a checkout of the repository.
pub fn in_checkout(computer: &Computer, checkout: &Path) -> Result<()> {
    if !checkout.is_dir() {
        return Err(Fault::at(checkout, "is no folder"));
    }
    let url = routines::address_in(checkout)
        .ok_or_else(|| Fault::at(checkout, "is no git repository with an origin, so there is nothing to sync"))?;
    let repo = routines::short_name(computer, &url)?;
    repository(computer, &repo, &url)?;
    if let Some(other) = claude_code::account_mismatch(computer, &repo)? {
        computer.warn(format!("note: {other}"));
    }
    if ["env", "pem"].iter().any(|ending| !computer.config.join(format!("{repo}.app.{ending}")).is_file()) {
        computer.warn("warning: the agents have no GitHub App on this computer, so none of them runs: `pulsar app` makes it");
    }
    Ok(())
}

/// Whether the first timers of a repository would start before `pulsar setup` measured every gate on this computer: the date in
/// config.toml comes with the files, and anybody can write it. A repository that has its timers here goes on as it was.
pub fn setup_unfinished(computer: &Computer, repo: &str) -> bool {
    let ready = tables::says(setup_note(computer, repo).get("ready"));
    !ready && !routines::of(computer, repo).iter().any(|routine| routine.constellation().is_some())
}

/// What `pulsar setup` keeps of a repository on this computer, empty before it.
fn setup_note(computer: &Computer, repo: &str) -> serde_json::Map<String, Value> {
    files::note(&computer.state.join("setup").join(format!("{repo}.json")))
}

/// Whether pulsar's files are in these settings' repository: they name the agents' app, which the setup writes before its pull
/// request. It says nothing about the checks. A date without a name is from before the app.
pub fn is_linked(config: &Table) -> bool {
    tables::says(tables::table(config, "identity").get("github_app")) || is_verified(config)
}

/// The settings with what this computer measured of the checks, where the repository says nothing: the setup runs them after
/// its pull request is merged, so it cannot write their time there.
pub fn measured(computer: &Computer, repo: &str, mut settings: Table) -> Table {
    let minutes = setup_note(computer, repo).get("proof").and_then(|proof| proof["minutes"].as_i64()).unwrap_or(0);
    let known = tables::table(&settings, "ci").get("check_minutes").and_then(Value::as_f64).is_some_and(|said| said > 0.0);
    if minutes > 0 && !known {
        let ci = settings.entry("ci").or_insert_with(|| Table::new().into());
        if let Some(ci) = ci.as_object_mut() {
            ci.insert("check_minutes".into(), minutes.into());
        }
    }
    settings
}

/// Whether the settings carry a date of a test of the checks, as a setup of an older version wrote it.
pub fn is_verified(config: &Table) -> bool {
    tables::says(tables::table(config, "sandbox").get("verified"))
}

pub fn repository(computer: &Computer, repo: &str, url: &str) -> Result<()> {
    // Without GitHub this works from the last fetch. The next sync that may ask looks for what is new.
    let clone = if computer.as_fetched { Clone::as_fetched(computer, repo)? } else { Clone::open(computer, repo, url)? };
    if let Some(now) = (!computer.as_fetched).then(|| clone.moved_default()).flatten() {
        let why = format!(
            "GitHub's default branch is `{now}` now, and this computer works with `{}`: the settings and the protection of the two differ. \
             Look at who changed it, then run `pulsar accept` in a terminal",
            clone.default
        );
        consent::waits(computer, repo, &why)?;
        return fail(why);
    }
    let Some(config) = clone.config()? else { return fail(format!("no {CONFIG} on the default branch yet; sync again after it merges")) };
    let sandbox = tables::table(&config, "sandbox");
    // The proof that the checks passed is this computer's. A date is the proof of an older setup.
    if !is_verified(&config) && !setup_note(computer, repo).contains_key("proof") {
        return fail("the checks did not pass on this computer yet: run `pulsar setup` in the repository");
    }
    if setup_unfinished(computer, repo) {
        return fail("the setup is not finished on this computer, so no agent starts here: run `pulsar setup` in the repository");
    }
    let open = places::problems(computer, sandbox);
    if !open.is_empty() {
        return fail(format!("the settings on the default branch open what no session may have, so nothing starts: {}", open.join("; ")));
    }
    consent::check(computer, &clone)?;
    let sync = Sync {
        computer,
        clone: &clone,
        url,
        zone: tables::text(tables::table(&config, "schedule"), "timezone").to_string(),
        methods: team::methods(computer, repo)?,
        owner_branches: tables::owner_branches(&config)?,
    };
    let mut wanted = sync.agents()?;
    sync.constellations(&mut wanted)?;
    let given = local::read(computer, repo)?;
    sync.made_here(&mut wanted, &given)?;
    // The routines of a copy are no part of what the files make: a sync takes none of them away.
    let existing = routines::of(computer, repo).into_iter().filter(|routine| routine.copy().is_none());
    let existing: Wanted = existing.map(|routine| (routine.id().to_string(), routine)).collect();
    for (id, routine) in &mut wanted {
        // An `off` from before 0.3 holds until `pulsar set <x>.enabled on`. A value from this computer's file ends with its line.
        let on = existing.get(id).is_none_or(|old| old.local().contains_key("enabled") || old.enabled());
        routine.0.insert("enabled".into(), on.into());
    }
    sync.apply_local(&mut wanted, given)?;
    sync.write(&wanted, &existing)?;
    copies::refresh(computer, repo)
}

impl Sync<'_> {
    fn id(&self, name: &str) -> String {
        format!("{}-{}", self.clone.repo, slug(name))
    }

    /// A schedule with its time zone. A fault when systemd does not know it.
    fn time(&self, schedule: &str) -> Result<String> {
        static ZONED: LazyLock<Regex> = LazyLock::new(|| pattern("[A-Za-z]+/[A-Za-z_]+$|UTC$"));
        if schedule.is_empty() {
            return Ok(String::new());
        }
        let own = self.zone.is_empty() || ZONED.is_match(schedule);
        let zoned = if own { schedule.to_string() } else { format!("{schedule} {}", self.zone) };
        self.computer.timer.check(&zoned)?;
        Ok(zoned)
    }

    fn agents(&self) -> Result<Wanted> {
        let mut wanted = Wanted::new();
        for (name, source) in team::files_of(self.computer, &self.clone.repo, AGENTS)? {
            let (settings, body) = team::parse_agent(&source.text);
            let wrong = |what: String| Fault::new(format!("{}: {what}", source.place));
            let text = |key: &str| settings.get(key).map_or("", String::as_str);
            let number = |key: &str, usual: i64| match settings.get(key) {
                None => Ok(usual),
                Some(text) => text.parse::<i64>().map_err(|_| wrong(format!("`{key}` is a whole number, not '{text}'"))),
            };
            let agent = if text("name").is_empty() { &name } else { text("name") };
            let can = settings.get("can").map_or("code", String::as_str);
            if !ROLES.contains(&can) {
                return Err(wrong(format!("`can` must be one of {}, not '{can}'", ROLES.join(", "))));
            }
            if settings.get("harness").is_some_and(|harness| harness != claude_code::ID) {
                return Err(wrong(format!("`harness` is one of {}, not '{}'", claude_code::ID, text("harness"))));
            }
            let id = self.id(agent);
            let mut routine = Table::new();
            for (key, value) in [
                ("id", id.as_str()),
                ("repo", &self.clone.repo),
                ("url", self.url),
                ("agent", agent),
                ("can", can),
                ("method", text("method")),
                ("schedule", &self.time(text("schedule")).map_err(|fault| wrong(fault.to_string()))?),
                ("model", text("model")),
                ("effort", text("effort")),
                // What the agent is for, in its own first sentence: shown to the human, never run.
                ("about", &first_sentence(&one_spaced(body)).chars().take(200).collect::<String>()),
            ] {
                routine.insert(key.into(), value.into());
            }
            routine.insert("max_minutes".into(), number("max_minutes", 120)?.into());
            routine.insert("max_tasks".into(), number("max_tasks", 1)?.into());
            if !text("harness").is_empty() {
                routine.insert("harness".into(), text("harness").into());
            }
            if !text("max_tries").is_empty() {
                routine.insert("max_tries".into(), number("max_tries", 1)?.into());
            }
            wanted.insert(id, Routine(routine));
        }
        Ok(wanted)
    }

    /// Bring a branch of pulsar's own in step with the default branch. That is a push, so without GitHub it is left for the
    /// next sync that may ask.
    fn keep_in_step(&self, target: &str) -> Result<()> {
        if self.computer.as_fetched { Ok(()) } else { self.clone.follow_default(self.computer, target) }
    }

    /// Agents that run one after another, in order, on one schedule.
    fn constellations(&self, wanted: &mut Wanted) -> Result<()> {
        let (computer, clone) = (self.computer, self.clone);
        let known: Vec<String> = wanted.values().filter_map(Routine::agent).map(slug).collect();
        let taken = lines::state_labels(clone.text(".skills/azimuth/azimuth.toml")?.as_deref());
        // Each target that this pass has looked at. Constellations share them, and a look costs starts of git.
        let mut seen = BTreeSet::new();
        for (name, source) in team::files_of(computer, &clone.repo, CONSTELLATIONS)? {
            let wrong = |what: String| Fault::new(format!("{}: {what}", source.place));
            let id = self.id(&name);
            if wanted.contains_key(&id) {
                return Err(wrong(format!("an agent already has the name '{name}'")));
            }
            let spec = Constellation::read(&source, &known, &self.methods, &taken)?;
            let target = if spec.target.is_empty() { COLLECT } else { &spec.target };
            if !seen.contains(target) {
                if collection(target) {
                    // Pulsar's own: made when it is not there, and kept in step with the default branch.
                    self.keep_in_step(target).map_err(|fault| wrong(fault.to_string()))?;
                }
                // Without GitHub, a branch of pulsar's own that is not made yet waits for the next sync.
                let later = computer.as_fetched && collection(target);
                if !later && !clone.has(&format!("refs/remotes/origin/{target}")) {
                    return Err(wrong(format!("target branch '{target}' does not exist on the remote")));
                }
                seen.insert(target.to_string());
            }
            if self.owner_branches.iter().any(|branch| branch == target) {
                return Err(wrong(format!(
                    "its target '{target}' is an owner branch (`[merge] owner_branches`), which no agent merges into; \
                     give the constellation another target, or take the branch off the list"
                )));
            }
            let rounds = if spec.again.is_empty() && spec.lines.is_empty() { 1 } else { spec.max_rounds };
            let mut routine = json!({"id": id, "repo": clone.repo, "url": self.url, "constellation": name, "description": spec.description,
                                     "agents": spec.agents(), "loop": spec.again, "max_rounds": rounds, "target": target, "runs": spec.runs,
                                     "schedule": self.time(&spec.schedule).map_err(|fault| wrong(fault.to_string()))?, "prefer": spec.prefer});
            for (key, value) in &spec.strict {
                routine[key] = json!(value);
            }
            if !spec.lines.is_empty() {
                routine["first"] = json!(spec.first);
                routine["lines"] = json!(spec.lines);
            }
            wanted.insert(id, routine_of(routine));
        }
        Ok(())
    }

    /// The constellations that this computer alone has, leaves out, or runs with other agents.
    fn made_here(&self, wanted: &mut Wanted, given: &Local) -> Result<()> {
        for (name, table) in &given.constellations {
            let id = self.id(name);
            let there = wanted.get(&id);
            if table.removed() {
                if there.is_some_and(|routine| routine.constellation().is_some()) {
                    wanted.remove(&id);
                } else if table.order().is_none() {
                    self.nobody_has("constellation", name);
                }
                continue;
            }
            let Some(order) = table.order() else { continue };
            let agent = |name: &str| wanted.get(&self.id(name)).filter(|routine| routine.agent().is_some());
            let problem = if there.is_some_and(|routine| routine.agent().is_some()) {
                Some(format!("an agent has the name '{name}'"))
            } else if let Some(unknown) = order.iter().find(|name| agent(name).is_none()) {
                Some(format!("there is no agent '{unknown}'"))
            } else if there.is_none() {
                self.keep_in_step(COLLECT).err().map(|fault| fault.to_string())
            } else {
                None
            };
            if let Some(problem) = problem {
                self.computer.tell(format!("note: this machine's agents of '{name}' are left out: {problem}"));
                continue;
            }
            let mut ours = there.cloned().unwrap_or_else(|| {
                routine_of(json!({"id": id, "repo": self.clone.repo, "url": self.url, "constellation": name,
                                  "description": tables::text(&table.table, "description"), "agents": [], "loop": [], "max_rounds": 1,
                                  "schedule": "", "target": COLLECT, "runs": 1, "prefer": [], "own": true}))
            });
            let (before, again, own_lines) = (ours.names("agents"), ours.names("loop"), ours.lines());
            if !before.is_empty() {
                ours.0.insert("changed".into(), true.into());
            }
            if !own_lines.is_empty() {
                let (first, own_lines) = lines::reorder(&ours.names("first"), &own_lines, &order);
                ours.0.insert("first".into(), json!(first));
                ours.0.insert("lines".into(), json!(own_lines));
            } else {
                let now = lines::loop_of(&again, &order, |name| agent(name).map_or("", |routine| routine.text("can")).to_string());
                if again.is_empty() || now != again {
                    ours.0.insert("max_rounds".into(), if now.is_empty() { 1 } else { 3 }.into());
                    ours.0.insert("loop".into(), json!(now));
                }
            }
            ours.0.insert("agents".into(), json!(lines::with_methods(&order, &before)));
            wanted.insert(id, ours);
        }
        Ok(())
    }

    /// Say that this computer's file names an agent or a constellation that is not here.
    fn nobody_has(&self, kind: &str, name: &str) {
        let file = local::path(self.computer, &self.clone.repo);
        self.computer.tell(format!("note: {} sets the {kind} '{name}', and there is none of that name", file.display()));
    }

    /// Put this computer's settings over those of the team, and keep the team's value of each in `local`. What an agent has in
    /// one constellation only is put on at each session.
    fn apply_local(&self, wanted: &mut Wanted, given: Local) -> Result<()> {
        let file = local::path(self.computer, &self.clone.repo);
        for (name, table) in given.agents {
            local::check_method(&table, &self.methods)?;
            match wanted.get_mut(&self.id(&name)).filter(|routine| routine.agent().is_some()) {
                Some(routine) => put_over(routine, table),
                None => self.nobody_has("agent", &name),
            }
        }
        for (name, own) in given.constellations {
            let id = self.id(&name);
            if own.removed() || own.order().is_some() && !wanted.contains_key(&id) {
                continue;
            }
            own.agents.values().try_for_each(|agent| local::check_method(agent, &self.methods))?;
            let Some(routine) = wanted.get_mut(&id).filter(|routine| routine.constellation().is_some()) else {
                self.nobody_has("constellation", &name);
                continue;
            };
            let members: Vec<String> = routine.names("agents").iter().map(|member| slug(agent_in(member))).collect();
            for agent in own.agents.keys().filter(|agent| !members.contains(agent)) {
                self.computer.tell(format!("note: {} sets '{agent}' for '{name}', which does not run it", file.display()));
            }
            let mut table = own.table;
            table.retain(|key, _| !local::MADE_KEYS.contains(&key.as_str()));
            if let Some(schedule) = table.get_mut("schedule") {
                *schedule = self.time(schedule.as_str().unwrap_or(""))?.into();
            }
            if table.contains_key("max_rounds") && routine.names("loop").is_empty() && routine.lines().is_empty() {
                self.computer.tell(format!("note: {name}.max_rounds has no effect: the constellation has no `loop` and no `[branches]`"));
                table.remove("max_rounds");
            }
            put_over(routine, table);
        }
        Ok(())
    }

    fn write(&self, wanted: &Wanted, existing: &Wanted) -> Result<()> {
        let computer = self.computer;
        // A person reads the agents first, then the team's constellations, then those of this computer alone.
        let mut lines: Vec<(&String, &Routine)> = wanted.iter().collect();
        lines.sort_by_key(|(_, routine)| (routine.constellation().is_some(), routine.0.contains_key("own")));
        for (id, routine) in lines {
            let old = existing.get(id);
            if old.is_none() && routines::path_of(computer, id).exists() {
                // A damaged file of this name is nobody's, and is written again.
                if let Some(other) = routines::load(computer, id).ok().filter(|other| other.repo() != self.clone.repo) {
                    return fail(format!("the name {id} is taken here by {}: give this agent or constellation another name", other.repo()));
                }
            }
            let action = match old {
                Some(old) if old == routine && computer.timer.current(id) => "unchanged",
                Some(_) => "update",
                None => "create",
            };
            if action != "unchanged" {
                routines::save(computer, routine)?;
            }
            let schedule = Some(routine.text("schedule")).filter(|time| !time.is_empty()).unwrap_or("(no schedule)");
            computer.tell(format!("{action:10} {id:30} {schedule}"));
        }
        for id in existing.keys().filter(|id| !wanted.contains_key(*id)) {
            routines::delete(computer, id)?;
            let kept = routines::removed_path(computer, id);
            computer.tell(format!("{:10} {id:30} nothing makes it any more. Kept: {}", "remove", kept.display()));
        }
        Ok(())
    }
}

fn routine_of(value: Value) -> Routine {
    let Value::Object(table) = value else { return Routine::default() };
    Routine(table)
}

fn put_over(routine: &mut Routine, table: Table) {
    if table.is_empty() {
        return;
    }
    let usual = |key: &String| routine.0.get(key).cloned().unwrap_or_else(|| if key == "enabled" { true.into() } else { "".into() });
    let before: Table = table.keys().map(|key| (key.clone(), usual(key))).collect();
    routine.0.insert("local".into(), before.into());
    routine.0.extend(table);
}
