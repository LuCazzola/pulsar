//! The coding agent Claude Code: all that a session needs to know of it. What the rest of pulsar asks is in `base`.
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use base::claude_code::{self as known, ACCOUNT, ALIASES, EFFORTS};
use base::programs::{answer_to, end_of, find};
use base::text::{pattern, quoted};
use base::{Computer, Fault, Result, State, Table, fail, files, tables};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use regex::Regex;
use serde_json::{Value, json};

use crate::agent::{Answer, Checked, CodingAgent, Conversation, End, Guarantee, Kind, Model, Policy, Session, Spent};
use crate::{Environment, group};

const PROGRAM: &str = "claude";
/// The first version with all that the settings below rely on.
const OLDEST: [u32; 3] = [2, 1, 314];
/// The programs that its sandbox needs, with their packages.
const SANDBOX: [(&str, &str); 2] = [("bwrap", "bubblewrap"), ("socat", "socat")];
/// The tools of a session, and no other: each works inside the sandbox, or passes the guards. Left out is what acts
/// elsewhere: cloud schedules, messages to the person's other sessions, the web, pushes, plugins.
const TOOLS: [&str; 17] = [
    "Bash",
    "Read",
    "Edit",
    "Write",
    "NotebookEdit",
    "Glob",
    "Grep",
    "Agent",
    "SubagentHandback",
    "Skill",
    "ToolSearch",
    "TaskCreate",
    "TaskGet",
    "TaskList",
    "TaskUpdate",
    "TaskStop",
    "TodoWrite",
];
/// Those of a session that only reads.
const READING: [&str; 3] = ["Read", "Grep", "Glob"];
/// How long a guard may take, in seconds: it waits for GitHub at times. The shell ends it then, and that refuses the call.
const GUARD_SECONDS: f64 = 120.0;
/// How long a question to the program may take, in seconds. No question reaches a model.
const ASK: u64 = 30;
/// With one of these logins, sessions are billed and not on the plan.
const PAID_LOGINS: [&str; 3] = ["api_key", "api_key_helper", "third_party"];
/// Offered when it does not tell its models.
const FAMILIES: [&str; 4] = ["opus", "sonnet", "haiku", "fable"];
/// Its line on standard error when it stops a background task.
const BACKGROUND_CUT: &str = "Background tasks still running";

/// Whether a variable sends sessions to a key or another provider, and not to the plan.
fn is_paid(name: &str) -> bool {
    static PAID: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^(ANTHROPIC_API_KEY|ANTHROPIC_AUTH_TOKEN|CLAUDE_CODE_API_KEY\w*|CLAUDE_CODE_USE_(BEDROCK|VERTEX|FOUNDRY|MANTLE|ANTHROPIC_AWS))$",
        )
    });
    PAID.is_match(name)
}

/// Whether it says that the usage limit of the plan is reached.
fn says_spent(text: &str) -> bool {
    static LIMIT: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)hit your [\w -]{0,40}limit|(usage|session|weekly) limit reached"));
    LIMIT.is_match(text)
}

