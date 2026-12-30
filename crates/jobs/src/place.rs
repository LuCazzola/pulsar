//! The person's file of a place, `~/.config/pulsar/places/<nickname>.toml`, read strictly: with one doubt the place is not
//! used. Nothing of a repository is read here, so no merge names, adds or widens a place.
//!
//! What a person does with a place is a function here, and its test is one in [`trial`]. Each takes its questions and its
//! words from a [`Person`], so a terminal and a window of the app do the same. Whoever calls them makes sure that a person
//! is there: no act looks at that itself.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, DirBuilder};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use base::text::plain_line;
use base::text::{ascii_json, pattern, printable, sha256};
use base::{Computer, Fault, Result, Table, fail, files, tables};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::reach::Way;
use crate::there::{self, Seen, There};
use crate::{choose, store, trial};

/// `places/order.toml` says which place comes first, so no place has this nickname.
const ORDER: &str = "order";
/// What comes back from a job always has a limit: this many GB when the file names none.
const RESULT_GB: f64 = 2.0;
/// The folder of the jobs at another computer that got none: its name says nothing of the person.
const NEUTRAL: &str = "~/pulsar-jobs";

/// Who stands before pulsar for an act on a place. No act prints by itself.
pub trait Person {
    fn tell(&self, line: String);
    /// What they typed, "" for the offered answer. None when nobody answers any more.
    fn ask(&self, question: &str) -> Option<String>;
    /// Sign in. `ssh` asks questions of its own, so where they show is for the caller to say.
    fn sign_in(&self, way: &Way) -> Result<bool>;
}

fn is_nickname(text: &str) -> bool {
    static FORM: LazyLock<Regex> = LazyLock::new(|| pattern("^[a-z][a-z0-9-]{0,30}$"));
    FORM.is_match(text)
}

/// The only name of a place that agents see. It is also the name of its files, so it leads to no other folder.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Nickname(String);

impl Nickname {
    pub fn new(text: &str) -> Result<Nickname> {
        if is_nickname(text) && text != ORDER {
            return Ok(Nickname(text.into()));
        }
        fail(format!("`{text}` is no nickname: use lower-case letters, digits and -, 31 at most, and not `{ORDER}`"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Nickname {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        to.pad(&self.0)
    }
}

/// How a place is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Here,
    Ssh,
    Slurm,
}

impl Kind {
    const ALL: [Kind; 3] = [Kind::Here, Kind::Ssh, Kind::Slurm];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Here => "here",
            Kind::Ssh => "ssh",
            Kind::Slurm => "slurm",
        }
    }

    /// What may make the box at such a place.
    fn engines(self) -> &'static [Engine] {
        match self {
            Kind::Here | Kind::Ssh => &[Engine::Bwrap, Engine::Docker, Engine::Podman],
            Kind::Slurm => &[Engine::Apptainer, Engine::Bwrap],
        }
    }
}

/// What makes the closed box of a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Bwrap,
    Docker,
    Podman,
    Apptainer,
}

impl Engine {
    pub fn name(self) -> &'static str {
        match self {
            Engine::Bwrap => "bwrap",
            Engine::Docker => "docker",
            Engine::Podman => "podman",
            Engine::Apptainer => "apptainer",
        }
    }
}

/// No agent reads this.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Private {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ssh: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub folder: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub account: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub partition: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub qos: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hide: Vec<String>,
}

/// Of `cpus` and `memory_gb` a 0 is no limit, and of `gpus` and `gpu_hours_week` it says "none". Without `jobs`,
/// `hours`, `gpus`, `gpu_hours_week` and `disk_gb` no job of an agent is taken.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub jobs: f64,
    pub hours: f64,
    pub gpus: f64,
    pub cpus: f64,
    pub memory_gb: f64,
    pub gpu_hours_week: f64,
    pub disk_gb: f64,
    result_gb: f64,
}

impl Limits {
    /// Those that the person set, in words. A 0 of `gpus` and of `gpu_hours_week` says "none", so it is named too.
    pub fn named(&self) -> Vec<String> {
        let all = [
            ("jobs", self.jobs),
            ("hours", self.hours),
            ("gpus", self.gpus),
            ("cpus", self.cpus),
            ("memory gb", self.memory_gb),
            ("gpu hours week", self.gpu_hours_week),
            ("disk gb", self.disk_gb),
            ("result gb", self.result_gb),
        ];
        let says = |name: &str, value: f64| value > 0.0 || name.starts_with("gpu");
        all.iter().filter(|(name, value)| says(name, *value)).map(|(name, value)| format!("{name} {value}")).collect()
    }
}

/// What one repository may take of a place. The person gives it at a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct Share {
    /// At the same time.
    pub jobs: f64,
    /// In 7 days, 0 means none.
    pub gpu_hours_week: f64,
}

/// A place whose file has no fault. Only [`Place::read`] makes one.
#[derive(Debug, Clone)]
pub struct Place {
    name: Nickname,
    kind: Kind,
    projects: Vec<String>,
    shares: BTreeMap<String, Share>,
    about: String,
    public_log: bool,
    private: Private,
    engine: Engine,
    network: bool,
    programs: Vec<String>,
    images: BTreeMap<String, String>,
    data: BTreeMap<String, String>,
    limits: Limits,
    lacks: Vec<&'static str>,
    digest: String,
}

impl Place {
    /// The place of this name, or what is wrong in its file.
    pub fn read(computer: &Computer, name: &Nickname) -> Result<Place> {
        let file = file_of(computer, name);
        Place::checked(name, &settings_in(&file)?)
    }

