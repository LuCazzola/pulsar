//! What GitHub holds: the locks on the branches, what a workflow may do, the locks of tasks, the labels.
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::LazyLock;

use base::repository::{COLLECT, Clone, collection};
use base::text::{pattern, plain_line, quoted};
use base::{Fault, Result, Table, consent, github as asked, routines, tables};
use desk::{Hands, locks};
use github::api::Api;
use github::app::{About, App};
use github::milestones::BUCKET;
use github::reviews::REVIEW;
use regex::Regex;
use serde_json::{Value, json};

use super::project::AZIMUTH;
use super::{Act, Found, Install, Repair, Report, not_known};
use crate::gates::hosted::{bucket, missing_labels};
use crate::protection::{EVENT, OWNERS};

const WORKFLOWS: &str = ".github/workflows/";

/// `sessions_held`: GitHub showed that no token of a session writes code.
pub fn look(install: &Install, clone: &Clone, config: &Table, sessions_held: bool, report: &mut Report) {
    let hub = Hub { clone, full_name: &install.full_name, sessions_held };
    let main = &clone.default;
    let protection = hub.protection(main);
    hub.lock(main, &protection, report);
    hub.workflows(config, protection.as_ref().is_ok_and(Option::is_some), report);
    trial(install, report);
    match &protection {
        Ok(Some(protection)) => hub.default_branch(main, protection, report),
        Ok(None) => {}
        Err(fault) => report.wrong(format!("{main} requires the status {REVIEW}"), not_known(fault)),
    }

    let app = App::of(install.computer, install.repo).and_then(|app| app.about(&Api::here()));
    knows_the_app(config, &app, report);
    let all = routines::of(install.computer, install.repo);
    let mut targets: BTreeSet<&str> = all.iter().map(|routine| routine.text("target")).filter(|target| collection(target)).collect();
    if targets.is_empty() {
        targets.insert(COLLECT);
    }
    for target in targets {
        hub.target(target, &app, report);
    }
    owners_pulls(clone, config, report);
    plan(clone, report);

    let readable = "the settings that this computer accepted can be read";
    match consent::accepted_config(install.computer, clone) {
        Err(fault) => report.wrong(readable, fault.to_string()),
        Ok(accepted) => {
            report.good(readable, "");
            for name in tables::get::<Vec<String>>(tables::table(&accepted, "merge"), "owner_branches") {
                let there = clone.has(&format!("refs/remotes/origin/{name}"));
                let repair = "make it on GitHub, or take it out of `[merge] owner_branches`";
                report.check(format!("owner branch {} exists", plain_line(&name)), there, repair);
            }
        }
    }
}

/// One lock, taken and freed for real.
fn trial(install: &Install, report: &mut Report) {
    let hands = || Hands::open(install.computer, install.repo, install.url);
    let found = match locks::trial(install.computer, install.repo, hands) {
        Ok(true) => Found::Good("GitHub keeps a lock for each task".into()),
        Ok(false) => Found::Wrong(Repair::Person("GitHub takes no locks here, so let one computer alone work on this repository".into())),
        Err(why) => Found::Wrong(Repair::Person(format!("a lock could not be taken: {}", not_known(&Fault::new(why.to_string()))))),
    };
    report.say("two computers never take one task", found);
}

fn knows_the_app(config: &Table, app: &Result<About>, report: &mut Report) {
    let knows = "the owner's workflow knows the agents' app";
    let named = tables::text(tables::table(config, "identity"), "github_app");
    match app {
        Err(fault) => report.wrong(knows, not_known(fault)),
        Ok(app) if app.slug == named => report.good(knows, format!("`[identity] github_app = \"{named}\"`")),
        Ok(app) => report.wrong(
            knows,
            format!(
                "the default branch on GitHub has no `[identity] github_app = \"{}\"` in .skills/pulsar/config.toml yet. `/pulsar:init` \
                 writes it in a pull request, and this line passes once that merges. Until then the workflow passes a pull request of the \
                 agents on a branch outside agents/pulsar/",
                plain_line(&app.slug)
            ),
        ),
    }
}