/// When the limit ends, by a text that is one of the messages of the program and nothing else. A session writes its last words
/// itself, so words about a limit inside another text set no time.
///
/// The forms: `Claude AI usage limit reached|<second since 1970>`, and `You've hit your weekly limit · resets Oct 9, 10am
/// (Europe/Rome)`, where the day, the minutes and `at` can be missing. A time with no zone, or with one that nobody knows,
/// is no time.
fn resets(message: &str, now: Timestamp) -> Option<Timestamp> {
    static SECOND: LazyLock<Regex> = LazyLock::new(|| pattern(r"\AClaude (AI )?usage limit reached\|(\d{1,11})\z"));
    static CLOCK: LazyLock<Regex> = LazyLock::new(|| {
        pattern(concat!(
            r"\A(?:You.ve hit your [\w -]{0,40}limit|(?:Claude )?(?:AI )?(?:[Uu]sage|[Ss]ession|[Ww]eekly) limit reached)",
            r" ?\S? ?[Rr]esets (?:at )?(?:(?P<month>[A-Z][a-z]{2}) (?P<day>\d{1,2})(?:,| at) )?",
            r"(?P<hour>\d{1,2})(?::(?P<minute>\d\d))? ?(?P<half>[ap]m) \((?P<zone>[A-Za-z0-9_+/-]{1,40})\)\.?\z",
        ))
    });
    let message = message.trim();
    if let Some(found) = SECOND.captures(message) {
        return Timestamp::from_second(found[2].parse().ok()?).ok();
    }
    let found = CLOCK.captures(message)?;
    let number = |name: &str| found.name(name).map_or(Some(0), |digits| digits.as_str().parse::<i8>().ok());
    let (hour, minute) = (number("hour")?, number("minute")?);
    if !(1..=12).contains(&hour) || !(0..=59).contains(&minute) {
        return None;
    }
    let hour = hour % 12 + if &found["half"] == "pm" { 12 } else { 0 };
    let zone = TimeZone::get(&found["zone"]).ok()?;
    let today = now.to_zoned(zone.clone()).date();
    let days: Vec<Date> = match found.name("month") {
        Some(name) => {
            const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            let month = MONTHS.iter().position(|month| *month == name.as_str()).and_then(|at| i8::try_from(at + 1).ok())?;
            let day = number("day")?;
            // At the end of December a day of January is in the next year.
            [today.year(), today.year().checked_add(1)?].into_iter().filter_map(|year| Date::new(year, month, day).ok()).collect()
        }
        None => vec![today, today.tomorrow().ok()?],
    };
    // A message can be a moment old, so a time that just passed is not that of tomorrow.
    let after = now - SignedDuration::from_mins(5);
    // Where the clocks go back, a time comes twice. Where they go on, one is skipped, and both give the moment after it.
    let both = |day: Date| {
        let clock = day.at(hour, minute, 0, 0);
        [zone.to_ambiguous_zoned(clock).compatible(), zone.to_ambiguous_zoned(clock).later()]
    };
    days.into_iter().flat_map(both).filter_map(|moment| Some(moment.ok()?.timestamp())).filter(|moment| *moment > after).min()
}

/// The limit that a session ran into: `said` are the messages of the program, and `result` its last words when it failed.
fn limit_of(result: &str, said: &str, now: Timestamp) -> Option<Spent> {
    let until = || std::iter::once(result).chain(said.lines()).find_map(|message| resets(message, now));
    (says_spent(result) || says_spent(said)).then(|| Spent { until: until() })
}

/// The tools of one kind, as the matcher of a hook names them.
fn tools_of(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Read => &["Read"],
        Kind::Edit => &["Edit", "Write", "MultiEdit", "NotebookEdit"],
        Kind::Write => &["Write"],
        Kind::Search => &["Grep", "Glob"],
        Kind::Command => &["Bash"],
        Kind::Subagent => &["Agent", "Task"],
        Kind::Other => &[".*"],
    }
}

/// A folder or a text in a table, as a list of texts.
fn texts(of: Option<&Value>) -> Option<Vec<&str>> {
    of?.as_array().map(|all| all.iter().filter_map(Value::as_str).collect())
}

/// Each folder once.
fn once(mut folders: Vec<PathBuf>) -> Vec<PathBuf> {
    folders.sort();
    folders.dedup();
    folders
}

/// `claude-fable-5-2` is Fable 5.2. A date at the end stays out.
fn readable(model: &str) -> String {
    static PARTS: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:claude-)?([a-z]+)((?:-\d{1,2})*)(?:-\d{8})?(\[1m\])?$"));
    let Some(found) = PARTS.captures(model) else { return model.into() };
    let (family, version) = (&found[1], found[2].trim_matches('-').replace('-', "."));
    let mut words = vec![format!("{}{}", family[..1].to_uppercase(), &family[1..])];
    words.extend((!version.is_empty()).then_some(version));
    words.extend(found.get(3).map(|_| "(1M context)".to_string()));
    words.join(" ")
}

pub struct ClaudeCode {
    /// One hidden folder with the temporary folder of each session.
    temp: PathBuf,
}

/// The settings of an account, which count in each session. One that cannot be read may open anything, so it is a fault.
struct Account(Table, PathBuf);

impl Account {
    fn read(folder: &Path) -> Result<Account> {
        let file = folder.join("settings.json");
        Ok(Account(files::object(&file)?.unwrap_or_default(), file))
    }