    fn checked(name: &Nickname, found: &Table) -> Result<Place> {
        shaped(found, "", WHOLE)?;
        for (table, shape) in TABLES {
            shaped(tables::table(found, table), &format!("{table}."), shape)?;
        }
        let of_box = tables::table(found, "box");
        let Some(kind) = Kind::ALL.into_iter().find(|kind| kind.name() == tables::text(found, "kind")) else {
            return fail(format!("`kind` must be one of {}", Kind::ALL.map(Kind::name).join(", ")));
        };
        let private: Private = tables::get(found, "private");
        if (kind == Kind::Here) != private.ssh.is_empty() {
            return fail("`private.ssh` names the computer: a place of kind `here` has none, each other one needs it");
        }
        for (key, value) in [("ssh", &private.ssh), ("account", &private.account), ("partition", &private.partition), ("qos", &private.qos)]
        {
            if tables::table(found, "private").contains_key(key) && !is_word(value) {
                return fail(format!("`private.{key}` must be one word of letters, digits and . _ @ : -"));
            }
        }
        if kind != Kind::Here && private.folder.is_empty() {
            return fail("`private.folder` is missing: the folder there that pulsar uses for its jobs, and nothing else");
        }
        if !private.folder.is_empty() {
            one_path(&private.folder, "private.folder")?;
        }
        let Some(engine) = kind.engines().iter().copied().find(|engine| engine.name() == tables::text(of_box, "kind")) else {
            let names: Vec<&str> = kind.engines().iter().map(|one| one.name()).collect();
            return fail(format!("`box.kind` must be one of {}: no job runs without a box", names.join(", ")));
        };
        let images: BTreeMap<String, String> = tables::get(of_box, "images");
        if (engine == Engine::Bwrap) != images.is_empty() {
            return fail("`box.images`: a box of kind `bwrap` has none, each other one needs at least one");
        }
        if let Some((image, _)) = images.iter().find(|(_, pin)| !is_pinned(engine, pin)) {
            let how = match engine {
                Engine::Apptainer => "<path of the .sif file>@sha256:<hash of the file>",
                _ => "<name>@sha256:<digest>, or the id of the image, sha256:<id>",
            };
            return fail(format!("`box.images.{image}` is not pinned. Write {how}"));
        }
        let programs: Vec<String> = tables::get(of_box, "programs");
        if !programs.is_empty() && engine != Engine::Bwrap {
            return fail("`box.programs` is for a box of kind `bwrap`: with an image, the programs are in it");
        }
        programs.iter().try_for_each(|path| one_path(path, "box.programs"))?;
        let data: BTreeMap<String, String> = tables::get(found, "data");
        data.values().try_for_each(|path| one_path(path, "data"))?;
        let shares = shares_in(tables::table(found, "shares"))?;
        let part = |key: &str| found.get(key).cloned().unwrap_or_else(|| json!({}));
        let measured = ascii_json(&json!([kind.name(), part("private"), part("box"), part("data")]));
        Ok(Place {
            name: name.clone(),
            kind,
            projects: tables::get(found, "projects"),
            shares,
            about: tables::text(found, "about").into(),
            public_log: tables::get(found, "public_log"),
            private,
            engine,
            network: tables::get(of_box, "network"),
            programs,
            images,
            data,
            limits: tables::get(found, "limits"),
            lacks: lacking(tables::table(found, "limits")),
            digest: sha256(measured.as_bytes()),
        })
    }

    pub fn name(&self) -> &Nickname {
        &self.name
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// What each repository may take, by its `owner/name`.
    pub fn shares(&self) -> &BTreeMap<String, Share> {
        &self.shares
    }

    pub fn share(&self, project: &str) -> Option<Share> {
        self.shares.iter().find(|(one, _)| one.eq_ignore_ascii_case(project)).map(|(_, share)| *share)
    }

    /// The repositories of the list `projects` that have no share: the person named them, and no job of theirs is taken.
    pub fn unallowed(&self) -> impl Iterator<Item = &str> {
        self.projects.iter().map(String::as_str).filter(|one| self.share(one).is_none())
    }

    /// The person's line for the agents, as it is written. It can hold a private word.
    pub fn about(&self) -> &str {
        &self.about
    }

    /// Whether the end of a log may stand on the issue of a public repository.
    pub fn public_log(&self) -> bool {
        self.public_log
    }

    pub fn private(&self) -> &Private {
        &self.private
    }

    pub fn engine(&self) -> Engine {
        self.engine
    }

    /// Whether a job there has the network.
    pub fn network(&self) -> bool {
        self.network
    }

    /// Folders with programs that a job sees, beside those of the system.
    pub fn programs(&self) -> &[String] {
        &self.programs
    }

    /// Short name to pinned image.
    pub fn images(&self) -> &BTreeMap<String, String> {
        &self.images
    }

    /// Short name to folder.
    pub fn data(&self) -> &BTreeMap<String, String> {
        &self.data
    }

    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// The limits that the file lacks. A place with one takes no job.
    pub fn lacks(&self) -> &[&'static str] {
        &self.lacks
    }

    /// What may come back from one job, in bytes.
    pub fn result_bytes(&self) -> u64 {
        let gb = if self.limits.result_gb > 0.0 { self.limits.result_gb } else { RESULT_GB };
        (gb * 1e9) as u64
    }

    /// What `pulsar place test` measured: another way in, box or folder needs another test.
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// Whether the agents of this repository may use the place.
    pub fn serves(&self, project: &str) -> bool {
        self.share(project).is_some()
    }

    /// Whether the file names this repository at all. A refusal then says which command is missing.
    pub fn names_project(&self, project: &str) -> bool {
        self.serves(project) || self.projects.iter().any(|one| one.eq_ignore_ascii_case(project))
    }
}

/// `owner/name` of a repository.
pub fn is_repository(text: &str) -> bool {
    static FORM: LazyLock<Regex> = LazyLock::new(|| pattern("^[A-Za-z0-9][A-Za-z0-9-]*/[A-Za-z0-9_.-]+$"));
    FORM.is_match(text)
}

fn shares_in(found: &Table) -> Result<BTreeMap<String, Share>> {
    let mut shares = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for (project, share) in found {
        if !is_repository(project) || !seen.insert(project.to_lowercase()) {
            return fail(format!("`shares`: `{}` must be `owner/name`, once", printable_of(project)));
        }
        let Some(table) = share.as_object() else { return fail(format!("`shares.{project}` must be a table")) };
        shaped(table, &format!("shares.{project}."), SHARE)?;
        let number = |name: &str| table.get(name).and_then(Value::as_f64);
        let (Some(jobs), Some(gpu_hours_week)) = (number("jobs").filter(|jobs| *jobs > 0.0), number("gpu_hours_week")) else {
            return fail(format!("`shares.{project}` needs `jobs`, above 0, and `gpu_hours_week`"));
        };
        shares.insert(project.clone(), Share { jobs, gpu_hours_week });
    }
    Ok(shares)
}

fn printable_of(text: &str) -> String {
    base::text::plain_line(text).chars().take(80).collect()
}

/// The limits that each place has, and whether 0 is too little: for the others it says "none".
const MUST_HAVE: [(&str, bool); 5] = [("jobs", true), ("hours", true), ("gpus", false), ("gpu_hours_week", false), ("disk_gb", true)];

fn lacking(limits: &Table) -> Vec<&'static str> {
    let has = |name: &str, above: bool| limits.get(name).and_then(Value::as_f64).is_some_and(|value| !above || value > 0.0);
    MUST_HAVE.iter().filter(|(name, above)| !has(name, *above)).map(|(name, _)| *name).collect()
}