fn owners_pulls(clone: &Clone, config: &Table, report: &mut Report) {
    if tables::text(tables::table(config, "review"), "scope") == "all" {
        return report.note("the reviewer decides every pull request, the owner's too", "`[review] scope = \"all\"`");
    }
    report.check(
        "the owner's pull requests merge without the reviewer",
        clone.has(&format!("{}:{OWNERS}", clone.main())),
        format!(
            "{OWNERS} is not on the default branch, so the owner's pull requests wait for a status nobody posts: `/pulsar:init` installs \
             it, or set `[review] scope = \"all\"`"
        ),
    );
}

/// The repository on GitHub.
struct Hub<'a> {
    clone: &'a Clone,
    full_name: &'a str,
    sessions_held: bool,
}

/// None for a branch without one. A fault when GitHub did not say.
type Protection = Result<Option<Value>>;

impl Hub<'_> {
    fn ask(&self, path: &str) -> Result<Value> {
        asked::ask(&self.clone.folder, format!("repos/{{owner}}/{{repo}}/{path}").trim_end_matches('/'))
    }

    fn protection(&self, branch: &str) -> Protection {
        said_of_protection(self.ask(&format!("branches/{}/protection", asked::in_address(branch))))
    }

    /// Whose lock keeps a session from changing a branch.
    fn lock(&self, branch: &str, protection: &Protection, report: &mut Report) {
        let item = format!("a lock on {branch}");
        let github = matches!(protection, Ok(Some(_))).then_some("GitHub's branch protection");
        let ours = self.sessions_held.then_some("pulsar's: no session token writes code");
        let locks: Vec<&str> = github.into_iter().chain(ours).collect();
        match protection {
            _ if !locks.is_empty() => report.good(item, locks.join(" and ")),
            Err(fault) => report.wrong(item, not_known(fault)),
            Ok(_) => report.wrong(
                item,
                "none. GitHub does not protect it, and nothing shows that a session's token cannot write code: `pulsar app` checks the app",
            ),
        }
    }

    /// A workflow runs with a login of its own. The agents' work starts workflows, so that login may not write by default.
    fn workflows(&self, config: &Table, protected: bool, report: &mut Report) {
        let item = "a workflow gets no login that writes by itself";
        match self.ask("actions/permissions/workflow").unwrap_or_default()["default_workflow_permissions"].as_str() {
            Some("read") => report.good(item, ""),
            None => report.note(item, "GitHub did not say what a workflow may do"),
            Some(_) => {
                let open = if protected { String::new() } else { format!(", and nothing protects {}", self.clone.default) };
                let text = format!(
                    "GitHub gives each workflow a login that writes code, statuses and releases{open}. A protected branch does not stop a \
                     status that such a login posts. Run: gh api -X PUT repos/{}/actions/permissions/workflow -f \
                     default_workflow_permissions=read",
                    self.full_name
                );
                report.wrong(item, text);
            }
        }
        let scope = tables::text(tables::table(config, "review"), "scope");
        if (scope.is_empty() || scope == "agents") && self.clone.has(&format!("{}:{OWNERS}", self.clone.main())) {
            let item = "GitHub starts the workflow that passes your own pull requests";
            match owners_workflow_starts(|path| self.ask(path)) {
                Ok(true) => report.good(item, ""),
                Ok(false) => report.wrong(
                    item,
                    format!(
                        "no policy of this public repository allows `{EVENT}` for it. When a pull request of yours gets no status {REVIEW}: \
                         `pulsar setup`"
                    ),
                ),
                Err(fault) => report.note(item, not_known(&fault)),
            }
        }
        // Said only when there is one. It stops nothing: the person decides what the secret is for.
        match self.workflows_where(|text| starts_on_agents(text, &self.clone.default) && uses_a_secret(text)) {
            Ok(found) if found.is_empty() => {}
            found => report.note(
                "workflows on the agents' branches that use a secret",
                match found {
                    Err(fault) => fault.to_string(),
                    Ok(named) => format!(
                        "{}. The agents' code runs there and can read the secret. Start it on your own branches only, or take the \
                         secret out",
                        named.join(", ")
                    ),
                },
            ),
        }
        let item = "workflows that ask for a login that writes";
        match self.writing_workflows() {
            Err(fault) => report.wrong(item, fault.to_string()),
            Ok(asking) if asking.is_empty() => report.note(item, "none but pulsar's own"),
            Ok(asking) => report.note(
                item,
                format!(
                    "{}. When one runs on the agents' branches, it runs their code with that login: start it on your own branches only",
                    asking.join(", ")
                ),
            ),
        }
    }

    /// The workflows of the default branch that ask for a login that writes code or statuses, but pulsar's own.
    fn writing_workflows(&self) -> Result<Vec<String>> {
        self.workflows_where(asks_to_write)
    }

    /// The workflows of the default branch that `wanted` picks by their text, but pulsar's own.
    fn workflows_where(&self, wanted: impl Fn(&str) -> bool) -> Result<Vec<String>> {
        let main = self.clone.main();
        let listed = self.clone.listed(&main)?;
        let mut asking = Vec::new();
        for (_, path) in listed.iter().filter(|(_, path)| path.starts_with(WORKFLOWS) && path != OWNERS) {
            let text = self.clone.show(&main, path).ok_or_else(|| Fault::new(format!("{} could not be read", plain_line(path))))?;
            if wanted(&String::from_utf8_lossy(&text)) {
                asking.push(plain_line(&path[WORKFLOWS.len()..]));
            }
        }
        Ok(asking)
    }

    fn default_branch(&self, main: &str, protection: &Value, report: &mut Report) {
        let reviewed = needs_review(protection);
        let set = "`pulsar setup` offers the protection that asks for it";
        report.check(format!("{main} requires the status {REVIEW}"), reviewed, set);
        if reviewed {
            // The owner's workflow, `pulsar approve` and the reviewer post it here: three sources.
            let found = match review_source(protection) {
                None => Found::Good(String::new()),
                Some(source) => Found::Wrong(Repair::Person(format!(
                    "it takes it from app {source} only, so GitHub refuses the merge when the owner's workflow, `pulsar approve` or the \
                     reviewer posted it. Run: {}",
                    self.source_fix(main, protection, ANY_SOURCE)
                ))),
            };
            report.say(format!("{main} takes {REVIEW} from any source"), found);
        }
        let asks = &protection["required_pull_request_reviews"];
        let pulls = !asks.is_null() || tables::says(protection.get("required_status_checks"));
        report.check(format!("{main} takes changes through pull requests"), pulls, set);
        let binds = protection["enforce_admins"]["enabled"] == true;
        report.check(format!("protection of {main} binds administrators too"), binds, set);

        let item = format!("no single person changes {main}");
        let pushers = match self.ask("collaborators?per_page=100") {
            Ok(Value::Array(all)) => who_push(&all),
            // GitHub shows the list only to who can push.
            Ok(_) => return report.note(item, "GitHub did not say who can push"),
            Err(fault) => return report.note(item, not_known(&fault)),
        };
        if pushers > 1 {
            let lacks = if asks["required_approving_review_count"].as_u64().unwrap_or(0) == 0 {
                format!(
                    "{pushers} people can push, and GitHub asks for no approval: each of them alone can change what runs on your computer"
                )
            } else if asks["dismiss_stale_reviews"] != true {
                "an approval stays when a new commit comes after it".into()
            } else if asks["require_last_push_approval"] != true {
                "who pushes the last commit can approve it too".into()
            } else {
                String::new()
            };
            report.check(item, lacks.is_empty(), format!("{lacks}. {set}"));
        }
    }

    /// The collection branch takes the agents' work only through a reviewed pull request. Administrators stay free of it, because
    /// the runner brings the default branch in with the owner's login at each sync.
    fn target(&self, target: &str, app: &Result<About>, report: &mut Report) {
        let protection = self.protection(target);
        self.lock(target, &protection, report);
        let item = format!("{target} takes the agents' work only through a reviewed pull request");
        let protection = match protection {
            Err(fault) => return report.wrong(item, not_known(&fault)),
            // No session changes it, and the runner merges only what the reviewer approved.
            Ok(None) if self.sessions_held => return,
            Ok(protection) => protection.unwrap_or_default(),
        };
        let reviewed = needs_review(&protection);
        let repair = format!(
            "protect it: a pull request and the status {REVIEW} required, administrators not bound (`/pulsar:init` applies it after your yes)"
        );
        report.check(item, reviewed && !protection["required_pull_request_reviews"].is_null(), repair);
        if !reviewed {
            return;
        }
        let item = format!("{target} takes {REVIEW} from the agents' app");
        let app = match app {
            Ok(app) => app.id,
            Err(fault) => return report.wrong(item, format!("the app's id could not be read: {}", not_known(fault))),
        };
        let fix = || self.source_fix(target, &protection, app);
        match review_source(&protection) {
            None => report.note(item, format!("it takes it from any source: merges work. To take it from app {app} alone, run: {}", fix())),
            Some(source) if source == app => report.good(item, format!("app {app}")),
            Some(source) => report.wrong(
                item,
                format!(
                    "it takes it from app {source}, and the agents' app is {app}: GitHub refuses every merge (HTTP 405). Run: {}",
                    fix()
                ),
            ),
        }
    }

    /// The command that makes a branch take the review from `source`, its other required checks as they are.
    fn source_fix(&self, branch: &str, protection: &Value, source: impl Into<Value>) -> String {
        let now = &protection["required_status_checks"];
        let others = now["checks"].as_array().into_iter().flatten().filter(|check| check["context"] != REVIEW);
        let mut checks: Vec<Value> = others
            .map(|check| json!({"context": check["context"], "app_id": source_of(check).map_or(json!(ANY_SOURCE), Value::from)}))
            .collect();
        checks.push(json!({"context": REVIEW, "app_id": source.into()}));
        let body = json!({"strict": now["strict"] == true, "checks": checks}).to_string();
        format!(
            "echo {} | gh api -X PATCH repos/{}/branches/{branch}/protection/required_status_checks --input -",
            quoted(&body),
            self.full_name
        )
    }
}