    /// (what, fix) when these settings take a session off the plan or out of the sandbox. It reads names, and no value.
    fn problem(&self) -> Option<(String, String)> {
        let (given, file) = (&self.0, self.1.display());
        let helper = tables::says(given.get("apiKeyHelper")).then_some("apiKeyHelper");
        let paid = tables::table(given, "env").keys().map(String::as_str).find(|name| is_paid(name));
        if let Some(name) = helper.or(paid) {
            let why = format!("`{name}` in {file} sends sessions to API billing, not to your plan");
            return Some((why, format!("Take `{name}` out of that file")));
        }
        let sandbox = tables::table(given, "sandbox");
        let sockets = tables::table(sandbox, "network").get("allowAllUnixSockets");
        let open = [("excludedCommands", sandbox.get("excludedCommands")), ("network.allowAllUnixSockets", sockets)];
        let (name, _) = open.into_iter().find(|(_, on)| tables::says(*on))?;
        Some((
            format!("`sandbox.{name}` in {file} lets commands of an agent out of the sandbox"),
            "Take it out of that file, or give the agents another account: `pulsar account`".into(),
        ))
    }
}

impl ClaudeCode {
    pub fn here() -> ClaudeCode {
        ClaudeCode::at(&std::env::temp_dir())
    }

    /// With the temporary folders of its sessions in this folder.
    pub fn at(temp: &Path) -> ClaudeCode {
        ClaudeCode { temp: temp.join(format!("pulsar-{}", rustix::process::getuid())) }
    }

    /// `env` for a process that acts for this account, with no variable that leads to API billing.
    fn environment(&self, computer: &Computer, env: &Environment, account: &Path) -> Environment {
        let mut env = env.clone().without(|name| is_paid(name) || name == ACCOUNT);
        if let Some((name, folder)) = known::account_env(computer, account) {
            env.set(&name, folder);
        }
        env
    }

    /// What the program answers with no session. It runs in an empty folder: the person's can be a repository.
    fn ask(&self, args: &[&str], env: &Environment, say: &str) -> String {
        let (Some(program), Ok(empty)) = (find(PROGRAM, env.path()), tempfile::Builder::new().prefix("pulsar-ask-").tempdir()) else {
            return String::new();
        };
        let mut command = Command::new(program);
        command.args(args).current_dir(empty.path()).env_clear().envs(env.iter());
        String::from_utf8_lossy(&answer_to(command, say, Some(ASK)).out).into_owned()
    }

    /// Whether the smallest sandbox can be made here, else why not.
    fn bubblewrap_problem(env: &Environment) -> Option<String> {
        let mut probe = Command::new("bwrap");
        probe.args(["--ro-bind", "/", "/", "--dev", "/dev", "--unshare-user", "--unshare-net", "true"]).env_clear().envs(env.iter());
        let said = end_of(probe, Some(ASK));
        (!said.ok).then(|| base::text::last_line(if said.err.is_empty() { "no answer" } else { &said.err }))
    }

