//! What a command asks of GitHub, with `git`, `gh` and azimuth's scripts: whose text it shows, and what it changes there.
use serde_json::Value;

use super::api::Api;
use super::{Doing, Session, first_number, is_number};
use crate::note::{Role, WORK_STATES};
use crate::running::{GIT_VALUES, is_assignment, is_time};
use crate::shell::{base, names};
use crate::{Result, pattern, refuse, writing};

pub const HOW_TO_ASK: &str = "a person is asked with `pulsar ask <issue> --text \"<one short question>\" --context <file>` and one of `--yes-no \
    \"<effect of yes>\" \"<effect of no>\"`, or `--choice \"<option>\" \"<its effect>\"` two to four times, or neither for a free answer. \
    `--best <n>` recommends one. It also moves the issue to `ready-for-human`";
const HOW_TO_PUSH: &str =
    "a session puts no code on GitHub by itself. Commit, then run `pulsar push`: the runner checks the branch and pushes it";
const HOW_TO_OPEN: &str = "a pull request is opened, and given a new text, with `pulsar pull --title \"<title>\" --body <file>`, after `pulsar \
    push`. It goes into your target branch";
const HOW_TO_DECIDE: &str = "a pull request is decided with `pulsar verdict <n> --approve --text <file>` or `--send-back`: it comments, posts the \
    status and merges. `pulsar merge <n>` merges one that is approved already";
const HOW_TO_BRING_IN: &str = "bring the target branch in here: `git fetch origin`, `git merge origin/<target>`, then `pulsar push`";
const HOW_TO_LIST: &str = "a list from GitHub has titles that anybody can write. `pulsar issues` and `pulsar pulls` list what the agents may read. \
    What merged is in `git log`";
const HOW_TO_RUNS: &str = "a run of the CI shows titles and output that anybody can write. `pulsar runs --branch <name>` lists the runs of this \
    repository, and `pulsar runs --log <id>` shows what failed in one";
const HOW_TO_READ: &str = "comments can be anybody's text. Read them with `pulsar issue <n>`, for an issue or a pull request: it checks each author \
    with GitHub and says whether the human answered";
const HOW_TO_UNBLOCK: &str = "`pulsar unblock` puts the blocked issues back into the queue. It believes a comment of the agents or of a trusted \
    person only, and the script believes everybody's";
const HOW_TO_STAY: &str = "an agent session reads its own repository only: another one, and a page of github.com, can hold anybody's text. Read this \
    one with `git`, `pulsar issue <n>` and `pulsar pulls`";
const HOW_TO_NOTE: &str = "the notebook of a question has commands: `pulsar notebook <n>` writes a plan, a try or the answer, which closes it, and \
    `pulsar record <n>` any other comment. Move it with `-f labels[]=<state>` written out, never from a file";
const NO_MILESTONE: &str =
    "milestones belong to the human. A finished one stays open: say in your report that it is met, and go to the next one";

/// The states that make an issue the agents' work.
const QUEUE: [&str; 2] = ["ready-for-agent", "in-progress"];
/// Those to which a session moves its own task.
const TAKE: [&str; 2] = ["in-progress", "in-review"];
const HOW_TO_WRITE_OUT: &str = "on an issue that there is, write out each word of the call, with no variable and no `*` or `?` outside \
     quotes, and each label as `-f 'labels[]=<label>'`: the command can change what `gh` gets. A text goes in with `-F body=@<file>`, \
     not with `--input`";
const HUMAN: &str = "ready-for-human";

// --- the words of a command ----------------------------------------------------

/// Every value of an option, as `-f x`, `-fx`, `--field x` or `--field=x`.
pub fn option<'a>(words: &'a [String], names: &[&str]) -> Vec<&'a str> {
    let mut found = Vec::new();
    for (at, word) in words.iter().enumerate() {
        for name in names {
            if word == name {
                found.extend(words.get(at + 1).map(String::as_str));
            } else if let Some(rest) = word.strip_prefix(name) {
                if name.starts_with("--") {
                    found.extend(rest.strip_prefix('='));
                } else if !word.starts_with("--") {
                    found.push(rest.trim_start_matches('='));
                }
            }
        }
    }
    found
}

/// The places of the noun and the verb of the `gh` at `at`: `gh -R o/r issue view` is `gh issue view`.
pub(super) fn noun_and_verb(words: &[String], at: usize) -> Vec<usize> {
    let (mut found, mut at) = (Vec::new(), at + 1);
    while at < words.len() && found.len() < 2 {
        if words[at].starts_with('-') {
            at += if ["-R", "--repo", "--hostname"].contains(&words[at].as_str()) { 2 } else { 1 };
        } else {
            found.push(at);
            at += 1;
        }
    }
    found
}