/// The labels of the states of a task, and the milestone for what no other one holds.
pub fn plan(clone: &Clone, report: &mut Report) {
    // Azimuth makes those of the states itself, with the names that the repository gave them.
    let azimuth = clone.has(&format!("{}:{AZIMUTH}", clone.main()));
    report.mended("labels", || match asked::all(&clone.folder, "repos/{owner}/{repo}/labels") {
        Err(fault) => Found::Wrong(Repair::Person(not_known(&fault))),
        Ok(there) => {
            let mut missing = missing_labels(&there, azimuth);
            missing.sort_unstable();
            if missing.is_empty() {
                Found::Good(String::new())
            } else {
                let words = format!("missing: {}. `pulsar setup` makes them", missing.join(", "));
                Found::Wrong(Repair::Pulsar(Act::Labels, words))
            }
        }
    });
    report.mended(format!("the milestone {BUCKET}"), || match asked::all(&clone.folder, "repos/{owner}/{repo}/milestones?state=open") {
        Err(fault) => Found::Wrong(Repair::Person(not_known(&fault))),
        Ok(all) => match bucket(all) {
            Some(_) => Found::Good(String::new()),
            None => Found::Wrong(Repair::Pulsar(Act::Milestone, "missing: `pulsar setup` makes it".into())),
        },
    });
}

