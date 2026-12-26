//! The repository of a setup: what is read of it, here and on GitHub. Nothing changes in it or there.
use std::path::{Path, PathBuf};

use base::consent::Shown;
use base::lines::WORK_STATES;
use base::ordered::{Json, Ordered};
use base::programs::{ASK, git, git_far};
use base::repository::{COLLECT, CONFIG, Clone, collection};
use base::sync::is_verified;
use base::team::CONSTELLATIONS;
use base::version::Version;
use base::{Computer, Fault, Result, Table, fail, files, github, local, routines, tables, team};
use serde_json::Value;

use crate::facts::Facts;
use crate::material::Material;
use crate::protection::{App, Body, Branch, Found};

/// The branch of the setup's own pull request.
pub const BRANCH: &str = "pulsar-init";
pub(crate) const AZIMUTH: &str = ".skills/azimuth/azimuth.toml";

/// The labels that a repository needs: `ci`, and those of the work states where azimuth does not make them.
pub(crate) fn wanted_labels(azimuth: bool) -> Vec<&'static str> {
    let states: &[&str] = if azimuth { &[] } else { &WORK_STATES };
    std::iter::once("ci").chain(states.iter().copied()).collect()
}

pub struct Project<'a> {
    pub computer: &'a Computer,
    material: Material,
    pub url: String,
    pub owner: String,
    pub name: String,
    /// Its name on this computer.
    pub repo: String,
    pub default: String,
    on_github: OnGithub,
    /// The answers of an earlier setup on this computer.
    pub answered: Option<Json>,
    /// Whether all its gates passed.
    finished: bool,
}

/// The default branch, as the runner's own clone has it.
enum OnGithub {
    /// No branch there, and no commit here.
    Empty,
    There(Box<There>),
}

struct There {
    clone: Clone,
    /// `config.toml` there, empty without one, and its text.
    config: Table,
    text: String,
    shown: Shown,
}

/// The protection of one branch, now and after the setup.
pub struct Protection {
    pub branch: String,
    pub now: Body,
    pub then: Body,
}