/// Write gh's own second names of a verb as the first: `gh issue ls` is `gh issue list`.
pub fn plain(words: &mut [String]) {
    for at in 0..words.len() {
        if base(&words[at]) == "gh"
            && let [_, verb] = noun_and_verb(words, at)[..]
        {
            match words[verb].as_str() {
                "ls" => words[verb] = "list".into(),
                "new" => words[verb] = "create".into(),
                _ => {}
            }
        }
    }
}

/// The words after `gh <names>`, or None.
fn gh<'a>(words: &'a [String], names: &[&str]) -> Option<&'a [String]> {
    (0..words.len()).filter(|at| base(&words[*at]) == "gh").find_map(|at| {
        let places = noun_and_verb(words, at);
        let fits = places.len() >= names.len() && names.iter().zip(&places).all(|(name, at)| words[*at] == *name);
        fits.then(|| &words[places[names.len() - 1] + 1..])
    })
}

/// What a `gh issue|pr <verb>` that reads names: its words without the options and their values.
fn named(rest: &[String]) -> Vec<&str> {
    const VALUES: [&str; 15] = [
        "--json",
        "-q",
        "--jq",
        "-t",
        "--template",
        "-R",
        "--repo",
        "--color",
        "-b",
        "--branch",
        "-i",
        "--interval",
        "-e",
        "--exclude",
        "--hostname",
    ];
    let (mut out, mut words) = (Vec::new(), rest.iter());
    while let Some(word) = words.next() {
        if VALUES.contains(&word.as_str()) {
            words.next();
        } else if !word.starts_with('-') {
            out.push(word.as_str());
        }
    }
    out
}

/// The same, with one empty name when it names nothing: then `gh` chooses by itself, also a stranger's.
fn named_or_none(rest: &[String]) -> Vec<&str> {
    let found = named(rest);
    if found.is_empty() { vec![""] } else { found }
}

fn wants_help(words: &[String]) -> bool {
    words.iter().any(|word| word == "--help")
}

/// The subcommand of the `git` in these words, or "".
fn git_verb(words: &[String]) -> &str {
    let Some(at) = words.iter().position(|word| base(word) == "git") else { return "" };
    let mut rest = words[at + 1..].iter();
    while let Some(word) = rest.next() {
        if GIT_VALUES.contains(&word.as_str()) {
            rest.next();
        } else if !word.starts_with('-') {
            return word;
        }
    }
    ""
}