/// How GitHub takes "any source" for a required check. It answers with this one, or with null.
const ANY_SOURCE: i64 = -1;

fn said_of_protection(said: Result<Value>) -> Protection {
    match said {
        Ok(found) if found.is_object() => Ok(Some(found)),
        Ok(_) => Err(Fault::new("GitHub's answer about the protection has another form")),
        // Without protection, and on a free plan, which has none for a private repository.
        Err(fault) if ["(HTTP 404)", "Upgrade to GitHub"].iter().any(|sign| fault.to_string().contains(sign)) => Ok(None),
        Err(fault) => Err(fault),
    }
}

/// Whether a protected branch takes no merge without the review.
fn needs_review(protection: &Value) -> bool {
    let checks = &protection["required_status_checks"];
    let list = |key: &str| checks[key].as_array().into_iter().flatten();
    list("contexts").any(|context| context == REVIEW) || list("checks").any(|check| check["context"] == REVIEW)
}

/// The app whose status a branch takes for the review, None for any source. GitHub's old `contexts` picks the app that posted the
/// status last, so it can be wrong.
fn review_source(protection: &Value) -> Option<u64> {
    let checks = protection["required_status_checks"]["checks"].as_array()?;
    source_of(checks.iter().find(|check| check["context"] == REVIEW)?)
}

fn source_of(check: &Value) -> Option<u64> {
    check["app_id"].as_u64() // -1 is any source too
}

/// How many people of this list can push.
fn who_push(all: &[Value]) -> usize {
    all.iter().filter(|one| one["permissions"]["push"] == true && one["type"] != "Bot").count()
}