/// The form of one setting.
#[derive(Clone, Copy)]
enum Form {
    Text,
    Texts,
    /// Short name to text.
    Named,
    YesNo,
    Number,
    /// A table with a shape of its own.
    Table,
}

type Shape = &'static [(&'static str, Form)];

const WHOLE: Shape = &[
    ("kind", Form::Text),
    ("projects", Form::Texts),
    ("shares", Form::Table),
    ("about", Form::Text),
    ("public_log", Form::YesNo),
    ("private", Form::Table),
    ("box", Form::Table),
    ("data", Form::Named),
    ("limits", Form::Table),
];
const PRIVATE: Shape = &[
    ("ssh", Form::Text),
    ("folder", Form::Text),
    ("account", Form::Text),
    ("partition", Form::Text),
    ("qos", Form::Text),
    ("hide", Form::Texts),
];
const BOX: Shape = &[("kind", Form::Text), ("network", Form::YesNo), ("programs", Form::Texts), ("images", Form::Named)];
const LIMITS: Shape = &[
    ("jobs", Form::Number),
    ("hours", Form::Number),
    ("gpus", Form::Number),
    ("cpus", Form::Number),
    ("memory_gb", Form::Number),
    ("gpu_hours_week", Form::Number),
    ("disk_gb", Form::Number),
    ("result_gb", Form::Number),
];
const SHARE: Shape = &[("jobs", Form::Number), ("gpu_hours_week", Form::Number)];
const TABLES: [(&str, Shape); 3] = [("private", PRIVATE), ("box", BOX), ("limits", LIMITS)];

/// A fault for a setting that pulsar does not know, or that has another form. It never shows the value.
fn shaped(found: &Table, at: &str, shape: Shape) -> Result<()> {
    let text = |value: &Value| value.as_str().is_some_and(printable);
    let some_text = |value: &Value| text(value) && value.as_str() != Some("");
    for (key, value) in found {
        let Some((_, form)) = shape.iter().find(|(name, _)| name == key) else {
            let known: Vec<&str> = shape.iter().map(|(name, _)| *name).collect();
            return fail(format!("`{at}{key}` is no setting of a place. Known here: {}", known.join(", ")));
        };
        let (good, wanted) = match form {
            Form::Text => (text(value), "text"),
            Form::Texts => (value.as_array().is_some_and(|all| all.iter().all(some_text)), "a list of texts"),
            Form::Named => (
                value.as_object().is_some_and(|all| all.iter().all(|(name, one)| is_nickname(name) && some_text(one))),
                "a table of texts, each with a short name in lower case",
            ),
            Form::YesNo => (value.is_boolean(), "true or false"),
            Form::Number => (value.as_f64().is_some_and(|number| number >= 0.0), "a number, 0 or more"),
            Form::Table => (value.is_object(), "a table"),
        };
        if !good {
            return fail(format!("`{at}{key}` must be {wanted}"));
        }
    }
    Ok(())
}

/// A value for a scheduler or for ssh: never an option, a space or a sign that a shell reads.
fn is_word(text: &str) -> bool {
    static FORM: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9_][A-Za-z0-9_.@:-]*$"));
    FORM.is_match(text)
}

/// Whether nobody can change later what is in this image. A name begins with no `-`, which would be an option.
fn is_pinned(engine: Engine, pin: &str) -> bool {
    static DIGEST: LazyLock<Regex> = LazyLock::new(|| pattern("^(?:[A-Za-z0-9_.:/-]+@)?sha256:[0-9a-f]{64}$"));
    static FILE: LazyLock<Regex> = LazyLock::new(|| pattern("^~?(?:/[A-Za-z0-9_.+-]+)+@sha256:[0-9a-f]{64}$"));
    let form = if engine == Engine::Apptainer { &FILE } else { &DIGEST };
    form.is_match(pin) && !pin.contains("..") && !pin.starts_with('-')
}

