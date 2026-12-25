//! What the files on the default branch say: the settings, who is trusted, and what an older pulsar left.
use base::repository::{CONFIG, Clone};
use base::text::{ascii_json, plain_line};
use base::version::Version;
use base::{Result, Table, consent, fail, files, github as asked, places, tables};
use guard::trust::{Account, names_a_person, names_a_program};
use repository::cleanup;
use ring::digest::{SHA256, digest};
use run::preflight;
use serde_json::{Value, json};

use super::{Found, Install, Report, not_known};

pub const AZIMUTH: &str = ".skills/azimuth/azimuth.toml";
const STANDARDS: &str = ".skills/pulsar/STANDARDS.md";
/// More lines than this no agent keeps in mind.
const STANDARDS_MOST: usize = 10;

/// It gives the settings, which are empty when nobody can read them.
pub fn look(install: &Install, clone: &Clone, report: &mut Report) -> Table {
    let config = clone.config().map(Option::unwrap_or_default).unwrap_or_else(|fault| {
        report.wrong("config.toml", fault.to_string());
        Table::new()
    });
    report.done("runner is as new as the repository's files", preflight::is_new_enough(&config));
    report.say("sandbox verified", verified(install, clone, &config));
    sandbox(install, &config, report);
    standards(clone, report);
    version(&config, report);
    trust(clone, &config, report);

    let links = consent::no_links(clone);
    let plain = links.is_ok();
    report.done("pulsar's own files are no links", links);
    if plain {
        let clean = "the repository has no files of an older pulsar";
        match clone.listed(&clone.main()).map(|listed| cleanup::left_in(listed.iter().map(|(_, path)| path.as_str()))) {
            Ok(false) => report.good(clean, ""),
            Ok(true) => report.note(
                clean,
                "it has agents, a guard or texts that this version does not use. `pulsar setup clean` opens a pull request that takes them \
                 out. Merge it when everybody here has this version",
            ),
            Err(fault) => report.wrong(clean, fault.to_string()),
        }
    }
    config
}

/// Anybody can write a date into the settings, so the proof is this computer's own note of its test.
fn verified(install: &Install, clone: &Clone, config: &Table) -> Found {
    let Some(date) = tables::table(config, "sandbox").get("verified").filter(|date| tables::says(Some(date))) else {
        return Found::Wrong("no session tested the checks in its sandbox yet: finish `/pulsar:init`".into());
    };
    let setup = files::note(&install.computer.state.join("setup").join(format!("{}.json", install.repo)));
    let proof = tables::table(&setup, "proof");
    if proof.is_empty() {
        let date = plain_line(date.as_str().unwrap_or("a date"));
        return Found::Note(format!("{date}, by the repository's word. This computer ran no test of it: `pulsar verify` does"));
    }
    let on = tables::text(proof, "on");
    if tables::text(proof, "of") == proof_of(config, clone.has(&format!("{}:{AZIMUTH}", clone.main()))) {
        return Found::Good(format!("{on}, on this computer"));
    }
    Found::Wrong(format!(
        "the checks, the setup or the sandbox changed since this computer tested them on {on}. Run in a terminal: pulsar setup apply"
    ))
}