/// A workflow without its comments. As in YAML, a `#` begins one only at the start of a line or after a space.
fn without_remarks(text: &str) -> Cow<'_, str> {
    static REMARK: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)(^|[ \t])#.*$"));
    REMARK.replace_all(text, "${1}")
}

/// Whether a workflow asks for a login that writes code, statuses or pull requests.
fn asks_to_write(text: &str) -> bool {
    static WRITES: LazyLock<Regex> =
        LazyLock::new(|| pattern(r#"\b(contents|statuses|pull-requests)["']?\s*:\s*["']?write\b|\bpermissions\s*:\s*["']?write-all\b"#));
    WRITES.is_match(&without_remarks(text))
}

/// Whether a workflow uses a secret other than the token that GitHub gives each run.
fn uses_a_secret(text: &str) -> bool {
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"(?i)\bsecrets\s*(?:\.\s*([a-z_][a-z0-9_-]*)|\[\s*'([^']*)'|\[)|\bsecrets\s*:\s*inherit\b|\btojson\s*\(\s*secrets\s*\)")
    });
    // A `run: |` block knows no comment, and GitHub puts a secret there also behind a `#`. So only a whole line is one.
    let text: Vec<&str> = text.lines().filter(|line| !line.trim_start().starts_with('#')).collect();
    SECRET.captures_iter(&text.join("\n")).any(|found| {
        let name = found.get(1).or_else(|| found.get(2));
        !name.is_some_and(|name| name.as_str().eq_ignore_ascii_case("GITHUB_TOKEN"))
    })
}