/// A path that needs no quotes in any program: with `:` or `,` a box would read it as more than one.
fn one_path(path: &str, what: &str) -> Result<()> {
    static FORM: LazyLock<Regex> = LazyLock::new(|| pattern("^~?(?:/[A-Za-z0-9_.+-]+)+$"));
    if FORM.is_match(path) && !path.split('/').any(|part| part == "..") {
        return Ok(());
    }
    fail(format!("{what}: `{path}` must start with / or ~/, and hold only letters, digits and . _ + - /"))
}

fn folder(computer: &Computer) -> PathBuf {
    computer.config.join("places")
}

pub fn file_of(computer: &Computer, name: &Nickname) -> PathBuf {
    folder(computer).join(format!("{name}.toml"))
}

/// The settings in a file that only this person can read or change.
fn settings_in(path: &Path) -> Result<Table> {
    let me = rustix::process::getuid().as_raw();
    for (at, is_folder) in [(path.parent().unwrap_or(path), true), (path, false)] {
        let Ok(found) = fs::symlink_metadata(at) else { return fail(format!("{} is not there", at.display())) };
        let right = if is_folder { found.is_dir() } else { found.is_file() };
        if !right || found.uid() != me || found.mode() & 0o077 != 0 {
            let mode = if is_folder { "700" } else { "600" };
            return fail(format!("{0} must be yours alone and no link. Run: chmod {mode} {0}", at.display()));
        }
    }
    let text = files::text(path)?.ok_or_else(|| Fault::at(path, "is not there"))?;
    // Only the reason: the parser would also show the line, and that can hold a private word.
    tables::parse(&text).map_err(|error| Fault::new(format!("{} is no good TOML: {}", path.display(), error.message())))
}

/// The nicknames that have a file here, and what is wrong with each other name.
pub fn names(computer: &Computer) -> (Vec<Nickname>, Vec<(String, Fault)>) {
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for path in files::with_ending(&folder(computer), "toml") {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        match Nickname::new(&name) {
            _ if name == ORDER => {}
            Ok(name) => good.push(name),
            Err(fault) => bad.push((name.into_owned(), fault)),
        }
    }
    (good, bad)
}

/// The places in the person's order, and what is wrong with each other file.
pub fn every(computer: &Computer) -> (Vec<Place>, Vec<(String, Fault)>) {
    let (names, mut bad) = names(computer);
    let mut good = Vec::new();
    for name in names {
        match Place::read(computer, &name) {
            Ok(place) => good.push(place),
            Err(fault) => bad.push((name.0, fault)),
        }
    }
    let order = order(computer).unwrap_or_else(|fault| {
        bad.push((ORDER.into(), fault));
        Vec::new()
    });
    good.sort_by_key(|place| (order.iter().position(|name| name == place.name.as_str()).unwrap_or(order.len()), place.name.clone()));
    (good, bad)
}

fn order(computer: &Computer) -> Result<Vec<String>> {
    let file = folder(computer).join(format!("{ORDER}.toml"));
    if fs::symlink_metadata(&file).is_err() {
        return Ok(Vec::new());
    }
    let found = settings_in(&file)?;
    shaped(&found, "", &[("order", Form::Texts), ("projects", Form::Table)])?;
    Ok(tables::get(&found, "order"))
}

/// What the person says of a place that they add. The rest is found.
pub struct Connect {
    pub name: String,
    /// The repositories that may use it.
    pub projects: Vec<String>,
    /// Whether the host of `private` is the login computer of a cluster.
    pub slurm: bool,
    pub private: Private,
    /// None: what suits the kind of the place and its images.
    pub engine: Option<Engine>,
    pub network: bool,
    pub programs: Vec<String>,
    pub images: BTreeMap<String, String>,
    pub data: BTreeMap<String, String>,
    pub about: String,
    /// At the same time.
    pub jobs: u32,
    /// The most for one job.
    pub hours: f64,
}

/// `<short name>=<value>` of each word that names an image or a data folder.
pub fn pairs(given: Vec<String>, option: &str) -> Result<BTreeMap<String, String>> {
    let pair = |one: String| match one.split_once('=') {
        Some((name, value)) if !name.is_empty() && !value.is_empty() => Ok((name.to_string(), value.to_string())),
        _ => fail(format!("`{option} {one}`: write {option} <short name>=<value>")),
    };
    given.into_iter().map(pair).collect()
}

/// The file of a new place. It counts only once [`Place::read`] took it.
#[derive(Serialize)]
struct New {
    kind: &'static str,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    shares: BTreeMap<String, Share>,
    about: String,
    private: Private,
    r#box: NewBox,
    data: BTreeMap<String, String>,
    limits: NewLimits,
}

#[derive(Serialize)]
struct NewBox {
    kind: &'static str,
    network: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    programs: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    images: BTreeMap<String, String>,
}

#[derive(Serialize)]
struct NewLimits {
    jobs: u32,
    hours: f64,
    gpus: u32,
    gpu_hours_week: f64,
    disk_gb: f64,
    result_gb: f64,
}

/// What a new place gets for a limit that the person did not give: careful, so that no job fills a machine.
const GPU_HOURS_WEEK: f64 = 60.0;
const DISK_GB: f64 = 100.0;