/// What a passed test of the checks is a proof of: the checks, the setup, the sandbox, and who the agents are. Python writes the
/// same digest.
pub(crate) fn proof_of(config: &Table, azimuth: bool) -> String {
    let part = |name: &str| config.get(name).cloned().unwrap_or_else(|| json!({}));
    let mut sandbox = tables::table(config, "sandbox").clone();
    sandbox.remove("verified");
    let text = ascii_json(&json!([part("checks"), part("environment"), sandbox, part("identity"), azimuth]));
    digest(&SHA256, text.as_bytes()).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sandbox(install: &Install, config: &Table, report: &mut Report) {
    let sandbox = tables::table(config, "sandbox");
    let on = sandbox.get("bash_sandbox").is_none_or(|on| on == true);
    report.check("bash sandbox on", on, format!("set `[sandbox] bash_sandbox = true` in {CONFIG}: no agent starts without it"));

    let domains: Vec<String> = tables::get(sandbox, "allowed_domains");
    let missing: Vec<&str> = ["github.com", "api.github.com"].into_iter().filter(|host| !domains.iter().any(|one| one == host)).collect();
    let network = if missing.is_empty() {
        Found::Good(plain_line(&domains.join(", ")))
    } else {
        Found::Wrong(format!("add {} to `[sandbox] allowed_domains` in {CONFIG}", missing.join(" and ")))
    };
    report.say("network allows GitHub", network);

    let hidden: Vec<String> = tables::get(sandbox, "deny_read");
    let home = "home folder hidden from sessions";
    if hidden.is_empty() {
        report.note(home, "`deny_read` is empty; set it on a public repository");
    } else {
        report.good(home, plain_line(&hidden.join(", ")));
    }

    let opened = places::problems(install.computer, sandbox);
    let repair = format!(
        "{}. A working copy stands alone. A Python that uv installed needs ~/.local/share/uv/python, and only that",
        plain_line(&opened.join("; "))
    );
    report.check("no session gets a place with tools, keys or start-up files", opened.is_empty(), repair);

    let environment = tables::table(config, "environment");
    let roles = match environment.get("setup_roles") {
        Some(_) => tables::get(environment, "setup_roles"),
        None => vec!["code".to_string(), "review".into()],
    };
    report.note("roles that run the setup", plain_line(&roles.join(", ")));
    if environment.get("setup_sandbox").is_some_and(|on| on == false) {
        report.note(
            "the setup command runs without its sandbox",
            "`setup_sandbox = false`: what the project's dependencies bring runs as you, before each session",
        );
    }
}

fn standards(clone: &Clone, report: &mut Report) {
    let short = "the project's standards are short";
    match clone.text(STANDARDS).map(|text| text.unwrap_or_default().lines().filter(|line| line.starts_with("- ")).count()) {
        Err(fault) => report.wrong(short, fault.to_string()),
        Ok(rules) if rules > STANDARDS_MOST => {
            report.note(short, format!("{STANDARDS} has {rules} lines with `- `, and agents keep {STANDARDS_MOST} at most in mind"));
        }
        Ok(_) => report.good(short, ""),
    }
}

fn version(config: &Table, report: &mut Report) {
    let same = "the repository's pulsar files are of this version";
    let (theirs, mine) = (tables::text(config, "version"), Version::mine());
    if Version::of(theirs).is_some_and(|theirs| theirs >= mine) {
        return report.good(same, "");
    }
    let theirs = if theirs.is_empty() { "no version".into() } else { plain_line(theirs) };
    report.note(same, format!("they are of {theirs}, and this pulsar is {mine}. `/pulsar:init` updates them"));
}

/// The entries of one list in `[trust]`: the text that can name somebody, or else what stands there. A number has the form
/// of a login once it is text, and a text in place of the list looks like its one entry. Neither names anybody.
fn entries(trust: &Table, key: &str) -> Vec<std::result::Result<String, String>> {
    match trust.get(key) {
        None => Vec::new(),
        Some(Value::Array(all)) => all.iter().map(|one| one.as_str().map(str::to_string).ok_or_else(|| one.to_string())).collect(),
        Some(other) => vec![Err(other.as_str().map_or_else(|| other.to_string(), str::to_string))],
    }
}

/// The names in `[trust]`: whether each one counts, who is trusted by them, and which could become somebody else.
fn trust(clone: &Clone, config: &Table, report: &mut Report) {
    let trust = tables::table(config, "trust");
    let mut good = |key: &str, form: &str, counts: fn(&str) -> bool| -> Vec<String> {
        let (mut good, mut bad) = (Vec::new(), Vec::new());
        for entry in entries(trust, key) {
            match entry {
                Ok(one) if counts(&one) => good.push(one.to_lowercase()),
                Ok(one) | Err(one) => bad.push(one),
            }
        }
        for one in bad {
            report.wrong("the names in `[trust]`", format!("`{key}` takes {form}, not `{}`, which trusts nobody", plain_line(&one)));
        }
        good
    };
    let logins = "GitHub logins, `login` or `login:id`";
    let (people, control) = (good("people", logins, names_a_person), good("control", logins, names_a_person));
    good("bots", "programs, `name[bot]` or `name[bot]:id`", names_a_program);
    let mut all = people;
    all.extend(control.iter().cloned());
    let mut seen = std::collections::HashSet::new();
    all.retain(|one| seen.insert(one.clone()));

    who_counts(clone, &all, &control, report);
    let mut ids = Vec::new();
    for login in all.iter().filter(|one| !one.contains(':')) {
        match asked::ask(&clone.folder, &format!("users/{login}")).map(|user| Account::of(&user).id) {
            Ok(Some(id)) => ids.push(format!("\"{login}:{id}\"")),
            _ => report.note(
                format!("the account {login} in `[trust]`"),
                "GitHub does not know it, or gave no answer. Whoever takes this login is trusted: take it out if it is gone",
            ),
        }
    }
    if !ids.is_empty() {
        let text = format!("a login can go to somebody else, and an id cannot. Write {}", ids.join(", "));
        report.note("names in `[trust]` without an id", text);
    }
}

fn who_counts(clone: &Clone, people: &[String], control: &[String], report: &mut Report) {
    let (answers, controls) = ("whose issues and answers the agents take", "who controls pulsar from the page");
    let owner = match owner_of(clone) {
        // An organization writes nothing itself.
        Ok(owner) => (owner.kind != "Organization").then_some("the owner"),
        Err(fault) => return [answers, controls].into_iter().for_each(|item| report.wrong(item, not_known(&fault))),
    };
    let mut say = |item: &str, named: &[String], agents: Option<&str>, may: &str, key: &str| {
        if owner.is_none() && named.is_empty() {
            let text = format!("an organization owns the repository, so nobody {may} yet: name the logins in `[trust] {key}`");
            return report.note(item, text);
        }
        let all: Vec<&str> = owner.into_iter().chain(agents).chain(named.iter().map(String::as_str)).collect();
        report.good(item, all.join(", "));
    };
    say(answers, people, Some("the agents"), "is trusted", "people");
    say(controls, control, None, "may do that", "control");
}

/// The owner of the repository, as GitHub says it.
fn owner_of(clone: &Clone) -> Result<Account> {
    let owner = Account::of(&asked::ask(&clone.folder, "repos/{owner}/{repo}")?["owner"]);
    if owner.kind.is_empty() { fail("GitHub did not say who owns the repository") } else { Ok(owner) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Python made these with `doctor.proof_of`, for the same settings.
    #[test]
    fn a_proof_of_python_counts() {
        let text = "[checks]\ntest = \"make 'é'\"\n[environment]\nsetup_roles = [\"code\"]\n[sandbox]\nverified = \"2026-12-24\"\n\
                    bash_sandbox = true\ndeny_read = [\"~\"]\nsince = 2026-12-24\n[identity]\ngithub_app = \"x\"\n";
        let config = tables::parse(text).expect("TOML");
        assert_eq!(proof_of(&config, false), "6935c831bce4853db4d2dcca75e535d5f7e7958cfbdb970494644790b9b3ad7b");
        assert_eq!(proof_of(&config, true), "b778fd521ba4004b8e45a5286c65e23de5cbf923d4be469fac928936358d7f1c");
        assert_eq!(proof_of(&Table::new(), false), "556f26957d42c43620bcccda813e63156be8ce6f690fd40e4f35107485d22b3b");
    }
}