/// Whether GitHub can start this workflow for a branch of the agents or their pull request. It reads the `on:` block by
/// its indents, and in doubt says yes: only a list of branches that names none of theirs, or of tags alone, says no.
/// A list that does not close on its line is not read, so it is a doubt.
/// For a pull request and a merge queue that list names where the code goes, and the collection pull request takes the
/// agents' code into `default`.
fn starts_on_agents(text: &str, default: &str) -> bool {
    static ON: LazyLock<Regex> = LazyLock::new(|| pattern(r#"^["']?on["']?\s*:(.*)$"#));
    static WORD: LazyLock<Regex> = LazyLock::new(|| pattern("[A-Za-z_]+"));
    // GitHub runs both reviews of a pull request and a merge queue on the merged code, as it does `pull_request`.
    const OF_A_BRANCH: [&str; 9] = [
        "push",
        "pull_request",
        "pull_request_target",
        "pull_request_review",
        "pull_request_review_comment",
        "merge_group",
        "create",
        "delete",
        "workflow_run",
    ];
    let text = without_remarks(text);
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let Some(first) = lines.by_ref().find_map(|line| ON.captures(line)) else { return false };
    let inline = first.get(1).map_or("", |found| found.as_str());
    if !inline.trim().is_empty() {
        if goes_on(inline) {
            return true;
        }
        return WORD.find_iter(inline).any(|word| OF_A_BRANCH.contains(&word.as_str()));
    }
    // Each trigger with the lines under it.
    let mut triggers: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut depth = None;
    for line in lines.take_while(|line| line.starts_with([' ', '-'])) {
        let indent = line.len() - line.trim_start().len();
        if indent <= *depth.get_or_insert(indent) {
            if goes_on(line.trim_start()) {
                return true;
            }
            triggers.push((WORD.find(line).map_or("", |found| found.as_str()), Vec::new()));
        } else if let Some((_, under)) = triggers.last_mut() {
            under.push(line);
        }
    }
    triggers.iter().any(|(trigger, under)| {
        let into = (trigger.starts_with("pull_request") || *trigger == "merge_group").then_some(default);
        OF_A_BRANCH.contains(trigger) && reaches_agents(under, into)
    })
}

/// Whether a list or a map begins here and does not close on this line.
fn goes_on(value: &str) -> bool {
    let value = value.trim();
    let open = |value: &str| value.starts_with('[') && !value.ends_with(']') || value.starts_with('{') && !value.ends_with('}');
    open(value) || value.split_once(':').is_some_and(|(_, after)| open(after.trim_start()))
}

/// Whether the filters of one trigger let a branch of the agents through, or the branch `into` which their code goes.
fn reaches_agents(under: &[&str], into: Option<&str>) -> bool {
    static FILTER: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(branches-ignore|branches|tags)\s*:(.*)$"));
    static NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r#"[^\s,\[\]"']+"#));
    let (mut branches, mut tags, mut listing) = (None::<Vec<&str>>, false, false);
    for line in under {
        if let Some(found) = FILTER.captures(line) {
            let part = |at| found.get(at).map_or("", |one: regex::Match| one.as_str());
            let (key, rest) = (part(1), part(2));
            if key == "branches-ignore" {
                return true;
            }
            tags |= key == "tags";
            listing = key == "branches";
            if listing && goes_on(rest) {
                return true;
            }
            if listing {
                branches.get_or_insert_default().extend(NAME.find_iter(rest).map(|one| one.as_str()));
            }
        } else if let Some(item) = line.trim_start().strip_prefix('-').filter(|_| listing) {
            branches.get_or_insert_default().extend(NAME.find_iter(item).map(|one| one.as_str()));
        } else {
            listing = false;
        }
    }
    match branches {
        // No name was read, such as from a list on the next line.
        Some(names) if names.is_empty() => true,
        Some(names) => names.iter().any(|name| may_name(name, "agents/") || into.is_some_and(|into| may_name(name, into))),
        None => !tags,
    }
}

/// Whether a name of a branch filter can stand for `branch`, or for a branch that begins with it where it ends in `/`.
/// A pattern counts by what stands before its first special sign.
fn may_name(name: &str, branch: &str) -> bool {
    match name.split_once(['*', '?', '[', '+']) {
        Some((lead, _)) => branch.starts_with(lead) || lead.starts_with(branch),
        None => name == branch || (branch.ends_with('/') && name.starts_with(branch)),
    }
}

/// Whether GitHub starts the workflow that passes the owner's pull requests. By default a public repository starts none on
/// [`EVENT`], until a policy of its own allows it. `ask` reads a path of the repository.
fn owners_workflow_starts(ask: impl Fn(&str) -> Result<Value>) -> Result<bool> {
    let strange = |what: &str| Fault::new(format!("GitHub did not say {what}"));
    if ask("")?["private"].as_bool().ok_or_else(|| strange("whether the repository is private"))? {
        return Ok(true);
    }
    let found = ask("actions/policies?per_page=100&has_parents=true")?;
    for one in found["policies"].as_array().ok_or_else(|| strange("which policies there are"))? {
        let whole = if one.get("rules").is_some() {
            one.clone()
        } else {
            let id = one["id"].as_u64().ok_or_else(|| strange("the number of a policy"))?;
            ask(&format!("actions/policies/{id}"))?
        };
        // Seen on GitHub, not in its docs: one that names another workflow ends the default for all of them.
        let mut rules = whole["rules"].as_array().into_iter().flatten();
        let allows = |rule: &Value| rule["parameters"]["allowed_events"].as_array().is_some_and(|all| all.iter().any(|one| one == EVENT));
        if whole["enforcement"] == "active" && rules.any(allows) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use base::fail;

    use super::*;

    #[test]
    fn only_a_clear_answer_says_that_nothing_protects_a_branch() {
        let of = |text: &str| said_of_protection(fail(text));
        for none in ["gh: Branch not protected (HTTP 404)", "gh: Upgrade to GitHub Pro or make this repository public (HTTP 403)"] {
            assert_eq!(of(none), Ok(None), "{none}");
        }
        for silent in ["gh: Bad gateway (HTTP 502)", "gh: Resource not accessible (HTTP 403)", "error connecting to github.com"] {
            assert!(of(silent).is_err(), "{silent}");
        }
        assert!(said_of_protection(Ok(Value::Null)).is_err());
        assert!(said_of_protection(Ok(json!({}))).is_ok_and(|found| found.is_some()));
    }

    #[test]
    fn a_workflow_that_the_agents_start_and_that_uses_a_secret_is_told_apart() {
        for on in [
            "on: push",
            "on: [workflow_dispatch, pull_request]",
            "on:\n  push:\n",
            "on:\n  pull_request:\n    paths: [src/**]\n",
            "'on':\n  push:\n    branches: [main, 'agents/pulsar/*']\n",
            "on:\n  push:\n    branches:\n      - main\n      - '**'\n",
            "on:\n  push:\n    branches-ignore: [gh-pages]\n",
            "on:\n  push:\n    branches: ['ag*/**']\n",
            // The collection pull request carries the agents' code into the default branch.
            "on:\n  pull_request:\n    branches: [main]\n",
            "on:\n  pull_request_target:\n    branches:\n      - 'ma*'\n",
            // A review of a pull request and a merge queue run the agents' code too.
            "on: pull_request_review",
            "on: [issue_comment, pull_request_review_comment]",
            "on:\n  issue_comment:\n  pull_request_review:\n    types: [submitted]\n",
            "on: merge_group",
            "on:\n  merge_group:\n    branches: [main]\n",
            "on: {push:\n  null}",
            "on:\n  push: {\n    branches: [main]}\n",
            // A list over several lines is not read, so it counts.
            "on: [\n  push,\n  pull_request\n]",
            "on:\n  [workflow_dispatch,\n   push]",
            "on:\n  push:\n    branches: [\n      main,\n      'agents/**'\n    ]\n",
            "on:\n  push:\n    branches: ['v[0-9]',\n      'agents/**']\n",
            "on:\n  push:\n    branches:\n      [main, 'agents/**']\n",
        ] {
            assert!(starts_on_agents(&format!("{on}\njobs: {{}}\n"), "main"), "{on}");
        }
        for on in [
            "on: workflow_dispatch",
            // A long list that names no trigger and no branch.
            "on:\n  workflow_dispatch:\n    inputs:\n      to:\n        options: [\n          a, b]\n",
            "on:\n  schedule:\n    - cron: '0 3 * * *'\n",
            "on:\n  push:\n    tags: ['v*']\n",
            "on:\n  push:\n    branches: [main]\n  pull_request:\n    branches:\n      - 'release/*'\n",
        ] {
            assert!(!starts_on_agents(&format!("{on}\njobs: {{}}\n"), "main"), "{on}");
        }
        for used in [
            "${{ secrets.DEPLOY }}",
            "${{ secrets['NPM'] }}",
            "secrets: inherit",
            "${{ secrets[matrix.name] }}",
            "${{ toJSON(secrets) }}",
            // In YAML a comment needs a space before its `#`.
            "run: notify --to channel=#dev ${{ secrets.HOOK }}",
            // A `run: |` block knows no comment, so only a whole line is taken as one.
            "- run: |\n    gh release create v1 --notes \"Fixes #3\" --key ${{ secrets.DEPLOY }}",
        ] {
            assert!(uses_a_secret(used), "{used}");
        }
        for none in [
            "${{ secrets.GITHUB_TOKEN }}",
            "${{ secrets['github_token'] }}",
            "# secrets.DEPLOY",
            "  # key: ${{ secrets.DEPLOY }}",
            "no secrets here",
        ] {
            assert!(!uses_a_secret(none), "{none}");
        }
    }

    #[test]
    fn a_workflow_that_asks_to_write_is_found() {
        for asks in ["permissions:\n  contents: write\n", "permissions: write-all", "  \"statuses\": 'write'", "pull-requests : write # x"]
        {
            assert!(asks_to_write(asks), "{asks}");
        }
        for not in ["permissions:\n  contents: read\n", "# contents: write", "issues: write", "contents: writer"] {
            assert!(!asks_to_write(not), "{not}");
        }
    }

    #[test]
    fn the_owners_workflow_starts_only_by_a_policy_that_allows_it() {
        let rules = json!([{"type": "restrict_action_events", "parameters": {"allowed_events": [EVENT]}}]);
        let starts = |private: Value, policies: Value| {
            owners_workflow_starts(|path| match path {
                "" => Ok(json!({ "private": private })),
                "actions/policies/7" => Ok(json!({"enforcement": "active", "rules": rules})),
                _ => Ok(json!({ "policies": policies })),
            })
        };
        assert_eq!(starts(json!(true), json!([])), Ok(true));
        assert_eq!(starts(json!(false), json!([])), Ok(false));
        assert_eq!(starts(json!(false), json!([{"id": 7}])), Ok(true));
        assert_eq!(starts(json!(false), json!([{"rules": rules, "enforcement": "disabled"}])), Ok(false));
        for (private, policies) in [(Value::Null, json!([])), (json!(false), Value::Null), (json!(false), json!([{}]))] {
            assert!(starts(private, policies).is_err());
        }
    }
}