/// The careful limits, from what the last look found.
fn careful_limits(kind: Kind, seen: Option<&Seen>) -> NewLimits {
    // A cluster's login computer says nothing about the GPUs of its other computers.
    let none = kind != Kind::Slurm && seen.is_some_and(|seen| seen.gpus.is_empty());
    let half = seen.map_or(DISK_GB, |seen| (seen.free_kb as f64 / 2e6).floor().max(1.0));
    NewLimits {
        jobs: 1,
        hours: 24.0,
        gpus: if none { 0 } else { 1 },
        gpu_hours_week: GPU_HOURS_WEEK,
        disk_gb: DISK_GB.min(half),
        result_gb: RESULT_GB,
    }
}

/// Write the file, sign in, look, and test the box.
pub fn add(computer: &Computer, person: &dyn Person, new: Connect, gpus: usize) -> Result<()> {
    let name = Nickname::new(&new.name)?;
    is_free(computer, &name)?;
    if let Some(wrong) = new.projects.iter().find(|project| !is_repository(project)) {
        return fail(format!("`--project {}`: write owner/name", plain_line(wrong)));
    }
    if new.jobs == 0 || new.hours <= 0.0 || !new.hours.is_finite() {
        return fail("`--jobs` and `--hours` must be above 0");
    }
    let kind = match () {
        () if new.slurm => Kind::Slurm,
        () if !new.private.ssh.is_empty() => Kind::Ssh,
        () => Kind::Here,
    };
    let usual = match kind {
        Kind::Slurm => Engine::Apptainer,
        _ if !new.images.is_empty() => Engine::Docker,
        _ => Engine::Bwrap,
    };
    let mut private = new.private;
    if private.folder.is_empty() && kind != Kind::Here {
        private.folder = NEUTRAL.into();
        person.tell(format!("its jobs go to {NEUTRAL} there: `--folder` names another"));
    }
    let mut settings = New {
        kind: kind.name(),
        shares: BTreeMap::new(),
        about: new.about,
        private,
        r#box: NewBox { kind: new.engine.unwrap_or(usual).name(), network: new.network, programs: new.programs, images: new.images },
        data: new.data,
        limits: NewLimits { jobs: new.jobs, hours: new.hours, ..careful_limits(kind, None) },
    };
    let place = write(computer, &name, &settings)?;
    // Lower the limits to what the first look finds. A place that does not answer keeps them.
    let there = There::new(computer, &place);
    let signed = place.kind() == Kind::Here || person.sign_in(there.way())?;
    if let Some(seen) = signed.then(|| there.look().ok()).flatten() {
        settings.limits = NewLimits { jobs: new.jobs, hours: new.hours, ..careful_limits(kind, Some(&seen)) };
    }
    // Each named repository gets the whole of the place: the person typed its name.
    let limits = &settings.limits;
    let whole = Share { jobs: f64::from(limits.jobs), gpu_hours_week: limits.gpu_hours_week };
    settings.shares = new.projects.iter().map(|project| (project.clone(), whole)).collect();
    person.tell(format!(
        "limits: {} jobs, {} hours, {} GPUs, {} GPU hours a week, {} GB of disk. Change them in the file of the place",
        limits.jobs, limits.hours, limits.gpus, limits.gpu_hours_week, limits.disk_gb
    ));
    let place = write(computer, &name, &settings)?;
    person.tell(format!("written: {}", file_of(computer, &name).display()));
    trial::run(computer, person, &place, gpus, "")
}

/// A number that the person types, or the offered one for no words. Nobody there gives no answer.
fn number(person: &dyn Person, question: &str, offered: f64, above_zero: bool) -> Result<f64> {
    let Some(typed) = person.ask(&format!("{question} [{offered}]: ")) else {
        return fail("no answer: nothing changed");
    };
    if typed.is_empty() {
        return Ok(offered);
    }
    let good = |value: &f64| value.is_finite() && *value >= 0.0 && (!above_zero || *value > 0.0);
    typed.parse().ok().filter(good).map_or_else(
        || fail(format!("`{}` is no number {}: nothing changed", plain_line(&typed), if above_zero { "above 0" } else { "from 0 on" })),
        Ok,
    )
}

/// Ask for the limits that the place lacks, then for the share of one repository, and write both.
pub fn allow(computer: &Computer, person: &dyn Person, place: &Place, project: &str) -> Result<()> {
    if !is_repository(project) {
        return fail(format!("`{}` is no repository: write owner/name", plain_line(project)));
    }
    let name = place.name();
    let offered = careful_limits(place.kind(), There::new(computer, place).facts().seen.as_ref());
    let mut limits = Vec::new();
    for &lack in place.lacks() {
        let (value, above_zero) = match lack {
            "jobs" => (f64::from(offered.jobs), true),
            "hours" => (offered.hours, true),
            "gpus" => (f64::from(offered.gpus), false),
            "gpu_hours_week" => (offered.gpu_hours_week, false),
            _ => (offered.disk_gb, true),
        };
        limits.push((lack, number(person, &format!("{name} has no limit `{lack}`"), value, above_zero)?));
    }
    let of_place = |limit: &str, known: f64| limits.iter().find(|(one, _)| *one == limit).map_or(known, |(_, value)| *value);
    let before = place.share(project).unwrap_or_else(|| Share {
        jobs: of_place("jobs", place.limits().jobs),
        gpu_hours_week: of_place("gpu_hours_week", place.limits().gpu_hours_week),
    });
    let share = Share {
        jobs: number(person, &format!("Jobs of {project} at the same time"), before.jobs, true)?,
        gpu_hours_week: number(person, &format!("GPU hours of {project} in 7 days, 0 for none"), before.gpu_hours_week, false)?,
    };
    rewrite(computer, name, |settings| {
        set_limits(settings, &limits);
        let mut shares = taken(settings, "shares");
        shares.retain(|one, _| !one.eq_ignore_ascii_case(project));
        let own = [("jobs", share.jobs), ("gpu_hours_week", share.gpu_hours_week)];
        shares.insert(
            project.to_string(),
            toml::Value::Table(own.map(|(key, value)| (key.to_string(), written(value))).into_iter().collect()),
        );
        settings.insert("shares".into(), toml::Value::Table(shares));
    })?;
    person.tell(format!("{project} may use {name}: {} jobs at the same time, {} GPU hours in 7 days", share.jobs, share.gpu_hours_week));
    Ok(())
}