/// The number of a commit, as short as git prints it, or whole.
fn is_commit(word: &str) -> bool {
    (7..=40).contains(&word.len()) && word.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// What `git switch`, `checkout` or `worktree add` in these words goes to. None for other commands, and for a checkout of files,
/// which names them after `--`.
fn checked_out(words: &[String]) -> Option<&str> {
    let git = words.iter().position(|word| base(word) == "git").filter(|at| runs(words, *at))?;
    let mut rest = words[git + 1..].iter().map(String::as_str);
    let verb = loop {
        let word = rest.next()?;
        if GIT_VALUES.contains(&word) {
            rest.next();
        } else if !word.starts_with('-') {
            break word;
        }
    };
    // The options that take the next word, and how many words stand before the target.
    let (letters, long, before): (&str, &[&str], usize) = match verb {
        "checkout" => ("bB", &["--orphan", "--conflict", "--pathspec-from-file"], 0),
        "switch" => ("cC", &["--create", "--force-create", "--orphan", "--conflict"], 0),
        "worktree" if rest.next() == Some("add") => ("bB", &["--reason"], 1),
        _ => return None,
    };
    let (mut found, mut options) = (Vec::new(), true);
    while let Some(word) = rest.next() {
        if options && word == "--" {
            if verb == "checkout" && rest.clone().next().is_some() {
                return None;
            }
            options = false;
        } else if options && word.len() > 1 && word.starts_with('-') {
            // `-qb name`: in a group of letters, the one that takes a value is the last, or its value is in the same word.
            let takes = !word.starts_with("--") && word[1..].find(|c| letters.contains(c)) == Some(word.len() - 2);
            if takes || long.contains(&word) {
                rest.next();
            }
        } else {
            found.push(word);
        }
    }
    found.get(before).copied()
}

/// Whether the word at `at` can be the program that runs. `names` follows each wrapper that it knows. The second rule knows no
/// option, so it also covers one that `names` does not know: only assignments, options, numbers and words that start a program
/// stand in front.
pub(super) fn runs(words: &[String], at: usize) -> bool {
    const LEADING: [&str; 19] = [
        "env", "command", "exec", "nohup", "time", "timeout", "sudo", "xargs", "nice", "stdbuf", "if", "then", "elif", "else", "while",
        "until", "do", "!", "{",
    ];
    let leads = |word: &String| is_assignment(word) || word.starts_with('-') || is_time(word) || LEADING.contains(&base(word));
    words[..at].iter().all(leads) || names(words).0.contains(&at)
}

/// The place of azimuth's script, wherever it stands: also behind an option of Python that takes the next word.
pub(super) fn script_at(words: &[String]) -> Option<usize> {
    words.iter().position(|word| is_script(word))
}

pub(super) fn is_script(word: &str) -> bool {
    ["set_state.py", "edit_ticket.py"].contains(&base(word))
}

/// What a session may call by name. `gh api` has rules of its own.
fn is_known(noun: &str, verb: &str) -> bool {
    let verbs: &[&str] = match noun {
        "api" | "help" | "version" | "completion" => return true,
        "issue" => &["view", "create", "edit", "comment", "close", "reopen"],
        "pr" => &["view", "diff", "checks", "checkout", "comment"],
        "label" => &["list"],
        "release" => &["view", "list"],
        "repo" => &["view", "clone"],
        "auth" => &["status"],
        "ruleset" => &["view", "list", "check"],
        _ => return false,
    };
    verb.is_empty() || verbs.contains(&verb)
}

/// A path with its `%2F` and the like written out.
fn unquoted(text: &str) -> String {
    let (bytes, mut out, mut at) = (text.as_bytes(), Vec::new(), 0);
    while at < bytes.len() {
        let hex = bytes.get(at + 1..at + 3).filter(|_| bytes[at] == b'%').and_then(|hex| std::str::from_utf8(hex).ok());
        match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether a session may read this part of its own repository with `gh api`. The rest can hold anybody's text.
fn may_read(tail: &str) -> bool {
    let of_a_pull = pattern!(r"^(commits|git)/.*\bpull/").is_match(tail);
    !of_a_pull
        && pattern!(
            r"^((milestones(/[^/]+(/labels)?)?|labels(/[^/]+)?|issues/[0-9]+(/labels)?|pulls/[0-9]+(/(files|commits|merge))?|commits(/.+)?|branches(/.+)?|rules/branches/.+|compare/[^:]+|contents(/.*)?|readme|languages|topics|tags|activity|releases(/(latest|[0-9]+|tags/.+))?|git/(ref|refs|matching-refs|trees|commits|blobs|tags)\b.*)?/?)$"
        )
        .is_match(tail)
}

impl Session<'_> {
    pub(super) fn on_github(&mut self, words: &[String]) -> Result {
        let call = gh(words, &["api"]).map(Api::read).transpose()?;
        self.writes_code(words, call.as_ref())?;
        if let Some(call) = &call {
            self.api(call)?;
        }
        self.elsewhere(words)?;
        self.gh_verbs(words)?;
        self.states(words)?;
        // Behind the rules above, which say more about a call that they refuse themselves.
        self.unseen.in_a_call(words)?;
        if ["switch", "checkout", "worktree"].contains(&git_verb(words)) {
            self.unseen_target(words)?;
            self.starts_on(words);
        }
        if words.iter().any(|word| base(word) == "git") {
            for word in words {
                self.strangers_refs(word)?;
            }
        }
        Ok(())
    }

    /// A reviewer claims a pull request by the commit that it checks out. A target that the command does not show, such as `$H`
    /// or `FETCH_HEAD`, would claim nothing in silence, and a second reviewer would do the same review.
    fn unseen_target(&self, words: &[String]) -> Result {
        if self.note.can != Role::Review {
            return Ok(());
        }
        let target = &self.note.target;
        let known = |word: &str| {
            !word.contains(['$', '`'])
                && (is_commit(word)
                    || pattern!(r"/issue-[0-9]+$").is_match(word)
                    || ["HEAD", "origin/HEAD"].contains(&word)
                    || !target.is_empty() && word.strip_prefix("origin/").unwrap_or(word) == target)
        };
        match checked_out(words).filter(|word| !known(word)) {
            None => Ok(()),
            Some(word) => {
                let word: String = word.chars().take(60).collect();
                refuse(format!(
                    "the guard cannot see which commit `{word}` is, so your review would claim nothing. Type the whole number of the commit \
                     in the command: `git checkout --detach <40 signs>`. For files, put `--` before them"
                ))
            }
        }
    }

    /// What the session goes to work on when it checks this out.
    fn starts_on(&mut self, words: &[String]) {
        let reviews = self.note.can == Role::Review;
        for word in &words[1..] {
            let issue = pattern!(r"/issue-([0-9]+)$").captures(word).map(|found| found[1].to_string());
            match issue {
                Some(issue) if self.note.can.writes() || self.note.can == Role::Challenge => self.next.starts.push(issue),
                issue if issue.is_some() || reviews && is_commit(word) => {
                    self.next.starts.push(word.strip_prefix("origin/").unwrap_or(word).into());
                }
                _ => {}
            }
            if reviews && is_commit(word) && word.len() == 40 && !words.iter().any(|word| word == "--") {
                self.next.read.push(word.clone());
            }
        }
    }

    /// GitHub keeps the head of every pull request as `refs/pull/<n>/head`, those of forks too.
    fn strangers_refs(&mut self, word: &str) -> Result {
        let numbers = |pattern: &regex::Regex| pattern.captures_iter(word).map(|found| found[1].to_string()).collect::<Vec<_>>();
        let mut pulls = numbers(pattern!(r"(?:^|[+:/])pull/([^/\s:]+)/(?:head|merge)"));
        if pulls.is_empty() {
            pulls = numbers(pattern!(r"(?:^[+^]?|[+:=.]|refs/)pull/([^/\s:?&]+)"));
        }
        for number in pulls {
            self.pull(&number)?;
        }
        let place = word.strip_prefix(['+', '^']).unwrap_or(word).strip_prefix("refs/");
        let many = place.is_some_and(|place| {
            let own = ["heads/", "tags/", "remotes/", "pulsar/"].iter().any(|own| place.starts_with(own));
            !own && place.split(':').next().is_some_and(|from| from.contains('*'))
        });
        if many || word.starts_with("--mirror") || pattern!(r"refs/pull\b/?($|[:?&])").is_match(word) {
            return refuse(
                "this brings in the pull requests of strangers too. Name what you need: a branch, or `refs/pull/<n>/head` of an agent's \
                 pull request",
            );
        }
        Ok(())
    }

    /// Whether `owner/name` is another repository. A variable can be the session's own, and `gh` fills `{owner}` and `{repo}` in
    /// with its own, each in its place only.
    fn is_foreign_name(&self, name: &str) -> bool {
        let (name, mine) = (name.to_lowercase(), self.note.repository.to_lowercase());
        let name = name.strip_suffix(".git").unwrap_or(&name);
        let is = |part: &str, mine: &str, filled: &str| part == mine || part == filled || part.contains('$');
        match (name.split_once('/'), mine.split_once('/')) {
            (Some((owner, repo)), Some((me, ours))) => !is(owner, me, "{owner}") || !is(repo, ours, "{repo}"),
            _ => !name.contains('$'),
        }
    }

    /// Text of another repository, or a page of github.com. `curl` can be written in many ways: this stops a slip, and is no lock.
    fn elsewhere(&self, words: &[String]) -> Result {
        let has = |names: &[&str]| words.iter().any(|word| names.contains(&base(word)));
        let other_host = |host: &str| !host.eq_ignore_ascii_case("github.com") && !host.contains('$');
        // `export GH_REPO=...` in a command of its own holds for each `gh` behind it.
        let sets = words.first().is_some_and(|word| ["export", "declare", "typeset", "readonly"].contains(&word.as_str()))
            || words.iter().all(|word| is_assignment(word));
        if sets
            && words.iter().any(|word| {
                word.strip_prefix("GH_REPO=").is_some_and(|name| self.is_foreign_name(name))
                    || word.strip_prefix("GH_HOST=").is_some_and(other_host)
            })
        {
            return refuse(HOW_TO_STAY);
        }
        if let Some(at) = words.iter().position(|word| base(word) == "gh") {
            let mut given = option(&words[at + 1..], &["-R", "--repo"]);
            given.extend(words.iter().filter_map(|word| word.strip_prefix("GH_REPO=")));
            if words.iter().filter_map(|word| word.strip_prefix("GH_HOST=")).any(other_host) {
                return refuse(HOW_TO_STAY);
            }
            for verb in ["view", "clone"] {
                given.extend(gh(words, &["repo", verb]).and_then(|rest| named(rest).first().copied()));
            }
            let last_two = |name: &str| {
                let parts: Vec<&str> = name.trim_end_matches('/').rsplit('/').take(2).collect();
                parts.into_iter().rev().collect::<Vec<_>>().join("/")
            };
            if given.into_iter().any(|name| self.is_foreign_name(&last_two(name))) {
                return refuse(HOW_TO_STAY);
            }
        }
        if !has(&["curl", "wget", "git", "gh"]) {
            return Ok(());
        }
        let (loads, address) = (
            has(&["curl", "wget"]),
            pattern!(
                r"(?i)(?:^|[/@]|www\.)(?:github\.com|raw\.githubusercontent\.com|codeload\.github\.com)[:/]+([\w.-]+)/([\w.-]+)(/[^\s?#]*)?"
            ),
        );
        for found in words.iter().filter_map(|word| address.captures(word)) {
            let rest = found.get(3).map_or("", |rest| rest.as_str());
            let page = pattern!(r"^/(issues|pulls?|discussions|commits?|compare|search|network|forks|wiki)\b").is_match(rest);
            let download = loads && pattern!(r"^/(releases/download|archive|tar\.gz|zip)/").is_match(rest);
            if self.is_foreign_name(&format!("{}/{}", &found[1], &found[2])) && !download || page && loads {
                return refuse(HOW_TO_STAY);
            }
        }
        Ok(())
    }

    /// What the session's token cannot do on GitHub, refused here with the way to do it.
    fn writes_code(&self, words: &[String], call: Option<&Api>) -> Result {
        let subtree_push = git_verb(words) == "subtree" && words.iter().any(|word| word == "push");
        if ["push", "send-pack"].contains(&git_verb(words)) || subtree_push {
            return refuse(HOW_TO_PUSH);
        }
        let ways: [(&str, &[&str], &str); 5] = [
            ("pr", &["create", "edit", "close", "reopen", "ready"], HOW_TO_OPEN),
            ("pr", &["merge", "review"], HOW_TO_DECIDE),
            ("pr", &["update-branch"], HOW_TO_BRING_IN),
            ("release", &["create", "edit", "delete", "upload"], "a release is the human's"),
            ("repo", &["sync", "edit", "delete", "rename", "archive"], "the repository's settings are the human's"),
        ];
        for (noun, verbs, how) in ways {
            if verbs.iter().any(|verb| gh(words, &[noun, verb]).is_some()) {
                return refuse(how);
            }
        }
        let Some(call) = call.filter(|call| !call.reads()) else { return Ok(()) };
        let tail = call.below().1.unwrap_or(&call.path);
        let how = if pattern!(r"^(pulls/[^/?]+/(merge|merge-async|reviews|comments|requested_reviewers)\b|statuses/)").is_match(tail) {
            HOW_TO_DECIDE
        } else if pattern!(r"^pulls/[^/?]+/update-branch\b").is_match(tail) {
            HOW_TO_BRING_IN
        } else if pattern!(r"^pulls(/[^/?]+)?(\?|$)").is_match(tail) {
            HOW_TO_OPEN
        } else if tail.starts_with("git/refs/") {
            "a branch is deleted with `pulsar drop <branch>`, and changed with `pulsar push`"
        } else if pattern!(r"^(git|contents|merges|merge-upstream|branches|releases|dispatches|actions|stacks)\b").is_match(tail) {
            HOW_TO_PUSH
        } else {
            return Ok(());
        };
        refuse(how)
    }

    // --- gh api ---

    fn api(&mut self, call: &Api) -> Result {
        if pattern!(r"^graphql\b").is_match(&call.path) {
            return refuse("agent sessions use GitHub's REST calls, which the rules can read: `gh api repos/...`, not `gh api graphql`");
        }
        let (name, rest) = call.below();
        if !name.is_empty() && self.is_foreign_name(name) {
            return refuse(HOW_TO_STAY);
        }
        let tail = rest.unwrap_or(&call.path);
        if unquoted(tail).split(['/', '?']).any(|part| part == "..") {
            return refuse("write the path of `gh api` out, without `..`");
        }
        // What reads an issue here can write it when `gh` gets it: an unquoted variable can end a filter with `-f labels[]=x`.
        // The path alone may hold a variable, as in `repos/$repo/issues/5`.
        let beside = self.splits.iter().any(|word| !word.ends_with(&call.path));
        if call.reads() && beside && pattern!(r"^issues/[^/?]+(/labels)?(\?|$)").is_match(tail) {
            return refuse(HOW_TO_WRITE_OUT);
        }
        if call.reads() { self.api_read(call, tail, rest.is_some()) } else { self.api_write(call, tail) }
    }

    fn api_read(&mut self, call: &Api, tail: &str, own: bool) -> Result {
        let plain_tail = unquoted(tail);
        self.strangers_refs(&plain_tail)?;
        for (key, value) in &call.fields {
            self.strangers_refs(&format!("{key}={value}"))?;
            if let Some(file) = value.strip_prefix('@') {
                self.strangers_refs(&format!("{key}={}", self.text(file)?.trim()))?;
            }
        }
        if tail.starts_with("actions/") {
            return refuse(HOW_TO_RUNS);
        }
        if pattern!(
            r"^(commits/[^?]+/(comments|pulls)(/|\?|$)|(deployments|forks|stargazers|subscribers|contributors|notifications)\b|(issues|pulls|events|issues/events)/?(\?|$)|search/)"
        )
        .is_match(&plain_tail)
        {
            return refuse(HOW_TO_LIST);
        }
        if pattern!(r"^((issues|pulls)/([^/?]+/)?comments\b|pulls/[^/?]+/reviews\b|issues/[^/?]+/(events|timeline)\b)")
            .is_match(&plain_tail)
        {
            return refuse(HOW_TO_READ);
        }
        // Whose it is, by the path as GitHub reads it: `%69ssues/5/` is `issues/5`.
        if let Some(found) = pattern!(r"^issues/([^/?]+)(/?(\?|$)|/labels\b)").captures(&plain_tail) {
            self.trusted_issue(&found[1], Doing::Reading)?;
        }
        if let Some(found) = pattern!(r"^pulls/([^/?]+)").captures(&plain_tail) {
            self.readable_pull(&found[1])?;
        }
        let bare = |path: &str| path.split('?').next().unwrap_or("").to_string();
        if !["user", "rate_limit"].contains(&bare(&call.path).as_str()) && (!own || !may_read(&bare(&plain_tail))) {
            let path: String = call.path.chars().take(80).collect();
            return refuse(format!(
                "`gh api` shows an agent session the parts of its own repository that no stranger writes, and `{path}` is not one of them. \
                 {HOW_TO_LIST}"
            ));
        }
        Ok(())
    }

    fn api_write(&mut self, call: &Api, tail: &str) -> Result {
        if pattern!(r"^milestones\b").is_match(tail) {
            return refuse(NO_MILESTONE);
        }
        let sent = if call.input.is_empty() { String::new() } else { self.text(&call.input)? };
        let body: Value = serde_json::from_str(&sent).unwrap_or_default();
        // Each label that the call sends, as GitHub gets it: from a field, from the file of a field, or from the body.
        let mut given = Vec::new();
        for (_, value) in call.fields.iter().filter(|(key, _)| key.starts_with("labels")) {
            let file = value.strip_prefix('@').map(|file| self.text(file)).transpose()?.unwrap_or_default();
            given.push(if file.is_empty() { value.clone() } else { file.trim().to_string() });
        }
        let in_body = body.as_array().or_else(|| body["labels"].as_array()).into_iter().flatten();
        given.extend(in_body.filter_map(|one| one.as_str().or_else(|| one["name"].as_str())).map(str::to_string));
        let labels: Vec<&str> = given.iter().map(String::as_str).collect();
        // `issues`, `issues/5` or `issues/5/labels`: what gives an issue its state.
        let moves = !call.deletes() && pattern!(r"^issues(/[^/?]+(/labels)?)?(\?|$)").is_match(tail);
        let human = self.note.labels_of(&[HUMAN]);
        if moves && human.iter().any(|label| labels.iter().any(|value| value.contains(label)) || sent.contains(&format!("\"{label}\""))) {
            return refuse(HOW_TO_ASK);
        }
        if tail.starts_with("issues/comments/") {
            return refuse("a comment stays as it was written, also one of the owner. Write a new one with `pulsar record <n>`");
        }
        let bare = tail.split('?').next().unwrap_or("");
        if !pattern!(
            r"^(issues(/[^/?]+(/(labels(/.+)?|comments|assignees|sub_issues?(/priority)?|dependencies/blocked_by(/[0-9]+)?|lock))?)?|labels(/.+)?)$"
        )
        .is_match(bare)
        {
            let path: String = call.path.chars().take(80).collect();
            return refuse(format!(
                "a session writes issues, their labels and their comments with `gh api`, and `{path}` is not one of them. Write the path out, \
                 with no variable but the number: `repos/<owner>/<name>/issues/<n>`"
            ));
        }
        for (_, value) in call.fields.iter().filter(|(key, _)| key == "body" || key == "title") {
            match value.strip_prefix('@') {
                Some(file) if !file.is_empty() => no_mention(&self.text(file)?)?,
                _ => no_mention(value)?,
            }
        }
        for key in ["body", "title"] {
            no_mention(body[key].as_str().unwrap_or(""))?;
        }
        let Some(rest) = tail.strip_prefix("issues") else { return Ok(()) };
        let taken = rest.split_once("/labels/").map(|(_, label)| unquoted(label.split('?').next().unwrap_or("")));
        self.by_script(labels.iter().copied().chain(taken.as_deref()))?;
        let Some(number) = pattern!(r"^/([^/?]+)").captures(rest).map(|found| found[1].to_string()) else { return Ok(()) };
        self.trusted_issue(&number, Doing::Writing)?;
        // By the call as it is written: the command can change a file or a variable before `gh` reads it, and a word that the
        // shell splits or replaces can be another option.
        let unwritten = self.unwritten
            || !call.input.is_empty()
            || call.fields.iter().any(|(key, value)| key.starts_with("labels") && value.starts_with('@'));
        if self.note.can == Role::Research && (rest.contains("/comments") || unwritten || call.fields.iter().any(|(key, _)| key == "state"))
        {
            return refuse(HOW_TO_NOTE);
        }
        if !moves {
            return Ok(());
        }
        if unwritten {
            return refuse(HOW_TO_WRITE_OUT);
        }
        let queue = self.note.labels_of(&QUEUE);
        let says = |wanted: &std::collections::BTreeSet<&str>| {
            let mut values = call.fields.iter().map(|(_, value)| value.as_str()).chain(labels.iter().copied());
            values.any(|value| wanted.iter().any(|label| value.contains(label)))
        };
        let (queues, readies) = (says(&queue), says(&self.note.labels_of(&["ready-for-agent"])));
        let (takes, reviews) = (says(&self.note.labels_of(&TAKE)), says(&self.note.labels_of(&["in-review"])));
        if queues {
            self.trusted_issue(&number, Doing::Queueing)?;
            if readies {
                self.ready(&number)?;
            }
        }
        if takes {
            self.task(&number)?;
            if reviews {
                self.ready_for_review(&number)?;
            }
        }
        Ok(())
    }

    // --- gh by its verbs ---

    fn gh_verbs(&mut self, words: &[String]) -> Result {
        for call in [["issue", "comment"], ["pr", "comment"], ["issue", "create"], ["issue", "edit"]] {
            let Some(rest) = gh(words, &call) else { continue };
            for file in option(rest, &["-F", "--body-file"]) {
                no_mention(&self.text(file)?)?;
            }
            for text in option(rest, &["-b", "--body", "-t", "--title"]) {
                no_mention(text)?;
            }
        }
        let has = |names: &[&str]| gh(words, names).is_some();
        if [&["issue", "list"][..], &["issue", "status"], &["search"], &["status"], &["pr", "list"], &["pr", "status"]].into_iter().any(has)
        {
            return refuse(HOW_TO_LIST);
        }
        if ["list", "view", "watch", "download"].iter().any(|verb| has(&["run", verb])) || has(&["workflow", "view"]) {
            return refuse(HOW_TO_RUNS);
        }
        if has(&["alias"]) || has(&["extension"]) {
            return refuse("a session uses `gh` as it is: an alias or an extension is a command that no rule can read");
        }
        for verb in ["view", "diff", "checks"] {
            for name in gh(words, &["pr", verb]).filter(|rest| !wants_help(rest)).map(named_or_none).unwrap_or_default() {
                let number = pattern!(r"^(?:https://.*/pull/|#)?([0-9]+)(?:/.*)?$").captures(name).map(|found| found[1].to_string());
                self.readable_pull(number.as_deref().unwrap_or(name))?;
            }
        }
        for noun in ["issue", "pr"] {
            let Some(view) = gh(words, &[noun, "view"]) else { continue };
            let fields = option(view, &["--json"]);
            if view.iter().any(|word| ["--comments", "-c"].contains(&word.split('=').next().unwrap_or_default()))
                || fields.iter().any(|fields| pattern!(r"\b(comments|reviews|latestReviews)\b").is_match(fields))
            {
                return refuse(HOW_TO_READ);
            }
            if noun == "issue" && !wants_help(view) {
                for name in named_or_none(view) {
                    self.trusted_issue(base(name.trim_end_matches('/')), Doing::Reading)?;
                }
            }
        }
        if self.note.can == Role::Research && ["comment", "close", "reopen"].iter().any(|verb| has(&["issue", verb])) {
            return refuse(HOW_TO_NOTE);
        }
        for verb in ["comment", "close", "reopen", "edit"] {
            let Some(rest) = gh(words, &["issue", verb]).filter(|rest| !wants_help(rest)) else { continue };
            let clear = rest.iter().find(|word| pattern!(r"^(#?[0-9]+|https://\S+/issues/[0-9]+)$").is_match(word));
            let number = clear.map_or_else(|| first_number(rest), |word| first_number(std::slice::from_ref(word)));
            self.trusted_issue(number, Doing::Writing)?;
        }
        self.gh_labels(gh(words, &["issue", "edit"]), gh(words, &["issue", "create"]))?;
        if let Some(rest) = gh(words, &["pr", "checkout"]) {
            self.pull(first_number(rest))?;
        }
        self.gh_known(words)
    }

    /// The labels that `gh issue edit` and `gh issue create` give.
    fn gh_labels(&mut self, edit: Option<&[String]>, create: Option<&[String]>) -> Result {
        let names = |rest: Option<&[String]>, options: &[&str]| -> Vec<String> {
            let values = rest.map(|rest| option(rest, options)).unwrap_or_default();
            values.into_iter().flat_map(|value| value.split(',')).map(|name| name.trim().to_string()).collect()
        };
        let mut given = names(edit, &["--add-label", "--label", "-l"]);
        given.extend(names(create, &["--add-label", "--label", "-l"]));
        let gone = names(edit, &["--remove-label"]);
        self.by_script(given.iter().chain(&gone).map(String::as_str))?;
        if self.note.labels_of(&[HUMAN]).iter().any(|label| given.iter().any(|name| name == label)) {
            return refuse(HOW_TO_ASK);
        }
        let Some(edit) = edit else { return Ok(()) };
        if self.unwritten {
            return refuse(HOW_TO_WRITE_OUT);
        }
        let added = names(Some(edit), &["--add-label"]);
        let adds = |states: &[&str]| self.note.labels_of(states).iter().any(|label| added.iter().any(|name| name == label));
        let (queues, readies, takes, reviews) = (adds(&QUEUE), adds(&["ready-for-agent"]), adds(&TAKE), adds(&["in-review"]));
        let mut numbers: Vec<&str> = edit.iter().map(|word| word.trim_start_matches('#')).filter(|word| is_number(word)).collect();
        if numbers.is_empty() {
            numbers.push(first_number(edit));
        }
        for number in numbers {
            if queues {
                self.trusted_issue(number, Doing::Queueing)?;
            }
            if readies {
                self.ready(number)?;
            }
            if takes {
                self.task(number)?;
            }
            if reviews {
                self.ready_for_review(number)?;
            }
        }
        Ok(())
    }

    /// Only what a rule here reads: a new verb, an alias or an extension of `gh` would pass every rule by its name.
    fn gh_known(&self, words: &[String]) -> Result {
        for at in (0..words.len()).filter(|at| base(&words[*at]) == "gh" && runs(words, *at)) {
            let mut places = noun_and_verb(words, at).into_iter().map(|at| words[at].as_str());
            let (noun, verb) = (places.next().unwrap_or(""), places.next().unwrap_or(""));
            if !noun.is_empty() && !words.iter().any(|word| word == "--help" || word == "-h") && !is_known(noun, verb) {
                let call: String = format!("{noun} {verb}").trim().chars().take(60).collect();
                return refuse(format!(
                    "a session uses the parts of `gh` that a rule can read, and `gh {call}` is not one of them. Read with `pulsar issue <n>`, \
                     `pulsar issues`, `pulsar pulls`, `pulsar runs` or `gh api`"
                ));
            }
        }
        Ok(())
    }

    // --- the state of an issue ---

    /// With azimuth one script moves an issue: a label by hand leaves the issue in two states.
    fn by_script<'b>(&self, mut labels: impl Iterator<Item = &'b str>) -> Result {
        let states = self.note.labels_of(&WORK_STATES);
        if self.note.azimuth && labels.any(|label| states.contains(label)) {
            return refuse(
                "move an issue with `python3 .skills/azimuth/tools/set_state.py <n> <state>`: it takes the old state's label away too",
            );
        }
        Ok(())
    }

    /// What the planner queues can be taken by a session that knows nothing else of it.
    fn ready(&mut self, number: &str) -> Result {
        if self.note.can != Role::Plan {
            return Ok(());
        }
        let number = number.trim_matches(['\'', '"', '#']);
        let found = self.get(&format!("/issues/{number}"))?;
        let own = self.policy()?.standing(&crate::trust::Account::of(&found["user"])) == Some(crate::trust::Standing::Agents);
        let body = found["body"].as_str().unwrap_or("");
        let mut lacks = Vec::new();
        if own && !pattern!(r"(?im)^\W*Context\b").is_match(body) {
            lacks.push("the section \"Context\"");
        }
        if !pattern!(r"(?im)^\W*Acceptance checks\b").is_match(body) {
            lacks.push("the section \"Acceptance checks\"");
        }
        if own && found["milestone"].is_null() {
            lacks.push("a milestone");
        }
        if lacks.is_empty() {
            return Ok(());
        }
        refuse(format!(
            "#{number} lacks {}: whoever takes it knows only what it says. Write that into the issue, then move it",
            lacks.join(" and ")
        ))
    }

    /// Azimuth's scripts that move an issue: `set_state.py <n> <state>`, `edit_ticket.py <n> --state <state>`.
    fn states(&mut self, words: &[String]) -> Result {
        const VALUES: [&str; 8] = ["--comment", "--verified", "--tier", "--issue", "--where", "--repro", "--cause", "--blocked-by"];
        let Some(at) = script_at(words) else { return Ok(()) };
        let rest = &words[at + 1..];
        if rest.iter().any(|word| word == "--unblock") {
            return refuse(HOW_TO_UNBLOCK);
        }
        let state_in = |word: &str| -> Option<&'static str> {
            let state = word.strip_prefix("--state=").unwrap_or(word);
            WORK_STATES.into_iter().find(|one| *one == state)
        };
        let (mut given, mut states, mut left) = (Vec::new(), Vec::new(), rest.iter());
        while let Some(word) = left.next() {
            match state_in(word) {
                Some(state) => states.push(state),
                None if VALUES.contains(&word.as_str()) => drop(left.next()),
                None if word.starts_with('-') => {}
                None => given.push(word.as_str()),
            }
        }
        if states.contains(&HUMAN) {
            return refuse(HOW_TO_ASK);
        }
        let number = given.first().copied().unwrap_or("");
        // An idea has a name, and no number.
        if base(&words[at]) == "edit_ticket.py" && !number.is_empty() && !pattern!(r"^[A-Za-z][\w-]*$").is_match(number) {
            self.trusted_issue(number, Doing::Editing)?;
        }
        if states.iter().any(|state| QUEUE.contains(state)) {
            self.trusted_issue(number, Doing::Queueing)?;
        }
        if states.contains(&"ready-for-agent") {
            self.ready(number)?;
        }
        if states.iter().any(|state| TAKE.contains(state)) {
            self.task(number)?;
        }
        if states.contains(&"in-review") {
            self.ready_for_review(number)?;
        }
        Ok(())
    }
}

/// A text that calls a person by their name on GitHub is not sent.
fn no_mention(text: &str) -> Result {
    writing::mention(text).map_or(Ok(()), refuse)
}