impl<'a> Project<'a> {
    /// The repository that a folder is in.
    pub fn of(computer: &'a Computer, folder: &Path) -> Result<Project<'a>> {
        let top = git(folder, &["rev-parse", "--show-toplevel"]);
        if !top.ok {
            return fail(format!("{} is not in a git repository. Make one with a GitHub remote, then run this again", folder.display()));
        }
        let root = PathBuf::from(top.text());
        let url = routines::address_in(&root).unwrap_or_default();
        let Some((owner, name)) = routines::github_name(&url) else {
            return fail(format!("the remote `origin` must be on GitHub, and it is {}", if url.is_empty() { "not set" } else { &url }));
        };
        let repo = routines::short_name(computer, &url)?;
        let here = git(&root, &["symbolic-ref", "--short", "-q", "HEAD"]).text();
        let (default, on_github) = if is_empty(&root)? {
            (here, OnGithub::Empty)
        } else {
            let clone = Clone::open(computer, &repo, &url)?;
            let shown = Shown::of(computer, &clone);
            let shown = shown.map_err(|fault| Fault::new(format!("the settings on the default branch cannot be read: {fault}")))?;
            let (text, config) = (clone.text(CONFIG)?.unwrap_or_default(), clone.config()?.unwrap_or_default());
            (clone.default.clone(), OnGithub::There(Box::new(There { clone, config, text, shown })))
        };
        let (file, mut answered, mut finished) = (record_file(computer, &repo), None, false);
        if let Some(text) = files::text(&file)? {
            let record: Json = serde_json::from_str(&text).map_err(|error| Fault::at(&file, format!("is damaged: {error}")))?;
            answered = record.get("answers").filter(|answers| says(answers)).cloned();
            finished = record.get("ready").is_some_and(says);
        }
        Ok(Project { computer, material: Material::at(&root)?, url, owner, name, repo, default, on_github, answered, finished })
    }

    fn there(&self) -> Option<&There> {
        match &self.on_github {
            OnGithub::Empty => None,
            OnGithub::There(there) => Some(there),
        }
    }

    pub fn root(&self) -> &Path {
        self.material.root()
    }

    pub fn is_empty(&self) -> bool {
        self.there().is_none()
    }

    /// `config.toml` of the default branch with its text, when the setup's files are there: then nothing in the repository is left to do.
    pub fn installed(&self) -> Option<(&Table, &str)> {
        let there = self.there()?;
        is_verified(&there.config).then_some((&there.config, &there.text))
    }

    pub fn has_azimuth(&self) -> bool {
        self.material.is_file(AZIMUTH)
    }

    pub fn facts(&self) -> Facts {
        Facts::of(self.computer, &self.material, self.has_azimuth())
    }

    /// GitHub's answer to a question about the repository.
    pub fn ask(&self, path: &str) -> Result<Value> {
        github::ask(self.root(), format!("repos/{}/{}/{path}", self.owner, self.name).trim_end_matches('/'))
    }

    /// How many people can push. 1 when GitHub does not say: the plan shows what follows from it.
    pub fn people_who_push(&self) -> usize {
        let pushes = |one: &&Value| one["permissions"]["push"] == true && one["type"] != "Bot";
        let found = self.ask("collaborators?per_page=100").ok();
        found.as_ref().and_then(Value::as_array).map_or(1, |all| all.iter().filter(pushes).count())
    }

    /// An install of another version is an update, which the setup does not do.
    pub fn refuse_other_version(&self) -> Result<()> {
        if self.root().join(".pulsar").is_dir() {
            return fail("this repository has an old `.pulsar/` folder. `/pulsar:init` moves it: this is an update, not a setup");
        }
        let have = self.there().map_or("", |there| tables::text(&there.config, "version"));
        if have.is_empty() {
            return Ok(());
        }
        let mine = Version::mine();
        let Some(theirs) = Version::of(have) else {
            return fail(format!(
                "{CONFIG} on the default branch names the version {have:?}, which is none. Correct it, then run this again"
            ));
        };
        if theirs > mine {
            return fail(format!("the repository's pulsar files are version {theirs} and this program is {mine}: update the plugin"));
        }
        // Older than what this program writes. The templates get the version of the program at its release, and not before.
        let written = tables::parse(repository::templates::CONFIG.text).ok();
        let written = written.and_then(|config| Version::of(tables::text(&config, "version"))).unwrap_or_else(Version::mine);
        if theirs < written && (self.answered.is_none() || self.finished) {
            return fail(format!(
                "pulsar {theirs} is installed here, and this is {mine}. `/pulsar:init` updates it; setup changes nothing"
            ));
        }
        Ok(())
    }

    /// The settings on the default branch that decide what runs here. A yes to the plan is a yes to them.
    pub fn settings(&self) -> Table {
        self.there().map(|there| there.shown.settings().clone()).unwrap_or_default()
    }

    /// The person said yes to the settings as they were read here. Nothing is fetched: what came since, nobody saw.
    pub(crate) fn accept_settings(&self) -> Result<()> {
        self.there().map_or(Ok(()), |there| there.shown.accept(self.computer, &there.clone))
    }

    /// Those that this computer did not accept yet, one line each.
    pub fn unaccepted(&self) -> &[String] {
        self.there().map_or(&[], |there| &there.shown.lines)
    }

    /// Whether the default branch still has what the program has itself now.
    pub fn has_older_files(&self) -> Result<bool> {
        let Some(there) = self.there() else { return Ok(false) };
        let listed = there.clone.listed(&there.clone.main())?;
        Ok(repository::cleanup::left_in(listed.iter().map(|(_, path)| path.as_str())))
    }

    /// `[environment]` of the `config.toml` that will run: the setup goes on with a `pulsar-init` that is here already, whoever
    /// made it, and that one goes before the default branch.
    pub fn environment(&self) -> Result<Table> {
        let own = || self.there().map(|there| there.config.clone()).unwrap_or_default();
        let text = if self.installed().is_some() {
            None
        } else if git(self.root(), &["symbolic-ref", "--short", "-q", "HEAD"]).text() == BRANCH {
            self.material.is_file(CONFIG).then(|| self.material.text(CONFIG))
        } else {
            Some(git(self.root(), &["show", &format!("refs/heads/{BRANCH}:{CONFIG}")])).filter(|said| said.ok).map(|said| said.text())
        };
        let config = match text {
            None => own(),
            Some(text) => tables::parse(&text)
                .map_err(|error| Fault::new(format!("{CONFIG} is not valid TOML: {error}. Correct it, or delete it and run this again")))?,
        };
        Ok(tables::table(&config, "environment").clone())
    }

    /// When each constellation starts: as this computer has it, or as usual before the first setup.
    pub fn schedules(&self) -> Result<Ordered<String>> {
        let given = local::read(self.computer, &self.repo)?.constellations;
        let new = given.is_empty() && !routines::of(self.computer, &self.repo).iter().any(|routine| routine.constellation().is_some());
        let mut out = Ordered::default();
        for (name, source) in team::files_of(self.computer, &self.repo, CONSTELLATIONS)? {
            let own = given.get(&name);
            if own.is_some_and(local::OfConstellation::removed) {
                continue;
            }
            let spec = tables::parse(&source.text).map_err(|error| Fault::new(format!("{} is not valid TOML: {error}", source.place)))?;
            let usual = if new { spec.get("usual_schedule") } else { None };
            let time = own.and_then(|own| own.table.get("schedule")).or(spec.get("schedule")).or(usual);
            out.put(&name, time.and_then(Value::as_str).unwrap_or("").into());
        }
        Ok(out)
    }

    /// The protection of each branch that pulsar holds, None when GitHub protects none of them.
    pub fn protections(&self, app: App, second_person: bool) -> Result<Option<Vec<Protection>>> {
        let of_routines = routines::of(self.computer, &self.repo).into_iter().map(|routine| routine.text("target").to_string());
        let mut agents: Vec<String> = of_routines.filter(|target| collection(target)).chain([COLLECT.to_string()]).collect();
        agents.sort();
        agents.dedup();
        let agents = agents.into_iter().map(|branch| (branch, Branch::Agents(app)));
        let mut out = Vec::new();
        for (branch, kind) in std::iter::once((self.default.clone(), Branch::Default { second_person })).chain(agents) {
            let path = format!("branches/{}/protection", github::in_address(&branch));
            match Found::of(&branch, self.ask(&path))? {
                Found::NoPlan => return Ok(None),
                Found::Is(now) => out.push(Protection { now: Body::as_it_is(&now), then: Body::as_needed(&now, kind), branch }),
            }
        }
        Ok(Some(out))
    }
}

fn says(value: &Json) -> bool {
    tables::says(Some(&serde_json::json!(value)))
}

/// What this computer keeps of the setup of a repository.
pub(crate) fn record_file(computer: &Computer, repo: &str) -> PathBuf {
    computer.state.join("setup").join(format!("{repo}.json"))
}

/// Whether there is no branch on GitHub and no commit here.
fn is_empty(root: &Path) -> Result<bool> {
    let there = git_far(root, &["ls-remote", "--heads", "origin"], ASK);
    if !there.ok || !there.text().is_empty() {
        return Ok(false); // without an answer, the clone fails next and says why
    }
    if git(root, &["rev-parse", "--verify", "-q", "HEAD"]).ok {
        return fail("the repository is empty on GitHub, and it has commits here. Push them, then run this again: git push -u origin HEAD");
    }
    Ok(true)
}