/// What each limit of [`LIMITS`] means, in its order.
const MEANS: [(&str, &str); 8] = [
    ("jobs", "jobs at the same time"),
    ("hours", "the most hours for one job"),
    ("gpus", "the most GPUs for one job, 0 for none"),
    ("cpus", "the most CPUs for one job, 0 for no limit"),
    ("memory_gb", "the most GB of memory for one job, 0 for no limit"),
    ("gpu_hours_week", "GPU hours of all jobs in 7 days, 0 for none"),
    ("disk_gb", "the most GB of disk for one job"),
    ("result_gb", "the most GB that comes back from one job, 0 for 2"),
];

/// Each `<name>=<value>` as a limit and its number. One wrong word refuses all of them.
fn limits_in(words: &[String]) -> Result<Vec<(&'static str, f64)>> {
    let mut found: Vec<(&'static str, f64)> = Vec::new();
    for word in words {
        let shown = printable_of(word);
        let Some((name, value)) = word.split_once('=') else {
            return fail(format!("`{shown}`: write <limit>=<number>, such as hours=12: nothing changed"));
        };
        let Some(&(name, _)) = MEANS.iter().find(|(one, _)| *one == name) else {
            let known = MEANS.map(|(name, _)| name).join(", ");
            return fail(format!("`{}` is no limit: nothing changed. The limits: {known}", printable_of(name)));
        };
        if found.iter().any(|(one, _)| *one == name) {
            return fail(format!("`{name}` is named twice: nothing changed"));
        }
        let above_zero = MUST_HAVE.iter().any(|(one, above)| *one == name && *above);
        let good = |value: &f64| value.is_finite() && value.is_sign_positive() && (!above_zero || *value > 0.0);
        let Some(value) = value.parse().ok().filter(good) else {
            let wanted = if above_zero { "above 0" } else { "from 0 on" };
            return fail(format!("`{shown}`: `{name}` needs a number {wanted}: nothing changed"));
        };
        found.push((name, value));
    }
    Ok(found)
}

/// A job that is at the place when a limit gets lower: the watcher reads the file at each look, so a lower time or disk ends
/// the job, and less room for results drops them. Such a change waits until the job is over.
fn spares_the_jobs(there: &There, changes: &[(&'static str, f64)], found: &Table) -> Result<()> {
    let name = there.place().name();
    let before = |limit: &str| found.get(limit).and_then(Value::as_f64).filter(|value| *value > 0.0);
    for &(limit, value) in changes {
        let lower = match limit {
            "disk_gb" => value < before(limit).unwrap_or(f64::INFINITY),
            "result_gb" => {
                let result = |value: Option<f64>| value.filter(|value| *value > 0.0).unwrap_or(RESULT_GB);
                result(Some(value)) < result(before(limit))
            }
            _ => false,
        };
        let cut = store::active_at(there.computer(), name.as_str())
            .into_iter()
            .find(|job| lower || limit == "hours" && value * 3600.0 < there.allowed_seconds(job) as f64);
        if let Some(job) = cut {
            return fail(format!(
                "job {0} is at {name}, and this `{limit}` is lower than what it has: nothing changed. Wait for its end, or run `pulsar job stop {0}`",
                job.id
            ));
        }
    }
    Ok(())
}

/// One limit of a place, as its file has it.
pub struct Limit {
    pub name: &'static str,
    pub meaning: &'static str,
    /// None when the file has no line for it.
    pub value: Option<f64>,
    /// The place takes no job without it, and the file has none that counts.
    pub lacks: bool,
}

/// Each limit that a place can have, in one order.
pub fn limits_of(computer: &Computer, place: &Place) -> Result<Vec<Limit>> {
    let found = tables::table(&settings_in(&file_of(computer, place.name()))?, "limits").clone();
    let one = |&(name, meaning): &(&'static str, &'static str)| Limit {
        name,
        meaning,
        value: found.get(name).and_then(Value::as_f64),
        lacks: place.lacks().contains(&name),
    };
    Ok(MEANS.iter().map(one).collect())
}

/// Show each limit of a place, or with `<name>=<value>` words change these in one step. The place needs no new test.
pub fn limit(computer: &Computer, person: &dyn Person, name: &str, words: &[String]) -> Result<()> {
    let name = Nickname::new(name)?;
    let changes = limits_in(words)?;
    // While this is held, no pass sends a job to a place.
    let pass = if changes.is_empty() { None } else { Some(store::lock(computer)?) };
    let place = Place::read(computer, &name)?;
    let found = tables::table(&settings_in(&file_of(computer, &name))?, "limits").clone();
    let of = |limit: &str| found.get(limit).and_then(Value::as_f64);
    if changes.is_empty() {
        for Limit { name: limit, meaning, value, lacks } in limits_of(computer, &place)? {
            let value = match value {
                _ if lacks => "missing".into(),
                Some(value) => value.to_string(),
                None => "no line".into(),
            };
            person.tell(format!("{limit:<15} {value:<8} {meaning}"));
        }
    } else {
        if pass.as_ref().is_some_and(Option::is_none) {
            return fail("pulsar looks at the jobs right now: nothing changed. Run it again in a moment");
        }
        spares_the_jobs(&There::new(computer, &place), &changes, &found)?;
        rewrite(computer, &name, |settings| set_limits(settings, &changes))?;
        for &(limit, value) in &changes {
            let before = of(limit).map_or_else(|| "missing".into(), |before| before.to_string());
            person.tell(format!("{limit}: {before} -> {value}"));
        }
        for (project, share) in place.shares() {
            for &(limit, value) in &changes {
                let own = match limit {
                    "jobs" => share.jobs,
                    "gpu_hours_week" => share.gpu_hours_week,
                    _ => continue,
                };
                if value < own {
                    person.tell(format!("the share of {project} has `{limit}` {own}, above the limit {value}: the limit holds"));
                }
            }
        }
    }
    let lacking = Place::read(computer, &name)?.lacks().join("`, `");
    if !lacking.is_empty() {
        person.tell(format!("{name} takes no job: it has no limit `{lacking}`"));
    }
    Ok(())
}

/// Whether a place takes a job, in a few words.
pub fn state_of(there: &There) -> String {
    match &there.facts().away {
        Some(away) if away.login => "needs a login".into(),
        Some(away) => format!("no answer since {}", away.since.chars().take(16).collect::<String>()),
        None if there.closed_because().is_none() => "ready".into(),
        None if there.is_ready() => "takes no job".into(),
        None => "not tested".into(),
    }
}

/// Each place, whether it is ready, and what each repository used of it.
pub fn list(computer: &Computer, person: &dyn Person) -> Result<()> {
    let (good, bad) = every(computer);
    for place in &good {
        let (name, there) = (place.name(), There::new(computer, place));
        let (facts, ready, closed) = (there.facts(), there.is_ready(), there.closed_because());
        let state = state_of(&there);
        let allowed: Vec<&str> = place.shares().keys().map(String::as_str).collect();
        let projects = if allowed.is_empty() { "no project yet".into() } else { allowed.join(", ") };
        let (kind, engine, jobs) = (place.kind().name(), place.engine().name(), store::active_at(computer, name.as_str()).len());
        person.tell(format!("{name:<16} {kind:<6} {engine:<10} {state:<14} {jobs} jobs  for {projects}"));
        if facts.away.is_none() && !ready {
            facts.verdict.iter().filter(|(held, _)| !held).for_each(|(_, what)| person.tell(format!("  FAIL  {what}")));
            person.tell(format!("  run `pulsar place test {name}`"));
        } else if let Some(why) = closed.filter(|_| ready) {
            person.tell(format!("  {why}"));
        }
        for (project, share) in place.shares() {
            let used = choose::gpu_hours(&there, Some(project));
            person.tell(format!(
                "  {project}: {} jobs at the same time, {used:.1} of {} GPU hours in the last 7 days",
                share.jobs, share.gpu_hours_week
            ));
        }
        for project in place.unallowed() {
            person.tell(format!("  {project} takes nothing from it: run `pulsar place allow {name} {project}`"));
        }
    }
    for damaged in store::all(computer).1 {
        person.tell(format!("{damaged}. No place takes a job until then. The state: {}", computer.state.display()));
    }
    for (name, why) in &bad {
        person.tell(format!("{:<16} NOT USED: {why}", plain_line(name)));
    }
    if good.is_empty() && bad.is_empty() {
        person.tell("no place yet: `pulsar place add <nickname>`".into());
    }
    Ok(())
}

/// Forget a place, and close the connection to it. What lies there stays.
pub fn remove(computer: &Computer, person: &dyn Person, name: &str) -> Result<()> {
    let known: BTreeSet<Nickname> = names(computer).0.into_iter().collect();
    let Some(name) = Nickname::new(name).ok().filter(|name| known.contains(name)) else {
        return fail(format!("no place `{name}` here"));
    };
    let busy: Vec<String> = store::active_at(computer, name.as_str()).into_iter().map(|job| job.id).collect();
    if !busy.is_empty() {
        return fail(format!("jobs are there: {}. Stop them first with `pulsar job stop <id>`", busy.join(", ")));
    }
    if let Ok(place) = Place::read(computer, &name) {
        There::new(computer, &place).way().sign_out(); // a file with a fault goes too
    }
    files::remove(&file_of(computer, &name))?;
    there::forget(computer, &name)?;
    person.tell(format!("{name} is removed. Files that jobs left there stay"));
    Ok(())
}

/// A number as a file holds it: a whole one with no point.
fn written(value: f64) -> toml::Value {
    if value.fract() == 0.0 && value.abs() < 1e15 { toml::Value::Integer(value as i64) } else { toml::Value::Float(value) }
}

/// The table `key` of the settings, taken out. An empty one where there is none.
fn taken(settings: &mut toml::Table, key: &str) -> toml::Table {
    match settings.remove(key) {
        Some(toml::Value::Table(table)) => table,
        _ => toml::Table::new(),
    }
}

fn set_limits(settings: &mut toml::Table, limits: &[(&str, f64)]) {
    let mut held = taken(settings, "limits");
    held.extend(limits.iter().map(|(limit, value)| (limit.to_string(), written(*value))));
    settings.insert("limits".into(), toml::Value::Table(held));
}

/// Change settings of a file that has no fault. The others stay. It writes the file anew: of the comments, those at its head
/// stay. A change that gives a fault does not stay.
fn rewrite(computer: &Computer, name: &Nickname, change: impl FnOnce(&mut toml::Table)) -> Result<()> {
    Place::read(computer, name)?; // a file with a fault is not rewritten
    let file = file_of(computer, name);
    let old = files::text(&file)?.ok_or_else(|| Fault::at(&file, "is not there"))?;
    let mut settings: toml::Table = toml::from_str(&old).map_err(|error| Fault::at(&file, error.message()))?;
    change(&mut settings);
    let head: String = old.lines().take_while(|line| line.starts_with('#')).map(|line| format!("{line}\n")).collect();
    let text = toml::to_string(&settings).map_err(|error| Fault::new(format!("no file can hold these settings: {error}")))?;
    files::write_whole(&file, &format!("{head}{text}"))?;
    Place::read(computer, name).map(drop).inspect_err(|_| {
        let _ = files::write_whole(&file, &old); // the fault that is told is the first one
    })
}

/// A fault when a place of this name is there.
fn is_free(computer: &Computer, name: &Nickname) -> Result<()> {
    let file = file_of(computer, name);
    match fs::symlink_metadata(&file) {
        Ok(_) => fail(format!("{} is there already: change it, then run `pulsar place test {name}`", file.display())),
        Err(_) => Ok(()),
    }
}

/// Write the file of a new place, and read it as each later start does. One with a fault does not stay.
fn write(computer: &Computer, name: &Nickname, new: &New) -> Result<Place> {
    let settings = toml::to_string(new).map_err(|error| Fault::new(format!("no file can hold these settings: {error}")))?;
    let (file, folder) = (file_of(computer, name), folder(computer));
    DirBuilder::new().recursive(true).mode(0o700).create(&folder).map_err(|error| Fault::at(&folder, error))?;
    files::write_whole(
        &file,
        &format!(
            "# A place where agents may run jobs. Agents read `about` and the names of images, data and limits, and nothing of [private].\n\
             # After a change of [private], [box] or [data], run `pulsar place test {name}` again: no job goes there before.\n{settings}"
        ),
    )?;
    Place::read(computer, name).inspect_err(|_| {
        let _ = fs::remove_file(&file); // the fault that is told is the first one
    })
}

/// A path of the place, with the home folder that the place itself named.
pub fn at_home(path: &str, home: &str) -> String {
    path.strip_prefix('~').map_or_else(|| path.into(), |rest| format!("{home}{rest}"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A place from the text of its file.
    pub(crate) fn place(name: &str, text: &str) -> Result<Place> {
        Place::checked(&Nickname::new(name)?, &tables::parse(text).map_err(|error| Fault::new(error.to_string()))?)
    }

    const GOOD: &str = "kind = \"ssh\"\nshares = {\"acme/demo\" = {jobs = 100, gpu_hours_week = 10000}}\n[private]\nssh = \"zofia@big\"\nfolder = \"~/jobs\"\nhide = [\"café\"]\n\
                        [box]\nkind = \"bwrap\"\nnetwork = false\n[data]\ncorpus = \"/data/corpus\"\n[limits]\njobs = 1\nhours = 0.5\n";

    #[test]
    fn a_place_with_any_doubt_is_not_used() {
        let good = place("far", GOOD).expect("no fault");
        assert!(good.serves("Acme/Demo") && !good.serves("acme/other") && good.result_bytes() == 2_000_000_000);
        // As `Place.digest` of 0.3.22 has it: a place that Python tested is then tested here too.
        assert_eq!(good.digest(), "09e8da3cde83a03771a5b85a578c4af76bd014ae151720846611eb03abf3cfa2");
        let sif = format!("kind = \"apptainer\"\nimages = {{a = \"/a.sif@sha256:{}\"}}", "0".repeat(64));
        for (word, old, new) in [
            ("no setting", "ssh =", "pasword ="),
            ("no setting", "hours =", "hour ="),
            ("a number", "hours = 0.5", "hours = true"),
            ("a number", "hours = 0.5", "hours = nan"),
            ("a number", "hours = 0.5", "hours = -1"),
            ("true or false", "network = false", "network = \"no\""),
            ("one of here, ssh, slurm", "kind = \"ssh\"", "kind = \"cloud\""),
            ("names the computer", "kind = \"ssh\"", "kind = \"here\""),
            ("without a box", "kind = \"bwrap\"", "kind = \"none\""),
            ("without a box", "kind = \"bwrap\"", &sif),
            ("not pinned", "kind = \"bwrap\"", "kind = \"docker\"\nimages = {torch = \"torch:latest\"}"),
            ("at least one", "kind = \"bwrap\"", "kind = \"docker\""),
            ("one word", "zofia@big", "-oProxyCommand=touch /tmp/x"),
            ("one word", "hide =", "account = \"a --wrap=x\"\nhide ="),
            ("must start with", "/data/corpus", "/a:/etc"),
            ("must start with", "/data/corpus", "/a/../etc"),
            ("must start with", "~/jobs", "/"),
            ("is missing", "folder = \"~/jobs\"\n", ""),
            ("a list of texts", "[\"café\"]", "\"secretword\""),
            ("a list of texts", "café", "a\\u001bb"),
        ] {
            let text = GOOD.replacen(old, new, 1);
            assert_ne!(text, GOOD, "{old} is not in the file");
            let fault = place("far", &text).expect_err(new).to_string();
            assert!(fault.contains(word) && !fault.contains("secretword"), "{new}: {fault}");
        }
        for name in ["order", "../far", "Far", "", "a b", "far\n"] {
            assert!(Nickname::new(name).is_err(), "{name:?}");
        }
    }
}