    /// The models of this login as the program lists them, by their full ids, and what each short name means now. The question
    /// is the one with which its SDK starts. No prompt follows, so it costs nothing.
    fn offered(&self, env: &Environment) -> (Vec<Model>, BTreeMap<String, String>) {
        let args = "-p --input-format stream-json --output-format stream-json --verbose --no-session-persistence --strict-mcp-config";
        let args: Vec<&str> = args.split(' ').chain(["--setting-sources", ""]).collect();
        let question = json!({"type": "control_request", "request_id": "models", "request": {"subtype": "initialize"}});
        let said = self.ask(&args, env, &format!("{question}\n"));
        let (mut found, mut newest): (Vec<Model>, _) = (Vec::new(), BTreeMap::new());
        for answer in said.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()) {
            for model in answer["response"]["response"]["models"].as_array().into_iter().flatten() {
                let short = model["value"].as_str().unwrap_or("");
                let id = model["resolvedModel"].as_str().filter(|id| !id.is_empty()).unwrap_or(short);
                if tables::says(model.get("overflow")) || !known::knows_model(id) {
                    continue; // `overflow` is an older one
                }
                if !found.iter().any(|one| one.id == id) {
                    found.push(Model { id: id.into(), name: readable(id) });
                }
                if ALIASES.contains(&short) {
                    newest.insert(short.to_string(), readable(id));
                }
            }
        }
        (found, newest)
    }

    /// The `--settings` of a session: the sandbox of its commands, and the same secrets denied to the file tools, which that
    /// sandbox does not cover. `own` is its temporary folder.
    fn settings(&self, policy: &Policy, own: &str) -> Value {
        // For the file tools a deny wins over every allow, and the sandbox takes these rules too. So none may cover what a
        // command of the session needs. In a rule `//` starts an absolute path, and `~/` the home folder.
        let rule = |path: &String| {
            format!("{}{path}{}", if path.starts_with('/') { "/" } else { "" }, if path.ends_with('/') { "**" } else { "" })
        };
        let deny: Vec<String> =
            policy.private.iter().map(rule).flat_map(|rule| ["Read", "Edit"].map(|tool| format!("{tool}({rule})"))).collect();
        // Only the exit code 2 stops a call: 1, or 127 for a guard that is gone, would let it run, and so would a hook that
        // reaches Claude Code's own limit of time. So the shell ends it first. `onFailure` is for a shell that does not start.
        let hook = |guard: &crate::agent::Guard| {
            let words: Vec<String> = guard.command.iter().map(|word| quoted(word)).collect();
            let tools: Vec<&str> = guard.kinds.iter().flat_map(|kind| tools_of(*kind)).copied().collect();
            json!({"matcher": tools.join("|"), "hooks": [{
                "type": "command", "command": format!("timeout {GUARD_SECONDS:?} {} || exit 2", words.join(" ")),
                "timeout": 2.0 * GUARD_SECONDS, "onFailure": "block",
            }]})
        };
        let with = |paths: &[String], more: &[String]| [paths, more].concat();
        let own = [own.to_string()];
        // A sandbox cannot hide a folder that is not there.
        let shared: Vec<String> =
            self.shared_temp().iter().filter(|folder| folder.is_dir()).map(|folder| folder.display().to_string()).collect();
        let mut files = json!({
            "allowWrite": with(&policy.allow_write, &own), "denyRead": with(&policy.deny_read, &shared),
            "allowRead": with(&policy.allow_read, &own), "denyWrite": policy.deny_write,
        });
        if let Some(files) = files.as_object_mut() {
            files.retain(|_, paths| tables::says(Some(paths)));
        }
        let mut settings = json!({
            "permissions": {"deny": deny},
            "crossSessionInbound": "refuse",
            "sandbox": {
                "enabled": true, "failIfUnavailable": true, "allowUnsandboxedCommands": false, "autoAllowBashIfSandboxed": true,
                // Without `strictAllowlist` the model can name one more host with a command, and another model lets it.
                "network": {"allowedDomains": policy.domains, "strictAllowlist": true, "allowAllUnixSockets": false},
                "filesystem": files,
            },
        });
        if policy.reads_only {
            settings["permissions"]["blockReadsOutsideWorkingDirectories"] = true.into();
        }
        if !policy.guards.is_empty() {
            settings["hooks"] = json!({"PreToolUse": policy.guards.iter().map(hook).collect::<Vec<_>>()});
        }
        settings
    }

    /// The program with all its options and its whole environment. `own` is the temporary folder of this session.
    fn command(&self, computer: &Computer, session: &Session, own: &str) -> Command {
        let mut command = Command::new(PROGRAM);
        // Never the settings of the repository: its hooks, programs and variables would run outside the sandbox.
        let reads_only = session.policy.reads_only;
        let (mode, sources, tools) = if reads_only { ("dontAsk", "", &READING[..]) } else { ("auto", "user", &TOOLS[..]) };
        command.args(["-p", &session.prompt, "--permission-mode", mode, "--permission-prompts", "none", "--output-format", "json"]);
        command.args(["--setting-sources", sources, "--tools", &tools.join(","), "--strict-mcp-config"]);
        command.args(reads_only.then_some("--disable-slash-commands"));
        let (option, id) = match &session.conversation {
            Conversation::New(id) => ("--session-id", id),
            Conversation::Again(id) => ("--resume", id),
        };
        let settings = self.settings(&session.policy, own).to_string();
        for (option, value) in
            [("--name", &session.name), ("--settings", &settings), (option, id), ("--model", &session.model), ("--effort", &session.effort)]
        {
            if !value.is_empty() {
                command.args([option, value]);
            }
        }
        let mut env = self.environment(computer, &session.env, &session.account);
        env.set("GH_CONFIG_DIR", session.login.as_os_str());
        // Claude Code's sandbox opens one temporary folder to all sessions of this user, the person's too. So each has its own.
        env.set("CLAUDE_CODE_TMPDIR", own);
        env.set("TMPDIR", own);
        // No session gets a connector of the account, such as mail: anybody can write the text of an issue that an agent
        // reads, and a connector acts outside the rules of the repository.
        env.set("ENABLE_CLAUDEAI_MCP_SERVERS", "false");
        // `@path` in a prompt puts a file into it before any guard sees a call, and a prompt can hold a title of somebody else.
        env.set("CLAUDE_CODE_DISABLE_FILE_MENTIONS", "1");
        // It stops the background tasks of such a session 10 minutes after the last turn, and one that waits for a subagent
        // would end in the middle. Each session has a limit of its own.
        env.set("CLAUDE_CODE_PRINT_BG_WAIT_CEILING_MS", "0");
        if session.command_minutes > 0 {
            for name in ["BASH_DEFAULT_TIMEOUT_MS", "BASH_MAX_TIMEOUT_MS"] {
                env.set(name, (session.command_minutes * 60_000).to_string());
            }
        }
        command.current_dir(session.work.folder()).env_clear().envs(env.iter());
        command
    }

    /// A new folder for the temporary files of one session. It goes with the value.
    fn own_temp(&self) -> Result<tempfile::TempDir> {
        let temp = &self.temp;
        let made = fs::DirBuilder::new().recursive(true).mode(0o700).create(temp);
        made.map_err(|error| Fault::at(temp, error))?;
        let about = fs::symlink_metadata(temp).map_err(|error| Fault::at(temp, error))?;
        if !about.is_dir() || about.uid() != rustix::process::getuid().as_raw() || about.permissions().mode() & 0o077 != 0 {
            return Err(Fault::at(temp, "is not a private folder of yours: look at it, then remove it"));
        }
        tempfile::Builder::new().prefix("s-").tempdir_in(temp).map_err(|error| Fault::at(temp, error))
    }
}

