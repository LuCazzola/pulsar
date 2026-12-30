//! The session guard: the rules that need GitHub's answer or a memory of the session.
pub mod api;
#[cfg(test)]
mod from_python;
#[cfg(test)]
mod from_python_turns;
mod github;
mod memory;
pub mod runner;
mod written;

pub use github::{CHORES, CHORES_BEGIN, Goal, HOW_TO_ADD_A_CHORE, Lack};

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::call::{Act, Asked, Call, Files, Subagent};
use crate::note::{Label, Note, Role, beside};
use crate::notebook::{self, Entry};
use crate::paths::{Places, Real, plain_file, tidy};
use crate::shell::{self, Part, base};
use crate::trust::{Account, Policy, Standing};
use crate::{GitHub, Refused, Result, each_page, pattern, refuse, writing};
use memory::{Author, Decision, Held, Memory};

/// What the guard is given besides the call.
pub struct Given<'a> {
    pub work: &'a Path,
    pub places: &'a Places,
    pub github: &'a dyn GitHub,
    /// Of the coding agent, lowest first.
    pub efforts: &'a [&'a str],
}

/// Before a number in [`Next::starts`]: the call takes files from that issue's branch, and moves to no branch.
pub const FILES: &str = "files:";

/// What a call that may run brings with it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Next {
    /// What the session starts on: the runner takes its lock.
    pub starts: Vec<String>,
    /// The tasks that the call takes, when the runner has a word in it. [`settle`] notes how each one went.
    pub tasks: Vec<String>,
    /// The commits that a reviewer checks out. [`remember`] notes them when nothing else held the call.
    pub read: Vec<String>,
}

/// Whether this call may run, as far as GitHub and the memory of the session go.
pub fn check(asked: &Asked, given: &Given) -> Result<Next> {
    let note = Note::of(given.work)?;
    let mut held = Held::of(given.work)?;
    let cwd = Some(asked.folder(given.work)).filter(|folder| folder.is_dir()).unwrap_or(given.work).to_path_buf();
    let mut session = Session {
        given,
        note,
        memory: std::mem::take(&mut held.memory),
        cwd,
        now: now()?,
        next: Next::default(),
        typed: String::new(),
        unwritten: false,
        splits: Vec::new(),
        unseen: written::Unseen::default(),
        line: written::Line::default(),
        beside: false,
        moved: false,
        queued: Vec::new(),
        unqueued: Vec::new(),
    };
    let answer = match &asked.call {
        Call::Command(command) => session.command(command),
        Call::Files(files) => session.file(files),
        Call::Subagent(subagent) => session.subagent(subagent),
        Call::Plain => Ok(()),
        Call::Other(_) => refuse("agent sessions do not have this tool: pulsar's guards cannot read what it does"),
    };
    if answer.is_err() {
        session.memory.decision = None; // the command does not run, so nothing was decided
    }
    if answer.is_err() || session.next.starts.is_empty() {
        for task in std::mem::take(&mut session.next.tasks) {
            session.memory.settle(&task, answer.is_ok());
        }
    }
    held.memory = session.memory;
    let saved = held.save();
    answer?;
    saved?;
    Ok(session.next)
}

/// In seconds since 1970, as the runner writes it too.
fn now() -> Result<f64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH).map_err(Refused::unchecked)?.as_secs_f64())
}

/// Note which of the tasks that a call counted it has. One that is left out keeps its place: nobody knows whether the runner
/// gave it.
pub fn settle(work: &Path, tasks: &[(&str, bool)]) -> Result {
    if tasks.is_empty() {
        return Ok(());
    }
    let mut held = Held::of(work)?;
    for (task, has) in tasks {
        held.memory.settle(task, *has);
    }
    held.save()
}

/// Note the commits that a verdict can be about. A whole number names one content, whatever a program does to the git folder.
pub fn remember(work: &Path, read: Vec<String>) -> Result {
    let mut held = Held::of(work)?;
    held.memory.read.extend(read);
    let old = held.memory.read.len().saturating_sub(50);
    held.memory.read.drain(..old);
    held.save()
}

struct Session<'a> {
    given: &'a Given<'a>,
    note: Note,
    memory: Memory,
    cwd: PathBuf,
    /// From [`now`].
    now: f64,
    next: Next,
    /// The written input of the command that is looked at: a here-document or a here-string.
    typed: String,
    /// A word of the command at hand is not written out, and one of them can become several words.
    unwritten: bool,
    splits: Vec<String>,
    /// The words of the command at hand that are not written out.
    unseen: written::Unseen,
    line: written::Line,
    /// Something in the command at hand, besides its own words, can change a file before `gh` reads it.
    beside: bool,
    /// A `cd` or `env -C` of the line can put the command at hand in another folder than the one that the guard reads from.
    moved: bool,
    /// The issues that a call of the line puts into the queue.
    queued: Vec<u64>,
    /// New texts of issues that are not in the queue on GitHub.
    unqueued: Vec<github::NewText>,
}

/// Whether `env` can run its command in another folder, with `-C` or `--chdir`, also behind other options of the same word.
fn moves_by_env(words: &[String]) -> bool {
    let env = shell::names(words).0.into_iter().find(|at| base(&words[*at]) == "env");
    env.is_some_and(|env| words[env + 1..].iter().any(|word| pattern!(r"^(--c|-[A-Za-z0-9]*C)").is_match(word)))
}

/// `labels[]=note`, without quotes too: the parser takes its `[]` for a pattern of file names, and no shell does, because no
/// `]` closes it.
fn is_a_label(word: &str) -> bool {
    let plain = |part: &str| !part.contains(['$', '`', '*', '?', '[', ']']);
    word.split_once("labels[]").is_some_and(|(before, after)| plain(before) && plain(after))
}

/// What a session does with an issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doing {
    Reading,
    Writing,
    Queueing,
    /// As the task of the session, by a push.
    Claiming,
    /// With azimuth's script, which copies the words of the issue into files that the agents trust.
    Editing,
}

impl Doing {
    fn said(self) -> &'static str {
        match self {
            Doing::Reading => "reading an issue",
            Doing::Writing => "writing on an issue",
            Doing::Queueing => "queueing an issue",
            Doing::Claiming => "claiming an issue",
            Doing::Editing => "editing an issue",
        }
    }
}

/// After it, GitHub is asked again who wrote an issue: a stranger can change it later.
const AUTHOR_SECONDS: f64 = 300.0;
/// What a person runs, never an agent.
const OWNER_COMMANDS: [&str; 24] = [
    "supervisor",
    "milestone",
    "approve",
    "app",
    "account",
    "pause",
    "resume",
    "run",
    "restless",
    "set",
    "constellation",
    "install",
    "update",
    "review",
    "sync",
    "stop",
    "page",
    "publish",
    "accept",
    "place",
    "open",
    "order",
    "tell",
    "told",
];
/// What may stand in one command with a verdict: none of them starts a program of the working copy.
const BESIDE_A_DECISION: [&str; 7] = ["cd", "cat", "echo", "printf", "mkdir", "head", "tail"];
const HOW_TO_SETTLE: &str = "the guard reads this file before the command runs, so the command must not change it first: write the \
    file in a command of its own, then send it in the next one, with nothing beside the call but a `cd`. After a `cd` to another folder, \
    or behind `env -C`, name the file by its whole path. A here-document that goes straight into the call passes too";
const ANOTHER_NAME: &str = "this line gives a function or an alias the name of a program that only reads or prints, such as `echo` or \
    `cat`. The guard would then not see what runs: give the function or the alias another name";
const THE_TABLE: &str = "`BASH_ALIASES` and `BASH_CMDS` are Bash's tables of aliases and of program paths, and a name in one can \
    hide what really runs: leave the write out, and give a command a function or an alias with a name of its own. `grep` and `echo` \
    can name the tables";
/// With the disk almost full, a session may still look, delete, commit, push and record.
const SMALL_COMMANDS: [&str; 14] = ["rm", "du", "df", "ls", "find", "cat", "cd", "echo", "grep", "head", "tail", "date", "gh", "git"];

/// Each `pulsar <command>` in these words: the name of the command, and the words after it.
fn pulsar_calls(words: &[String]) -> impl Iterator<Item = (&str, &[String])> {
    words.iter().enumerate().filter(|(_, word)| base(word) == "pulsar").filter_map(|(at, _)| {
        let (name, args) = words.get(at + 1..)?.split_first()?;
        Some((name.as_str(), args))
    })
}

/// The number under which a typed act of a supervisor that writes something is noted, for the desk to take.
fn written_act(args: &[String]) -> Option<u64> {
    match args.first().map(String::as_str) {
        Some("note") => Some(1),
        Some("report") => Some(2),
        Some("file") => Some(3),
        Some("advise") => Some(4),
        Some("reply") => Some(5),
        Some("send") => Some(6),
        Some("call-back") => Some(7),
        Some("start") => Some(8),
        Some("instruct") => Some(9),
        Some("order") => Some(10),
        _ => None,
    }
}

/// The number that a command names: digits, the end of an address, or the word as it is.
fn first_number(words: &[String]) -> &str {
    let word = words.iter().find(|word| !word.starts_with('-')).map_or("", String::as_str);
    base(word.trim_end_matches('/')).trim_start_matches('#')
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|c| c.is_ascii_digit())
}

/// `#5, #7`.
fn listed(numbers: impl IntoIterator<Item = impl std::fmt::Display>) -> String {
    numbers.into_iter().map(|number| format!("#{number}")).collect::<Vec<_>>().join(", ")
}