impl CodingAgent for ClaudeCode {
    fn id(&self) -> &'static str {
        known::ID
    }

    fn name(&self) -> &'static str {
        known::NAME
    }

    fn account_word(&self) -> &'static str {
        "Claude account"
    }

    fn holds(&self) -> &'static [Guarantee] {
        &Guarantee::ALL
    }

    fn tells_cost(&self) -> bool {
        true
    }

    fn state(&self, computer: &Computer, env: &Environment, account: &Path) -> State {
        static NUMBERS: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(\d+)\.(\d+)(?:\.(\d+))?"));
        if find(PROGRAM, env.path()).is_none() {
            return State::default().lacks("Claude Code is not installed", "Install it: https://code.claude.com/docs/en/setup");
        }
        let env = self.environment(computer, env, account);
        let said = self.ask(&["--version"], &env, "");
        let version = NUMBERS.captures(&said);
        let mut state = State {
            installed: true,
            version: version.as_ref().map_or_else(String::new, |found| found[0].to_string()),
            unchecked: vec!["whether each model answers: only a paid session tells it".into()],
            missing: None,
        };
        let part = |at: usize| version.as_ref().and_then(|found| found.get(at)?.as_str().parse::<u32>().ok()).unwrap_or(0);
        if version.is_some() && [part(1), part(2), part(3)] < OLDEST {
            let why = format!("Claude Code {} lacks locks that pulsar needs", state.version);
            return state.lacks(why, format!("Update it to {} or newer: `claude update`", OLDEST.map(|part| part.to_string()).join(".")));
        }
        match Account::read(account) {
            Err(fault) => return state.lacks(fault.to_string(), "Repair that file, or give the agents another account: `pulsar account`"),
            Ok(settings) => {
                if let Some((why, fix)) = settings.problem() {
                    return state.lacks(why, fix);
                }
            }
        }
        let status: Value = serde_json::from_str(&self.ask(&["auth", "status"], &env, "")).unwrap_or_default();
        let logged_in = status["loggedIn"].as_bool().unwrap_or_else(|| {
            state.unchecked.push("whether the login is a subscription: `claude auth status` gave no answer".into());
            self.logged_in(account)
        });
        let (folder, step) = (account.display(), self.login_step(computer, account));
        if !logged_in {
            return state.lacks(format!("no login in {folder}"), step);
        }
        if status["authMethod"].as_str().is_some_and(|method| PAID_LOGINS.contains(&method)) {
            return state.lacks(format!("the login in {folder} is billed as API use, not on your plan"), step);
        }
        if let Some((tool, package)) = SANDBOX.iter().find(|(tool, _)| find(tool, env.path()).is_none()) {
            return state.lacks(format!("`{tool}` is not installed, and the sandbox needs it"), format!("Install the package {package}"));
        }
        match Self::bubblewrap_problem(&env) {
            Some(why) => {
                state.lacks(format!("bubblewrap cannot make a sandbox: {why}"), "`pulsar setup` shows the command that repairs it")
            }
            None => state,
        }
    }

    fn models(&self, computer: &Computer, env: &Environment, account: &Path, used: &[String]) -> Vec<Model> {
        let (mut models, newest) = self.offered(&self.environment(computer, env, account));
        if models.is_empty() {
            models.extend(FAMILIES.map(|family| Model { id: family.into(), name: format!("{}, the newest", readable(family)) }));
        }
        let given = Account::read(account).map(|account| account.0).unwrap_or_default();
        let named = |id: &str, list: &[&str]| {
            let family = id.trim_start_matches("claude-").split('-').next().unwrap_or(id);
            list.iter().any(|one| *one == id || *one == family || one.strip_prefix("claude-") == Some(family))
        };
        let (allowed, denied) = (texts(given.get("availableModels")), texts(given.get("deniedModels")).unwrap_or_default());
        models.retain(|model| allowed.as_ref().is_none_or(|list| named(&model.id, list)) && !named(&model.id, &denied));
        for id in used {
            if !models.iter().any(|model| model.id == *id) {
                let name = newest.get(id).map_or_else(|| readable(id), |name| format!("{name}, or newer"));
                models.push(Model { id: id.clone(), name });
            }
        }
        models
    }

    fn efforts(&self) -> &'static [&'static str] {
        &EFFORTS
    }

    fn default_account(&self, computer: &Computer) -> PathBuf {
        known::default_account(computer)
    }

    fn account(&self, computer: &Computer, repo: &str) -> Result<PathBuf> {
        known::account(computer, repo)
    }

    fn set_account(&self, computer: &Computer, repo: &str, folder: &Path) -> Result<()> {
        known::set_account(computer, repo, folder)
    }

    fn accounts(&self, computer: &Computer) -> Vec<PathBuf> {
        let mut found = known::private_folders(computer);
        found.retain(|folder| self.logged_in(folder));
        found.sort();
        found.dedup();
        found
    }

    fn account_name(&self, computer: &Computer, account: &Path) -> String {
        if known::same(account, &known::default_account(computer)) {
            return "default".into();
        }
        let name = account.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let short = name.trim_start_matches(".claude").trim_matches(['-', '_', '.']);
        if short.is_empty() { name } else { short.into() }
    }

    fn logged_in(&self, account: &Path) -> bool {
        account.join(".credentials.json").is_file()
    }

    fn login_files(&self, computer: &Computer) -> Vec<PathBuf> {
        let folders = once(known::private_folders(computer));
        let files = folders.iter().flat_map(|folder| [".credentials.json", ".claude.json"].map(|name| folder.join(name)));
        files.filter(|file| file.is_file()).collect()
    }

    fn own_files(&self, computer: &Computer, work: &Path) -> Vec<PathBuf> {
        let sign = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
        let name: String = work.to_string_lossy().chars().map(sign).collect();
        let folders = once(known::private_folders(computer).iter().filter_map(|folder| folder.canonicalize().ok()).collect());
        let own = |folder: &PathBuf| [folder.join("projects").join(&name), folder.join("plugins/cache")];
        folders.iter().filter(|folder| folder.is_dir()).flat_map(own).collect()
    }

    fn shared_temp(&self) -> Vec<PathBuf> {
        vec![format!("/tmp/claude-{}", rustix::process::getuid()).into(), self.temp.clone()]
    }

    fn small_model(&self) -> &'static str {
        "haiku"
    }

    fn login_step(&self, computer: &Computer, account: &Path) -> String {
        let named = known::account_env(computer, account).map_or_else(String::new, |(name, folder)| format!("{name}={} ", quoted(&folder)));
        format!("Run in a terminal, and log in: {named}{PROGRAM}")
    }

    fn instruction_files(&self) -> &'static [&'static str] {
        &["CLAUDE.md", ".claude/CLAUDE.md", "AGENTS.md", ".claude/rules/*.md"]
    }

    fn skill_files(&self) -> &'static [&'static str] {
        &[".claude/skills/*/SKILL.md"]
    }

    fn program(&self) -> &'static str {
        PROGRAM
    }

    fn sandbox_tools(&self) -> &'static [(&'static str, &'static str)] {
        &SANDBOX
    }

    fn sandbox_problem(&self, env: &Environment) -> Option<String> {
        Self::bubblewrap_problem(env)
    }

    fn install_command(&self) -> &'static [&'static str] {
        &["bash", "-c", "curl -fsSL https://claude.ai/install.sh | bash"]
    }

    fn login_command(&self, computer: &Computer, account: &Path) -> Vec<String> {
        let named = known::account_env(computer, account).map(|(name, folder)| format!("{name}={folder}"));
        std::iter::once("env".to_string()).chain(named).chain([PROGRAM, "auth", "login"].map(String::from)).collect()
    }

    fn skill_commands(&self) -> &'static [&'static [&'static str]] {
        &[&[PROGRAM, "plugin", "marketplace", "add", "LuCazzola/skills"], &[PROGRAM, "plugin", "install", "pulsar@lucazzola"]]
    }

    fn run(&self, computer: &Computer, session: &Session, _: Checked) -> Result<End> {
        if let Some((why, fix)) = Account::read(&session.account)?.problem() {
            return fail(format!("{why}. {fix}"));
        }
        let own = self.own_temp()?;
        let own = own.path().display().to_string();
        let (result, errors) = (session.record.join("result.json"), session.record.join("stderr.log"));
        let new = |path: &Path| File::create(path).map_err(|error| Fault::at(path, error));
        let ended = group::run(&self.command(computer, session, &own), &own, session.limit, new(&result)?, new(&errors)?)?;
        let Some(status) = ended else { return Ok(End::TimedOut) };
        let read = |path: &Path| fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).trim().to_string());
        let said = read(&errors).map_err(|error| Fault::at(&errors, error))?;
        let out = read(&result).map_err(|error| Fault::at(&result, error))?;
        Ok(end_of_session(session, status.success(), group::code(status), &out, said))
    }
}