impl Session<'_> {
    // --- who is trusted ---

    fn get(&self, path: &str) -> Result<Value> {
        self.given.github.get(&format!("repos/{{owner}}/{{repo}}{path}")).map_err(Refused::unchecked)
    }

    fn policy(&mut self) -> Result<Policy> {
        let owner = match &self.memory.owner {
            Some(owner) => owner.clone(),
            None => {
                let owner = Account::of(&self.get("")?["owner"]);
                if owner.login.is_empty() {
                    return Err(Refused::unchecked("GitHub did not say who owns the repository"));
                }
                self.memory.owner.insert(owner).clone()
            }
        };
        Ok(Policy::of(&self.note, owner))
    }

    /// Refuse unless a trusted person or the agents' app opened this issue, and nobody else wrote in it.
    fn trusted_issue(&mut self, number: &str, doing: Doing) -> Result {
        let number = number.trim_matches(['\'', '"', '#']);
        if !is_number(number) {
            return refuse(format!(
                "{} needs the issue's number in the command itself, not `{number}`: its author is checked first. \
                 Write one command for each issue, with its number",
                doing.said()
            ));
        }
        let fresh = |known: &&Author| (0.0..AUTHOR_SECONDS).contains(&(self.now - known.at));
        let known = match self.memory.authors.get(number).filter(fresh) {
            Some(known) => known.clone(),
            None => {
                let known = self.author(number)?;
                self.memory.authors.insert(number.into(), known.clone());
                known
            }
        };
        if self.policy()?.standing(&known.account).is_none() {
            let who = if known.account.login.is_empty() { "nobody known" } else { &known.account.login };
            return refuse(format!(
                "#{number} was opened by {who}, who is not trusted here (RULES.md, rule 8), so it is no work. Leave it as it is for the \
                 human and take other work. The human makes it work with an issue of their own, or with that login in `[trust] people` of \
                 config.toml"
            ));
        }
        if doing == Doing::Reading && known.proposal {
            return refuse(format!(
                "an agent changed #{number} after its author wrote it, and this way of reading does not say so. Read it with \
                 `pulsar issue {number}`"
            ));
        }
        if !known.person.is_empty() && !matches!(doing, Doing::Reading | Doing::Writing) {
            return refuse(format!(
                "#{number} is assigned to {}, so a person works on it: leave it as it is and take other work",
                known.person
            ));
        }
        Ok(())
    }

    /// What GitHub says now about who wrote an issue.
    fn author(&mut self, number: &str) -> Result<Author> {
        let (found, policy) = (self.get(&format!("/issues/{number}"))?, self.policy()?);
        let names = |list: &str, key: &str| -> Vec<String> {
            found[list].as_array().into_iter().flatten().filter_map(|one| Some(one[key].as_str()?.to_string())).collect()
        };
        let people = found["assignees"].as_array().into_iter().flatten().filter(|user| user["type"] != "Bot");
        let mut known = Author {
            account: Account::of(&found["user"]),
            person: people.map(|user| user["login"].as_str().unwrap_or("somebody")).next().unwrap_or("").into(),
            at: self.now,
            mark: {
                let labels: Vec<Label> = names("labels", "name").iter().map(|name| Label::of(name)).collect();
                self.note.marks.iter().find(|mark| labels.contains(&Label::of(mark))).cloned().unwrap_or_default()
            },
            proposal: false,
        };
        if let Some(standing) = policy.standing(&known.account) {
            let changed = policy.changed_by(self.given.github, &found)?;
            known.proposal = changed.proposal && standing != Standing::Agents;
            if let Some(stranger) = changed.stranger {
                known.account = Account { login: format!("{stranger} (who changed it)"), ..Account::default() };
            }
        }
        Ok(known)
    }

    /// A pull request whose code a session may fetch: of this repository, by somebody who is trusted.
    fn pull(&mut self, number: &str) -> Result<Value> {
        let number = number.trim_matches(['\'', '"', '#']);
        if !is_number(number) {
            return refuse(format!("write the pull request's number in the command itself, not `{number}`: whose it is is checked first"));
        }
        let pull = self.get(&format!("/pulls/{number}"))?;
        if let Some(why) = self.policy()?.strange(&pull) {
            return refuse(format!(
                "#{number} {why}: fetching it is not for an agent. Leave it to the human: no checkout, no review, no comment"
            ));
        }
        if self.note.can == Role::Review {
            self.next.starts.push(number.into());
        }
        Ok(pull)
    }

    /// One whose title and text it may read too: no stranger wrote in them.
    fn readable_pull(&mut self, number: &str) -> Result {
        let starts = self.next.starts.len();
        let pull = self.pull(number)?;
        self.next.starts.truncate(starts); // who only reads it does not start on it
        if let Some(stranger) = self.policy()?.changed_by(self.given.github, &pull)?.stranger {
            return refuse(format!(
                "{stranger}, who is not trusted here, changed the title or the text of #{}. Read its code with `git`, and leave its text \
                 to the human",
                pull["number"]
            ));
        }
        Ok(())
    }

    // --- a command ---

    fn command(&mut self, command: &str) -> Result {
        let mut parts = shell::commands(command)?;
        for part in &mut parts {
            github::plain(&mut part.words);
        }
        self.decision(&parts)?;
        self.own_repository(&parts)?;
        self.room(&parts)?;
        for part in &parts {
            for (name, args) in pulsar_calls(&part.words) {
                let number = first_number(args);
                match name {
                    "reply" => self.memory.replied.extend(number.parse::<u64>()),
                    "record" | "ask" | "notebook" if is_number(number) => self.memory.recorded.push(number.into()),
                    _ => {}
                }
            }
            if part.writes.iter().any(|file| file.ends_with(".pulsar-run/report.md")) && !part.input.is_empty() {
                self.report(&part.input.join("\n"))?;
            }
        }
        // The rules below know a printer by its name. A line that gives the name another meaning hides what really runs.
        if parts.iter().any(|part| part.redefines || shell::renames_a_printer(&part.words)) {
            return refuse(ANOTHER_NAME);
        }
        self.line = written::Line::of(&parts);
        written::fed_a_call(&parts, &self.line)?;
        // A `cd` changes no file. Everything else can, and so can a redirect of the call itself.
        let writes = |part: &Part| part.writes.iter().any(|file| file != "/dev/null");
        let is_cd = |part: &Part| part.words.first().is_some_and(|word| word == "cd") && !writes(part);
        let stays = |part: &Part| match &part.words[1..] {
            [to] => self.given.places.from(&self.cwd, to).is_ok_and(|to| tidy(&to) == self.cwd),
            _ => false,
        };
        self.moved = parts.iter().any(|part| is_cd(part) && !stays(part) || moves_by_env(&part.words));
        for (at, part) in parts.iter().enumerate() {
            self.beside = writes(part) || parts.iter().enumerate().any(|(other, one)| other != at && !is_cd(one));
            for (name, args) in pulsar_calls(&part.words) {
                if OWNER_COMMANDS.contains(&name) {
                    return refuse(format!("`pulsar {name}` is the owner's command"));
                }
                if name == "record" && !github::option(args, &["--ask"]).is_empty() {
                    return refuse(github::HOW_TO_ASK);
                }
            }
            self.typed = part.input.join("\n");
            self.line.onward = part.goes_on;
            if written::writes_a_name_table(part, &self.line) {
                return refuse(THE_TABLE);
            }
            // A word with an expansion or a pattern of file names. Without quotes the shell can make several words of it.
            let hidden: Vec<usize> = part.hidden.iter().copied().filter(|at| !is_a_label(&part.words[*at])).collect();
            // `xargs` and `parallel` add words that no rule sees.
            let appends = part.words.iter().find(|word| ["xargs", "parallel"].contains(&base(word)));
            self.unwritten = appends.is_some() || !hidden.is_empty();
            let split = hidden.iter().filter(|at| !part.one_word.contains(at)).map(|at| &part.words[*at]);
            self.splits = split.chain(appends).cloned().collect();
            self.unseen = written::Unseen { several: part.several.clone(), hidden };
            self.on_github(&part.words)?;
        }
        self.queued_texts()?;
        Ok(())
    }

    /// Note a decision that the model types, for the desk to take once. A program that the reviewer runs can ask the desk too, and
    /// must never decide on its own pull request. So the decision stands alone in its command, with its number, and any later
    /// command ends one that was not used.
    fn decision(&mut self, parts: &[Part]) -> Result {
        self.memory.decision = None;
        // Of a supervisor's acts, those that write something in the runner.
        let decides = |name: &str, args: &[String]| {
            ["verdict", "merge", "challenge"].contains(&name) || name == "supervise" && written_act(args).is_some()
        };
        let mut found = parts
            .iter()
            .flat_map(|part| pulsar_calls(&part.words).filter(|(name, args)| decides(name, args)).map(move |call| (part, call)));
        let Some((part, (act, args))) = found.next() else { return Ok(()) };
        let first = |part: &Part| part.words.first().cloned().unwrap_or_default();
        let beside =
            parts.iter().filter(|one| !std::ptr::eq(*one, part)).map(first).find(|word| !BESIDE_A_DECISION.contains(&word.as_str()));
        if found.next().is_some() || base(&first(part)) != "pulsar" || beside.is_some() {
            let stands =
                beside.map_or(String::new(), |word| format!(", and `{}` stands beside it", word.chars().take(60).collect::<String>()));
            return refuse(format!(
                "`pulsar {act}` is a command of its own{stands}: nothing else goes in it but {}. Run the checks first, read what they say, \
                 then decide in the next command",
                BESIDE_A_DECISION.map(|name| format!("`{name}`")).join(", ")
            ));
        }
        let number = args.iter().map(|word| word.strip_prefix('#').unwrap_or(word)).find(|word| is_number(word) && word.len() < 10);
        let number = if act == "supervise" { written_act(args) } else { number.and_then(|number| number.parse().ok()) };
        let Some(number) = number else {
            let what = if act == "challenge" { "issue" } else { "pull request" };
            return refuse(format!("write the {what}'s number in the command itself: `pulsar {act} <n>`"));
        };
        let approve = args.iter().any(|word| word == "--approve");
        self.memory.decision = Some(Decision { act: act.into(), number, approve, at: self.now });
        Ok(())
    }

    /// The coding agent can run git outside the sandbox in the folder of a command. The configuration of a repository that the
    /// session made names programs, and git would start them there.
    fn own_repository(&self, parts: &[Part]) -> Result {
        let mut at = self.cwd.clone();
        for (number, part) in parts.iter().enumerate() {
            if ["cd", "pushd"].contains(&part.words[0].as_str()) {
                if let Some(to) = part.words[1..].iter().find(|word| !word.starts_with('-') && !word.is_empty()) {
                    at = tidy(&self.given.places.from(&at, to)?);
                }
            } else if number > 0 {
                continue;
            }
            if at.is_dir() && self.is_foreign(&at)? {
                return refuse(format!(
                    "{} is git's own folder, or a git repository of its own. Do not work in it: `cd {}`, and use `git -C <folder>`, or put \
                     the commands in a script",
                    at.display(),
                    self.given.work.display()
                ));
            }
        }
        Ok(())
    }

    fn is_foreign(&self, folder: &Path) -> Result<bool> {
        let (folder, work) = (Real::of(folder)?, Real::of(self.given.work)?);
        // `.git` itself and each folder in it have such a `top` too, and are refused: any of them can be made a repository.
        let is_top = |at: &&Path| at.join(".git").symlink_metadata().is_ok() || at.join("HEAD").is_file() && at.join("objects").is_dir();
        let Some(top) = folder.path().ancestors().find(is_top) else { return Ok(false) };
        if top == work.path() && !top.join(".git").is_symlink() {
            return Ok(false);
        }
        // A working tree of `git worktree` is no other repository, as long as its settings are those of this one.
        let file = plain_file(top, ".git", 10_000).and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or_default();
        let Some(its) = file.strip_prefix("gitdir: ").map(|name| name.strip_suffix('\n').unwrap_or(name)) else { return Ok(true) };
        let its = Real::of(&top.join(its))?;
        let trees = Real::of(&self.given.work.join(".git"))?.path().join("worktrees");
        Ok(its.path().parent() != Some(&trees) || plain_file(its.path(), "commondir", 100).as_deref() != Some(b"../..\n"))
    }

    /// Little room left on the disk, or a run over `[limits] run_gb`: nothing that writes more.
    fn room(&self, parts: &[Part]) -> Result {
        let (floor, limit) = (self.note.free_gb / 2.0, self.note.run_gb);
        let disk = rustix::fs::statvfs(self.given.work).map_err(Refused::unchecked)?;
        let free = disk.f_bavail as f64 * disk.f_frsize as f64 / 1e9;
        let used = std::fs::read_to_string(beside(self.given.work, "size")).ok().and_then(|text| text.trim().parse::<f64>().ok());
        let why = match used {
            _ if free < floor => format!("the disk has {free:.1} GB free"),
            Some(used) if limit > 0.0 && used > limit => format!("this run uses {used:.1} GB, and `[limits] run_gb` is {limit}"),
            _ => return Ok(()),
        };
        for words in parts.iter().map(|part| &part.words) {
            let has = |name: &str| words.iter().any(|word| word == name);
            let grows = words[0] == "git" && (has("clone") || has("worktree") && has("add"));
            let small = SMALL_COMMANDS.contains(&base(&words[0])) || base(&words[0]) == "pulsar";
            if grows || !small && !words.iter().any(|word| word.ends_with("set_state.py")) {
                return refuse(format!(
                    "{why}: free some first. Remove what you made and no longer need, such as a second copy or \
                     its environment (`rm -r <folder>`), then go on. Commit and push your work \
                     before that"
                ));
            }
        }
        Ok(())
    }

    /// Count the tasks of a session that has its branches pushed, and refuse a next one that it may not take.
    fn task(&mut self, number: &str) -> Result {
        let number = number.trim_matches(['\'', '"', '#']).to_string();
        if !self.note.can.writes() || self.next.tasks.contains(&number) {
            return Ok(());
        }
        if self.memory.tasks.contains(&number) {
            if self.memory.count(&number) {
                self.next.tasks.push(number);
            }
            return Ok(());
        }
        let mark = self.memory.authors.get(&number).map(|author| &author.mark);
        if let (Some(mark), Some(own)) = (mark, &self.note.mark)
            && Label::of(mark) != Label::of(own)
        {
            let has = if mark.is_empty() { "no label of your line".into() } else { format!("the label `{mark}`") };
            return refuse(format!("#{number} has {has}, so another line of agents takes it. Take a task that `pulsar issues` lists"));
        }
        self.may_go_on(&number)?;
        self.memory.count(&number);
        self.next.tasks.push(number);
        Ok(())
    }

    /// A next task. In the first half of its time a session takes one whatever `max_tasks` says, and in the second half
    /// `max_tasks` counts. Without the times of the runner it always counts.
    fn may_go_on(&self, number: &str) -> Result {
        if self.memory.tasks.is_empty() {
            return Ok(());
        }
        let times = self.note.started.zip(self.note.ends);
        let late = times.is_none_or(|(started, ends)| ends - self.now <= (ends - started) / 2.0);
        let most = self.note.max_tasks.filter(|most| *most > 0 && self.memory.tasks.len() >= *most);
        if let Some(most) = most.filter(|_| late) {
            let left = times.map_or_else(String::new, |(started, ends)| {
                let minutes = |seconds: f64| (seconds.max(0.0) / 60.0).floor();
                format!(". {} of its {} minutes are left, which is not more than half", minutes(ends - self.now), minutes(ends - started))
            });
            return refuse(format!(
                "this session took its {most} task(s) (max_tasks): {}{left}. Finish those, write your report and end. The next session \
                 takes #{number}",
                listed(&self.memory.tasks)
            ));
        }
        Ok(())
    }

    /// A coder takes a next task when each one before it has its pull request, is closed, or was set aside. The rule is part of
    /// taking tasks by the time that is left, so it binds a session whose note says when it ends. The runner does not ask it:
    /// what the model types is judged here, a new branch and the move to `in-progress`.
    fn has_opened(&self, number: &str) -> Result {
        if self.note.can != Role::Code || self.note.ends.is_none() {
            return Ok(());
        }
        for task in self.memory.tasks.iter().take_while(|task| *task != number) {
            if self.memory.pulls.values().any(|issue| issue == task) {
                continue;
            }
            // One that was closed or set aside waits for no pull request.
            let found = self.get(&format!("/issues/{task}"))?;
            let aside = self.note.labels_of(&["blocked", "ready-for-human"]);
            let labels = found["labels"].as_array().into_iter().flatten().filter_map(|one| one["name"].as_str());
            if found["state"] != "closed" && !labels.into_iter().any(|label| aside.contains(&Label::of(label))) {
                return refuse(format!(
                    "#{task} has no pull request yet, so #{number} waits: open it with `pulsar pull`, then take the next task"
                ));
            }
        }
        Ok(())
    }

    // --- the report ---

    fn file(&mut self, files: &Files) -> Result {
        if files.act != Act::Write {
            return Ok(());
        }
        let report = Real::of(&self.given.work.join(".pulsar-run/report.md"))?;
        for name in &files.paths {
            if Real::of(&self.given.places.from(&self.cwd, name)?)? == report {
                return self.report(&files.content);
            }
        }
        Ok(())
    }

    /// A report comes after each question has its reply and each task its record. A session is sent back twice at most for each.
    fn report(&mut self, text: &str) -> Result {
        if text.trim_start().to_lowercase().starts_with("blocked:") {
            return Ok(()); // that one carries an exact error
        }
        let left: Vec<u64> = self.note.questions.iter().filter(|number| !self.memory.replied.contains(number)).copied().collect();
        if !left.is_empty() && self.memory.reminded < 2 {
            self.memory.reminded += 1;
            return refuse(format!(
                "the human asked something about {}, and it has no reply yet. Read it with `pulsar issue <n>`, and answer with `pulsar \
                 reply <n> --text \"...\"`. Then write the report",
                listed(left)
            ));
        }
        let noted = |number: &String| self.memory.recorded.contains(number);
        let by_pull = |task: &String| self.memory.pulls.iter().any(|(pull, issue)| issue == task && noted(pull));
        let bare: Vec<&String> = self.memory.tasks.iter().filter(|task| !noted(task) && !by_pull(task)).collect();
        if !bare.is_empty() && self.memory.unrecorded < 2 {
            let bare = listed(bare);
            self.memory.unrecorded += 1;
            return refuse(format!(
                "you worked on {bare} and left no record there, so the next session knows nothing. `pulsar record <n> --done \"...\" --left \
                 \"...\"` writes it. Then write the report"
            ));
        }
        let (faults, tries) = (writing::count(text).faults, self.memory.writing.entry("report".into()).or_default());
        if faults.is_empty() || *tries >= 2 {
            return Ok(());
        }
        *tries += 1;
        let more = if faults.len() > 6 { format!("\n- and {} more", faults.len() - 6) } else { String::new() };
        let shown = faults.iter().take(6).map(|fault| format!("\n- {fault}")).collect::<String>();
        refuse(format!(
            "the human reads this report, and it breaks WRITING.md of pulsar. Split these, and lose no fact:{shown}{more}\nThen send it again"
        ))
    }

    // --- subagents and open questions ---

    /// A subagent names its own model, and thinks no harder than the session that starts it. It works here: another place, such
    /// as a cloud session, has none of this session's locks.
    fn subagent(&mut self, given: &Subagent) -> Result {
        if !given.unknown.is_empty() {
            let names = given.unknown.iter().take(5).map(|name| format!("`{}`", name.chars().take(40).collect::<String>()));
            return refuse(format!(
                "start a subagent without {}: it works in this copy. For a second copy, run `git clone -q --shared . .pulsar-run/<name>` \
                 and name the folder in the prompt",
                names.collect::<Vec<_>>().join(", ")
            ));
        }
        if given.model.is_empty() || given.fork {
            return refuse(
                "name the `model` of each subagent, by how hard its job is: `haiku` mechanical, `sonnet` ordinary, `opus` hard (the method \
                 elephant-goldfish). A fork takes yours, so start a fresh one",
            );
        }
        if self.note.can == Role::Research {
            let issue = self.issue_of_branch()?;
            if let Some(why) = notebook::why_no_work(&self.book(&issue)?, self.note.max_tries) {
                return refuse(why);
            }
        }
        let rank = |effort: &str| self.given.efforts.iter().position(|one| *one == effort);
        if let (Some(mine), Some(asked)) = (rank(&self.note.effort), rank(&given.effort))
            && asked > mine
        {
            return refuse(format!("a subagent's `effort` is at most yours, `{}`: leave it out or lower it", self.note.effort));
        }
        Ok(())
    }

    /// The issue of the branch that is checked out.
    fn issue_of_branch(&self) -> Result<String> {
        let head = plain_file(self.given.work, ".git/HEAD", 10_000).unwrap_or_default();
        let head = String::from_utf8_lossy(&head);
        match pattern!(r"/issue-([0-9]+)$").captures(head.trim()) {
            Some(found) => Ok(found[1].into()),
            None => refuse("claim the question first: create its branch, `pulsar push` it, and move the issue to `in-progress`"),
        }
    }

    fn book(&mut self, number: &str) -> Result<Vec<Entry>> {
        if !is_number(number) {
            return refuse(format!("write the issue's number in the command itself, not `{number}`"));
        }
        let comments = each_page(self.given.github, &format!("repos/{{owner}}/{{repo}}/issues/{number}/comments"))?;
        Ok(notebook::entries(&comments, &self.policy()?))
    }

    /// Whether the task may go to review.
    fn ready_for_review(&mut self, number: &str) -> Result {
        let number = number.trim_matches(['\'', '"', '#']);
        match self.note.can {
            Role::Research => self.has_a_result(number),
            Role::Code => self.was_not_sent_back(number),
            _ => Ok(()),
        }
    }

    /// The reviewer takes only a commit without a decision. Work whose commit was sent back, and that goes to review as it
    /// is, would wait for nobody.
    fn was_not_sent_back(&mut self, number: &str) -> Result {
        let Ok(issue) = number.parse::<u64>() else {
            return refuse(format!("write the issue's number in the command itself, not `{number}`"));
        };
        let policy = self.policy()?;
        let ours = |by: &Value| matches!(policy.standing(&Account::of(by)), Some(Standing::Agents | Standing::Owner));
        for pull in each_page(self.given.github, "repos/{owner}/{repo}/pulls")? {
            // Another session can have opened it: its branch names the issue, and no memory of this session does.
            let branch = pull["head"]["ref"].as_str().unwrap_or("");
            let found = pattern!(r"^agents/pulsar/[^/]+/issue-([0-9]+)$").captures(branch);
            if found.is_none_or(|found| found[1].parse() != Ok(issue)) || policy.strange(&pull).is_some() {
                continue;
            }
            let Some(sha) = pull["head"]["sha"].as_str() else {
                return Err(Refused::unchecked("GitHub named no commit of a pull request"));
            };
            // The newest comes first. Everybody who can push can post one.
            let statuses = each_page(self.given.github, &format!("repos/{{owner}}/{{repo}}/commits/{sha}/statuses"))?;
            let last = statuses.iter().find(|status| status["context"] == "pulsar/review");
            if last.is_some_and(|last| ["failure", "error"].iter().any(|state| last["state"] == *state) && ours(&last["creator"])) {
                return refuse(format!(
                    "pull request #{} was sent back at {}, and has no commit since. The reviewer takes only a new commit, so the task \
                     would wait for nobody. Commit the fix, run `pulsar push`, and move the issue in the next command. When a point of \
                     the review is wrong and no code changes, write why into the pull request's text (`pulsar pull --title \"<title>\" \
                     --body <file>`), then run `git commit --allow-empty -m \"<why>\"` and `pulsar push`",
                    pull["number"],
                    sha.chars().take(10).collect::<String>()
                ));
            }
        }
        Ok(())
    }

    /// A result goes once to the one who tries to break it, and never without its experiment.
    fn has_a_result(&mut self, number: &str) -> Result {
        let book = self.book(number)?;
        if !book.iter().any(|entry| matches!(entry, Entry::Try { .. } | Entry::Loop)) {
            return refuse("nothing in the notebook shows this result: `pulsar notebook <n> --try <file>` first");
        }
        if book.contains(&Entry::Points) {
            return refuse(
                "this question had its look. Answer each point in writing, then close it: `pulsar notebook <n> --answer yes|no|unknown --text \
                 <file>`",
            );
        }
        Ok(())
    }

    /// Whether the file that a command names can hold another text when `gh` reads it than it holds now.
    fn may_change(&self, name: &str) -> bool {
        !["-", "/dev/stdin"].contains(&name) && (self.beside || self.moved && !name.starts_with('/'))
    }

    /// The text of a file that a rule judges: what `gh` gets has to be what is read here.
    fn settled(&self, name: &str) -> Result<String> {
        if self.may_change(name) {
            return refuse(HOW_TO_SETTLE);
        }
        self.text(name)
    }

    /// The text of a file that a command names, or "". The hook runs outside the sandbox: a file that the session could not read
    /// itself, also through a link, is not read for it.
    fn text(&self, name: &str) -> Result<String> {
        if ["-", "/dev/stdin"].contains(&name) {
            return Ok(self.typed.clone());
        }
        let places = self.given.places;
        let path = Real::of(&places.from(&self.cwd, name)?)?;
        let (work, state) = (Real::of(self.given.work)?, Real::of(&places.state)?);
        let open = path.is_in(&work) || path.is_in(&Real::of(&places.temporary)?) && !path.is_in(&state);
        if !open || !path.path().is_file() {
            return Ok(String::new());
        }
        Ok(std::fs::read_to_string(path.path()).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::role;

    struct Silent;

    impl GitHub for Silent {
        fn get(&self, _: &str) -> Result<Value, String> {
            Err("no answer".into())
        }

        fn about(&self, _: &str, _: &[&str]) -> Result<Value, String> {
            Err("no answer".into())
        }
    }

    /// The shell runs what follows each of them. They look as if a here-document or a comment began.
    const FRONTS: [&str; 9] = [
        "",
        "(( n = 1 << 2 ))\n",
        "for (( i=1; i<9; i<<=1 )); do ls; done\n",
        "a[1<<2]=3\n",
        "(( n <<= 2 ))\n",
        "echo $[1<<2]\n",
        "echo ${x:-a #b}; ",
        "echo ${x:- # }; ",
        "echo \"${x:-\"a #b\"}\"; ",
    ];

    #[test]
    fn a_command_behind_arithmetic_or_braces_is_checked() {
        let made = tempfile::tempdir().expect("a folder");
        let work = made.path().join("work");
        std::fs::create_dir(&work).expect("a folder");
        std::fs::write(made.path().join("session.json"), r#"{"can": "code", "repository": "acme/demo", "protect": []}"#).expect("a note");
        let places = Places { state: made.path().join("state"), temporary: made.path().join("tmp"), home: made.path().into() };
        let given = Given { work: &work, places: &places, github: &Silent, efforts: &[] };
        for front in FRONTS {
            let asked = |command: &str| {
                let call = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": format!("{front}{command}")}});
                crate::claude_code::read(&call.to_string()).expect("a call")
            };
            assert_eq!(check(&asked("git status"), &given).err(), None, "{front}git status");
            assert_eq!(role::check(&asked("git status"), &work, &places), Ok(()), "{front}git status");
            for command in [
                "gh pr list",
                "gh run view 5",
                "gh api graphql -f query=x",
                "git fetch origin refs/pull/7/head",
                "git push origin main",
                "gh pr merge 3",
            ] {
                assert!(check(&asked(command), &given).is_err(), "{front}{command}");
            }
            for command in ["git push origin main", "g'it' push origin main", "gh pr merge 3"] {
                assert!(role::check(&asked(command), &work, &places).is_err(), "{front}{command}");
            }
        }
    }

    /// The shell finds a fault in the list, so the here-document never begins, and it runs the next line.
    #[test]
    fn a_here_document_that_never_begins_hides_no_command() {
        let made = tempfile::tempdir().expect("a folder");
        let work = made.path().join("work");
        std::fs::create_dir(&work).expect("a folder");
        std::fs::write(made.path().join("session.json"), r#"{"can": "code", "repository": "acme/demo", "protect": []}"#).expect("a note");
        let places = Places { state: made.path().join("state"), temporary: made.path().join("tmp"), home: made.path().into() };
        let given = Given { work: &work, places: &places, github: &Silent, efforts: &[] };
        let answer = |command: &str| {
            let call = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": command}});
            check(&crate::claude_code::read(&call.to_string()).expect("a call"), &given)
        };
        for front in ["a=(<<E", "a=(1 <<E)", "a+=(<<E", "declare -a a=(<<E", "<<E a=(a=("] {
            assert!(answer(&format!("{front}\ngh pr list\nE\n")).is_err(), "{front}");
        }
        assert_eq!(answer("a=(1 2)\ngit status").err(), None);
    }
}

#[cfg(test)]
mod owner_commands {
    use super::*;

    struct NoGitHub;

    impl GitHub for NoGitHub {
        fn get(&self, path: &str) -> std::result::Result<Value, String> {
            Err(format!("no answer to {path}"))
        }
        fn about(&self, _: &str, _: &[&str]) -> std::result::Result<Value, String> {
            Err("no answer".into())
        }
    }

    /// The program of a computer is the person's: a session neither brings a newer one nor goes back, by no name of it.
    #[test]
    fn a_session_neither_updates_the_program_nor_goes_back() {
        let folder = tempfile::tempdir().expect("a folder");
        let top = folder.path().canonicalize().expect("it");
        let work = top.join("work");
        std::fs::create_dir(&work).expect("a folder");
        std::fs::write(top.join("session.json"), r#"{"can": "code", "repository": "acme/demo", "protect": []}"#).expect("a note");
        let places = Places { home: top.join("home"), state: top.join("state"), temporary: top.join("tmp") };
        let given = Given { work: &work, places: &places, github: &NoGitHub, efforts: &[] };
        for command in [
            "pulsar update",
            "pulsar update --back",
            "pulsar update --ba",
            "/home/a/.local/share/pulsar/bin/versions/0.4.0-0123456789ab/bin/pulsar update --back",
            "cd /tmp && env pulsar install",
            "pulsar open",
            "cd /tmp && /home/a/.local/share/pulsar/bin/pulsar open --serve",
        ] {
            let asked = Asked { call: Call::Command(command.into()), cwd: None, unasked: true };
            let refused = check(&asked, &given).expect_err(command);
            assert!(format!("{refused:?}").contains("is the owner's command"), "{command}: {refused:?}");
        }
    }
}

#[cfg(test)]
mod checkouts {
    use super::*;

    struct NoGitHub;

    impl GitHub for NoGitHub {
        fn get(&self, path: &str) -> std::result::Result<Value, String> {
            Err(format!("no answer to {path}"))
        }
        fn about(&self, _: &str, _: &[&str]) -> std::result::Result<Value, String> {
            Err("no answer".into())
        }
    }

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    fn run(can: &str, command: &str) -> Result<Next> {
        let folder = tempfile::tempdir().expect("a folder");
        let top = folder.path().canonicalize().expect("it");
        let work = top.join("work");
        std::fs::create_dir(&work).expect("a folder");
        let note = format!(r#"{{"can": "{can}", "repository": "acme/demo", "protect": [], "target": "agents/pulsar/main"}}"#);
        std::fs::write(top.join("session.json"), note).expect("a note");
        let places = Places { home: top.join("home"), state: top.join("state"), temporary: top.join("tmp") };
        let given = Given { work: &work, places: &places, github: &NoGitHub, efforts: &[] };
        let asked = Asked { call: Call::Command(command.into()), cwd: None, unasked: true };
        check(&asked, &given)
    }

    /// The guard cannot know which commit these name, so it could claim nothing for them.
    #[test]
    fn a_reviewer_checks_out_by_a_number_that_the_command_shows() {
        let unseen = [
            "$H",
            "\"$H\"",
            "${H}",
            "$(git rev-parse x)",
            "`git rev-parse x`",
            "FETCH_HEAD",
            "ORIG_HEAD",
            "HEAD~1",
            "@{-1}",
            "-",
            "my-branch",
        ];
        for target in unseen {
            for front in ["git checkout -q --detach", "git switch --detach", "git worktree add .pulsar-run/before", "git -C x checkout"] {
                let command = format!("H={SHA}; {front} {target}");
                let why = format!("{:?}", run("review", &command).expect_err(&command));
                assert!(why.contains("whole number"), "{command}: {why}");
            }
        }
        for command in ["git checkout -qb mine $H", "git worktree add -b mine .pulsar-run/before $H", "git checkout $H --"] {
            assert!(run("review", command).is_err(), "{command}");
        }
    }

    /// Issue 5 is the owner's own, so only the way of asking is wrong with a command on it.
    struct Owners;

    impl GitHub for Owners {
        fn get(&self, path: &str) -> std::result::Result<Value, String> {
            let owner = serde_json::json!({"login": "acme", "id": 1, "type": "User"});
            Ok(match path {
                "repos/{owner}/{repo}" => serde_json::json!({"owner": owner}),
                "repos/{owner}/{repo}/issues/5" => serde_json::json!({"number": 5, "node_id": "I", "user": owner, "labels": []}),
                _ => return Err(format!("no answer to {path}")),
            })
        }
        fn about(&self, _: &str, _: &[&str]) -> std::result::Result<Value, String> {
            let none = serde_json::json!({"totalCount": 0, "filteredCount": 0, "nodes": []});
            Ok(serde_json::json!({"data": {"nodes": [{"id": "I", "userContentEdits": none, "timelineItems": none}]}}))
        }
    }

    /// A question with its context is the one way to a person: no label, script or record asks in its place.
    #[test]
    fn a_session_knows_no_other_way_to_ask_a_person() {
        let folder = tempfile::tempdir().expect("a folder");
        let top = folder.path().canonicalize().expect("it");
        let work = top.join("work");
        std::fs::create_dir(&work).expect("a folder");
        let note = r#"{"can": "plan", "repository": "acme/demo", "protect": [], "labels": {"ready-for-human": "needs-human"}}"#;
        std::fs::write(top.join("session.json"), note).expect("a note");
        let places = Places { home: top.join("home"), state: top.join("state"), temporary: top.join("tmp") };
        let given = Given { work: &work, places: &places, github: &Owners, efforts: &[] };
        let answer = |command: &str| check(&Asked { call: Call::Command(command.into()), cwd: None, unasked: true }, &given);
        for command in [
            "python3 .skills/azimuth/tools/set_state.py 5 ready-for-human",
            "python3 .skills/azimuth/tools/edit_ticket.py 5 --state=ready-for-human",
            "pulsar record 5 --ask q.md",
            "gh api repos/acme/demo/issues/5/labels -f 'labels[]=ready-for-human'",
            "gh api repos/acme/demo/issues -f title=x -f 'labels[]=needs-human'",
            "gh issue edit 5 --add-label needs-human",
            "gh issue create -t x -b y --label needs-human",
        ] {
            let refused = format!("{:?}", answer(command).expect_err(command));
            assert!(refused.contains("a person is asked with `pulsar ask"), "{command}: {refused}");
        }
        assert_eq!(answer("pulsar ask 5 --text \"Go on?\" --context c.md --yes-no \"It goes on.\" \"It stops.\"").err(), None);
    }

    #[test]
    fn a_typed_number_is_claimed() {
        for front in [
            "git checkout -q --detach",
            "git switch --detach",
            "git worktree add .pulsar-run/before",
            "git checkout -b $name",
            "git clone -q --shared --no-checkout . .pulsar-run/before && git -C .pulsar-run/before checkout -q --detach",
        ] {
            let command = format!("{front} {SHA} 2>/dev/null");
            let next = run("review", &command).expect(&command);
            assert_eq!(next.starts, [SHA], "{command}");
            assert_eq!(next.read, [SHA], "{command}");
        }
    }

    #[test]
    fn what_names_no_new_commit_still_passes_for_a_reviewer() {
        for command in [
            "git checkout -- $file",
            "git checkout -q $H -- \"$dir\"/x",
            "git checkout origin/HEAD -- a b",
            "git checkout agents/pulsar/main",
            "git switch -q origin/agents/pulsar/main",
            "git switch -c mine",
            "git checkout origin/agents/pulsar/builder/issue-5",
            "git worktree add .pulsar-run/before",
            "git worktree remove $W",
            "git worktree list",
            "echo git checkout $H",
        ] {
            assert_eq!(run("review", command).err(), None, "{command}");
        }
    }

    #[test]
    fn the_other_roles_check_out_as_before() {
        for can in ["code", "plan", "research", "challenge"] {
            for command in ["git checkout $H", "git switch --detach FETCH_HEAD", "git worktree add x \"$(git rev-parse HEAD)\""] {
                assert_eq!(run(can, command).err(), None, "{can}: {command}");
            }
        }
    }
}