/// What the program's last words mean: its result on standard output, and its messages.
fn end_of_session(session: &Session, ok: bool, code: Option<i32>, out: &str, said: String) -> End {
    let Ok(Value::Object(answer)) = serde_json::from_str(out) else {
        // No result: the session never started.
        let spent = limit_of("", &said, Timestamp::now());
        return End::NotStarted { why: if said.is_empty() { out.into() } else { said }, spent, code };
    };
    let text = tables::text(&answer, "result").trim().to_string();
    let failed = !ok || tables::says(answer.get("is_error"));
    let (Conversation::New(id) | Conversation::Again(id)) = &session.conversation;
    let told = tables::text(&answer, "session_id");
    End::Ended(Answer {
        failed,
        // It ended the session while its background task still ran, and reports no error.
        cut: (!failed && said.contains(BACKGROUND_CUT)).then_some("Claude Code stopped a background task the session waited for"),
        spent: failed.then(|| limit_of(&text, &said, Timestamp::now())).flatten(),
        conversation: if told.is_empty() { id.clone() } else { told.into() },
        cost_usd: answer.get("total_cost_usd").and_then(Value::as_f64),
        code,
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(moment: &str) -> Timestamp {
        moment.parse().expect("a moment")
    }

    #[test]
    fn the_moment_of_a_limit_is_read_over_midnight_and_over_a_change_of_the_clocks() {
        let reads = |message: &str, now: &str, then: &str| {
            assert_eq!(resets(message, at(now)), Some(at(then)), "{message} at {now}");
        };
        let session = |time: &str| format!("You've hit your session limit · resets {time} (Europe/Rome)");
        reads(&session("3pm"), "2026-12-26T12:00:00Z", "2026-12-26T14:00:00Z");
        reads(&session("3:30pm"), "2026-12-26T12:00:00Z", "2026-12-26T14:30:00Z");
        reads(&session("12:40am"), "2026-12-26T22:00:00Z", "2026-12-26T23:40:00Z"); // over midnight
        reads(&session("12pm"), "2026-12-26T08:00:00Z", "2026-12-26T11:00:00Z");
        reads(&session("3pm"), "2026-12-26T14:00:30Z", "2026-12-26T14:00:00Z"); // it just passed, and is not tomorrow's
        // The clocks go on at 2:00 on 28 March 2027, and back at 3:00 on 25 October 2026.
        reads(&session("4am"), "2027-03-28T00:00:00Z", "2027-03-28T02:00:00Z");
        reads(&session("2:30am"), "2027-03-28T00:00:00Z", "2027-03-28T01:30:00Z");
        reads(&session("2:30am"), "2026-10-24T23:00:00Z", "2026-10-25T00:30:00Z"); // the first of the two
        reads(&session("2:30am"), "2026-10-25T01:00:00Z", "2026-10-25T01:30:00Z"); // then the second
        reads("You’ve hit your weekly limit · resets Oct 9, 10am (Europe/Rome)", "2026-10-05T00:00:00Z", "2026-10-09T08:00:00Z");
        reads("You've hit your limit · resets Jan 2 at 7pm (America/New_York)", "2026-12-30T00:00:00Z", "2027-01-03T00:00:00Z");
        reads("Claude usage limit reached. Resets at 5am (UTC)", "2026-12-26T12:00:00Z", "2026-12-27T05:00:00Z");
        reads("Claude AI usage limit reached|1798291800", "2026-12-26T12:00:00Z", "2026-12-26T13:30:00Z");
    }

    #[test]
    fn words_that_are_no_message_of_the_program_give_no_moment() {
        let now = at("2026-12-26T12:00:00Z");
        for text in [
            "Claude usage limit reached",
            "You've hit your weekly limit",
            "You've hit your weekly limit · resets 3pm",
            "You've hit your weekly limit · resets 3pm (Mars/Olympus)",
            "You've hit your weekly limit · resets 13pm (Europe/Rome)",
            "You've hit your weekly limit · resets 3:75pm (Europe/Rome)",
            "You've hit your weekly limit · resets Foo 3, 1pm (Europe/Rome)",
            "You've hit your weekly limit · resets Feb 30, 1pm (Europe/Rome)",
            "Claude AI usage limit reached|soon",
            "The test says: You've hit your weekly limit · resets 3pm (Europe/Rome)",
            "You've hit your weekly limit · resets 3pm (Europe/Rome)\nand then I went on",
            "I read: Claude AI usage limit reached|1798291800",
        ] {
            assert_eq!(resets(text, now), None, "{text}");
        }
        let spent = limit_of("The log says:\nClaude AI usage limit reached|1798291800", "", now);
        assert_eq!(spent, Some(Spent { until: None }), "a session that fails and quotes one");
        assert_eq!(
            limit_of("done", "warning: x\nClaude AI usage limit reached|1798291800", now).and_then(|one| one.until),
            Some(at("2026-12-26T13:30:00Z"))
        );
        assert_eq!(limit_of("done", "", now), None);
    }

    #[test]
    fn a_model_has_a_readable_name() {
        for (id, name) in [
            ("claude-fable-5-2", "Fable 5.2"),
            ("claude-opus-4-20250514", "Opus 4"),
            ("sonnet[1m]", "Sonnet (1M context)"),
            ("opus", "Opus"),
            ("X/y", "X/y"),
        ] {
            assert_eq!(readable(id), name);
        }
    }

    /// All sessions of the person, this program's and others, share one temporary folder. A sandbox cannot hide one that
    /// is not there, so the settings name it only where it is.
    #[test]
    fn the_temporary_folder_of_the_persons_sessions_is_hidden() {
        let temp = tempfile::tempdir().expect("a folder");
        let agent = ClaudeCode::at(temp.path());
        let theirs = PathBuf::from(format!("/tmp/claude-{}", rustix::process::getuid()));
        assert!(agent.shared_temp().contains(&theirs));
        let settings = agent.settings(&Policy::default(), "/own");
        // With nothing to hide, the settings have no list.
        let hidden = settings["sandbox"]["filesystem"]["denyRead"].as_array().cloned().unwrap_or_default();
        assert_eq!(hidden.contains(&json!(theirs)), theirs.is_dir(), "{hidden:?}");
    }

    #[test]
    fn settings_that_leave_the_plan_or_the_sandbox_are_named() {
        let problem = |given: Value| Account(given.as_object().cloned().expect("a table"), "settings.json".into()).problem();
        assert_eq!(problem(json!({"env": {"LANG": "C"}, "sandbox": {"excludedCommands": []}})), None);
        for (given, name) in [
            (json!({"apiKeyHelper": "x"}), "apiKeyHelper"),
            (json!({"env": {"CLAUDE_CODE_USE_VERTEX": "1"}}), "CLAUDE_CODE_USE_VERTEX"),
            (json!({"sandbox": {"excludedCommands": ["docker"]}}), "excludedCommands"),
            (json!({"sandbox": {"network": {"allowAllUnixSockets": true}}}), "allowAllUnixSockets"),
        ] {
            assert!(problem(given).is_some_and(|(why, _)| why.contains(name) && !why.contains("docker")), "{name}");
        }
    }
}
