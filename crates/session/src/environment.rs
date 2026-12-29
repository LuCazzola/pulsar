//! The environment of a session: what the person's shell knows of other services is not for an agent.
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::sync::LazyLock;

use base::Routine;
use base::text::pattern;
use regex::Regex;

/// Variables with no secret in them. It is made in one way only, so nothing that was not looked at reaches a session.
#[derive(Debug, Clone)]
pub struct Environment(BTreeMap<OsString, OsString>);

/// What git may not do in a folder that a session wrote. The coding agent and its hooks run git there outside the sandbox:
/// a repository in it names no program that git starts, also not through `git status`, which looks into a repository on the
/// list of files too.
const GIT: [(&str, &str); 3] = [("core.fsmonitor", "false"), ("diff.ignoreSubmodules", "all"), ("status.submoduleSummary", "false")];

/// Variables that lead to a login of the person, whatever their names say about them. The bus of the desktop leads to its
/// keyring. No [`Environment`] is made with one.
const OF_THE_PERSON: [&str; 8] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "SSH_AUTH_SOCK",
    "GIT_ASKPASS",
    "SSH_ASKPASS",
    "GIT_SSH_COMMAND",
    "DBUS_SESSION_BUS_ADDRESS",
];

/// Whether a text has an address with a key in it: one with a password, or a web address with a name alone, which is how a
/// token is mostly given there. The name of `ssh://git@...` is no key.
fn has_key_in_address(text: &str) -> bool {
    static KEY: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?i)https?://[^/?#\s'"]*@|://[^/?#\s]*:[^/?#\s]*@"#));
    KEY.is_match(text)
}

/// Whether a setting of git, its name or its value, has a key in it: a header that it sends, or an address.
fn has_key(setting: &str) -> bool {
    static HEADER: LazyLock<Regex> = LazyLock::new(|| pattern("(?i)extraheader"));
    HEADER.is_match(setting) || has_key_in_address(setting)
}

/// The variables of a proxy keep their password: without it, a session behind one reaches nothing.
fn is_proxy(name: &str) -> bool {
    static PROXY: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^(npm_config_)?(https?|all|ftp)_?proxy$"));
    PROXY.is_match(name)
}

/// A key of a package tool or of containers, under a name that the other pattern misses: no `_` before its word.
fn is_key_of_a_tool(name: &str) -> bool {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"(?i)(TOKEN|APIKEY|SECRETKEY)$|^(DOCKER_AUTH_CONFIG|COMPOSER_AUTH|NPM_AUTH|YARN_NPM_AUTH_IDENT)$|^NPM_CONFIG_.*_AUTH$")
    });
    NAME.is_match(name)
}

/// Whether a setting of git names a program that logs in. Its value can be a shell text with a password in it.
fn is_login(name: &str) -> bool {
    static LOGIN: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?is)^(credential(\..*)?\.helper|core\.(askpass|sshcommand))$"));
    LOGIN.is_match(name)
}

/// A program by its name or its path alone: no words after it, and no sign that a shell reads.
fn is_plain_program(value: &str) -> bool {
    value.chars().all(|c| c.is_ascii_alphanumeric() || "_-./~+@".contains(c))
}

/// Whether `GIT_CONFIG_PARAMETERS`, which holds quoted settings, has a login that is no plain program. A text that cannot be
/// looked through, such as one with a quote in a value, counts when it names such a setting at all.
fn has_login_text(all: &str) -> bool {
    // `'name=value'`, or `'name'='value'`.
    static ONE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^'(?:([^'=]*)=([^']*)'|([^']*)'(?:='([^']*)')?)(?:\s+|$)"));
    static NAMED: LazyLock<Regex> = LazyLock::new(|| pattern("(?i)helper|askpass|sshcommand"));
    let mut rest = all.trim_start();
    while !rest.is_empty() {
        let Some(found) = ONE.captures(rest) else { return NAMED.is_match(all) };
        let part = |one, other| found.get(one).or_else(|| found.get(other)).map_or("", |part| part.as_str());
        if is_login(part(1, 3)) && !is_plain_program(part(2, 4)) {
            return true;
        }
        rest = &rest[found[0].len()..];
    }
    false
}

/// Take out each setting of git that has a key, or that can have one in the text of a login program. Of the numbered
/// settings, only those below a plain count can stay. Git wants them numbered with no gap, so the others move up.
fn without_keys_of_git(variables: &mut BTreeMap<OsString, OsString>) {
    let text = |variables: &BTreeMap<OsString, OsString>, name: &str| {
        variables.get(OsStr::new(name)).map(|value| value.to_string_lossy().into_owned())
    };
    if text(variables, "GIT_CONFIG_PARAMETERS").is_some_and(|all| has_key(&all) || has_login_text(&all)) {
        variables.remove(OsStr::new("GIT_CONFIG_PARAMETERS"));
    }
    let is_numbered =
        |name: &OsStr| name.to_str().is_some_and(|name| name.starts_with("GIT_CONFIG_KEY_") || name.starts_with("GIT_CONFIG_VALUE_"));
    let mut numbered: BTreeMap<OsString, OsString> =
        variables.iter().filter(|(name, _)| is_numbered(name)).map(|(name, value)| (name.clone(), value.clone())).collect();
    variables.retain(|name, _| !is_numbered(name));
    let count = text(variables, "GIT_CONFIG_COUNT");
    variables.remove(OsStr::new("GIT_CONFIG_COUNT"));
    // Git also reads a count such as ` 1` or `+1`. What is not digits alone is not looked through, so nothing of it stays.
    let plain = count.filter(|count| count.bytes().all(|b| b.is_ascii_digit()));
    let Some(count) = plain.and_then(|count| count.parse::<usize>().ok()) else { return };
    let mut kept = 0;
    // No more than there are variables: the count is a text of anybody, and can name any number.
    for at in 0..count.min(numbered.len()) {
        let [key, value] = ["KEY", "VALUE"].map(|part| numbered.remove(OsStr::new(&format!("GIT_CONFIG_{part}_{at}"))));
        let (Some(key), Some(value)) = (key, value) else { continue };
        let (name, said) = (key.to_string_lossy(), value.to_string_lossy());
        if has_key(&name) || has_key(&said) || (is_login(&name) && !is_plain_program(&said)) {
            continue;
        }
        variables.insert(format!("GIT_CONFIG_KEY_{kept}").into(), key);
        variables.insert(format!("GIT_CONFIG_VALUE_{kept}").into(), value);
        kept += 1;
    }
    variables.insert("GIT_CONFIG_COUNT".into(), kept.to_string().into());
}

/// Whether a variable can hold a secret, or leads to one.
fn is_secret(name: &str) -> bool {
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        pattern(concat!(
            r"(?i)(PASSWORD|PASSWD|SSHPASS|_PWD)$|^(BW|OP)_SESSION|^(AWS|AZURE)_|_AUTH_SOCK$",
            r"|(^|_)(TOKEN|SECRETS?|PASSWORD|PASSWD|PASSPHRASE|PASS|KEY|APIKEY|CREDENTIALS?|PAT|DSN)(_|$)",
            r"|^(DATABASE_URL|DOCKER_HOST|GPG_AGENT_INFO|GH_CONFIG_DIR)$",
        ))
    });
    (SECRET.is_match(name) || is_key_of_a_tool(name)) && !name.starts_with("PULSAR_") && !name.starts_with("GIT_CONFIG_")
}

impl Environment {
    /// Of these variables, those that are no secret and lead to no login of the person. A name that is no text cannot be
    /// judged, so it stays out.
    pub fn clean(of: impl IntoIterator<Item = (OsString, OsString)>) -> Environment {
        let good = |name: &str| !OF_THE_PERSON.contains(&name) && !is_secret(name) && name != "PULSAR_HUMAN";
        let mut variables = of.into_iter().filter(|(name, _)| name.to_str().is_some_and(good)).collect();
        without_keys_of_git(&mut variables);
        // After git's settings are numbered anew, so that this leaves no gap in them: those that stay have no key.
        variables.retain(|name, value| name.to_str().is_some_and(is_proxy) || !has_key_in_address(&value.to_string_lossy()));
        Environment(variables)
    }

    /// That of this process, cleaned.
    pub fn here() -> Environment {
        Environment::clean(std::env::vars_os())
    }

    /// For a session of this agent: with its name, its role, and the branch that its work goes to.
    pub fn for_session(mut self, routine: &Routine) -> Environment {
        let can = Some(routine.text("can")).filter(|can| !can.is_empty()).unwrap_or("code");
        self.set("PULSAR_AGENT", routine.agent().unwrap_or(""));
        self.set("PULSAR_CAN", can);
        self.set("PULSAR_TARGET", routine.text("target"));
        let given: usize = self.get("GIT_CONFIG_COUNT").and_then(OsStr::to_str).and_then(|count| count.parse().ok()).unwrap_or(0);
        for (at, (key, value)) in (given..).zip(GIT) {
            self.set(&format!("GIT_CONFIG_KEY_{at}"), key);
            self.set(&format!("GIT_CONFIG_VALUE_{at}"), value);
        }
        self.set("GIT_CONFIG_COUNT", (given + GIT.len()).to_string());
        self.set("GIT_NO_LAZY_FETCH", "1"); // git fetches nothing by itself
        // Code under review can leave a `git replace` in the copy. Then git would show another commit under the same number.
        self.set("GIT_NO_REPLACE_OBJECTS", "1");
        self
    }

    pub fn get(&self, name: &str) -> Option<&OsStr> {
        self.0.get(OsStr::new(name)).map(OsString::as_os_str)
    }

    /// The role of the session.
    pub fn role(&self) -> &str {
        self.get("PULSAR_CAN").and_then(OsStr::to_str).unwrap_or("")
    }

    /// The folders of its programs.
    pub fn path(&self) -> &OsStr {
        self.get("PATH").unwrap_or_default()
    }

    pub fn set(&mut self, name: &str, value: impl Into<OsString>) {
        self.0.insert(name.into(), value.into());
    }

    /// Without the variables that `is` names.
    pub fn without(mut self, is: impl Fn(&str) -> bool) -> Environment {
        self.0.retain(|name, _| !name.to_str().is_some_and(&is));
        self
    }

    pub fn iter(&self) -> impl Iterator<Item = (&OsString, &OsString)> {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use base::Table;
    use serde_json::json;

    use super::*;

    #[test]
    fn no_secret_and_no_login_of_the_person_reaches_a_session() {
        let secrets = "GH_TOKEN GITHUB_TOKEN GH_ENTERPRISE_TOKEN GH_CONFIG_DIR NPM_TOKEN OPENAI_API_KEY ANTHROPIC_API_KEY MY_PASSWORD \
                       db_passwd AWS_PROFILE SSH_AUTH_SOCK SENTRY_DSN DATABASE_URL BW_SESSION OAUTH_CREDENTIALS PULSAR_HUMAN";
        // A numbered setting of git stays only below its count, which other cases look at. Its `KEY` is no secret.
        assert!(!is_secret("GIT_CONFIG_KEY_0"));
        let plain = "PATH HOME LANG PULSAR_HOME KEYBOARD PASSENGER";
        let both = secrets.split(' ').chain(plain.split(' ')).filter(|name| !name.is_empty());
        let env = Environment::clean(both.map(|name| (name.into(), "x".into())));
        let there: Vec<String> = env.iter().map(|(name, _)| name.to_string_lossy().into_owned()).collect();
        let mut wanted: Vec<&str> = plain.split(' ').collect();
        wanted.sort_unstable();
        assert_eq!(there, wanted);
    }

    /// A reviewer reads the commit that its verdict names, also when the code under review put another one in its place.
    #[test]
    fn a_commit_that_was_replaced_in_the_copy_is_shown_as_it_is() {
        let folder = tempfile::tempdir().expect("a folder");
        // This test can run in a session itself, which has the setting already.
        let plain = Environment::here().without(|name| name == "GIT_NO_REPLACE_OBJECTS");
        let env = plain.clone().for_session(&Routine::default());
        let git = |env: &Environment, args: &[&str]| {
            let mut git = std::process::Command::new("git");
            git.env_clear().envs(env.iter()).envs([("GIT_CONFIG_GLOBAL", "/dev/null"), ("GIT_CONFIG_NOSYSTEM", "1")]);
            let done = git.args(["-c", "user.name=x", "-c", "user.email=x@example.com"]).args(args).current_dir(folder.path()).output();
            let done = done.expect("git starts");
            assert!(done.status.success(), "{args:?}: {}", String::from_utf8_lossy(&done.stderr));
            String::from_utf8_lossy(&done.stdout).trim().to_string()
        };
        let commit = |text: &str| {
            std::fs::write(folder.path().join("a"), text).expect("a file");
            git(&env, &["add", "a"]);
            git(&env, &["commit", "-qm", "x"]);
            git(&env, &["rev-parse", "HEAD"])
        };
        git(&env, &["init", "-q"]);
        let (harmless, real) = (commit("harmless"), commit("real"));
        git(&env, &["replace", &real, &harmless]);
        let shown = format!("{real}:a");
        assert_eq!(git(&plain, &["show", &shown]), "harmless", "without the session's settings git shows the other one");
        assert_eq!(git(&env, &["show", &shown]), "real");
        let copy = crate::copy::WorkingCopy::at(folder.path()).expect("a copy");
        assert_eq!(copy.git(&["show", &shown]).out, b"real");
    }

    #[test]
    fn a_login_of_the_person_stays_out_whatever_its_name_says() {
        let harmless = ["GIT_AUTHOR_NAME", "HTTPS_PROXY", "PATH", "PULSAR_SESSION"];
        let env = Environment::clean(OF_THE_PERSON.iter().chain(&harmless).map(|name| ((*name).into(), "x".into())));
        let there: Vec<&str> = env.iter().map(|(name, _)| name.to_str().unwrap()).collect();
        assert_eq!(there, harmless);
    }

    #[test]
    fn a_key_under_any_usual_name_stays_out() {
        let secrets = "GITHUBTOKEN GHTOKEN APITOKEN DOCKER_AUTH_CONFIG COMPOSER_AUTH NPM_CONFIG__AUTH npm_config__authToken \
                       npm_config_//registry.npmjs.org/:_authToken npm_config_//registry.npmjs.org/:_auth NPM_AUTH MYAPIKEY SECRETKEY";
        let plain = "CLAUDE_CODE_MAX_OUTPUT_TOKENS MAX_THINKING_TOKENS XAUTHORITY CLAUDE_CODE_SKIP_BEDROCK_AUTH GIT_AUTHOR_NAME TOKENIZERS";
        let both = secrets.split_whitespace().chain(plain.split_whitespace());
        let env = Environment::clean(both.map(|name| (name.into(), "x".into())));
        let there: Vec<String> = env.iter().map(|(name, _)| name.to_string_lossy().into_owned()).collect();
        let mut wanted: Vec<&str> = plain.split_whitespace().collect();
        wanted.sort_unstable();
        assert_eq!(there, wanted);
    }

    #[test]
    fn an_address_with_a_key_stays_out_under_any_name_and_a_harmless_one_stays() {
        let secrets = [
            ("PIP_INDEX_URL", "https://me:secret@pypi.example/simple"),
            ("UV_INDEX_URL", "https://secret@pypi.example/simple"),
            ("PIP_EXTRA_INDEX_URL", "https://a.example/simple https://me:secret@b.example/simple"),
            ("GOPROXY", "https://proxy.golang.org,https://me:secret@go.example"),
            ("REDIS_URL", "redis://:secret@host:6379"),
            ("MONGODB_URI", "mongodb+srv://me:secret@host/db"),
            ("INDEX", "git+HTTPS://secret@github.com/a/b"),
            ("YARN_NPM_AUTH_IDENT", "me:secret"),
        ];
        let plain = [
            ("GOPROXY_PLAIN", "https://proxy.golang.org,direct"),
            ("HOMEPAGE", "https://host:8080/users/me@example.org?as=a:b@c"),
            ("HTTPS_PROXY", "http://me:secret@proxy:3128"),
            ("npm_config_https_proxy", "http://me:secret@proxy:3128"),
            ("REMOTE", "ssh://git@github.com/a/b"),
            ("all_proxy", "socks5://me:secret@proxy:1080"),
        ];
        let env = Environment::clean(secrets.iter().chain(&plain).map(|(name, value)| (name.into(), value.into())));
        let there: Vec<&str> = env.iter().map(|(name, _)| name.to_str().unwrap()).collect();
        let mut wanted: Vec<&str> = plain.iter().map(|(name, _)| *name).collect();
        wanted.sort_unstable();
        assert_eq!(there, wanted);
    }

    /// A token alone is the user's name in the address, in each way that git takes settings.
    #[test]
    fn a_setting_of_git_with_a_token_as_the_name_of_the_user_stays_out() {
        for (key, value) in [
            ("url.https://ghp_secret@github.com/.insteadOf", "https://github.com/"),
            ("url.https://github.com/.insteadOf", "https://ghp_secret@github.com/a/b"),
        ] {
            let parameters = format!("'{key}'='{value}'");
            let given = [
                ("GIT_CONFIG_COUNT", "1"),
                ("GIT_CONFIG_KEY_0", key),
                ("GIT_CONFIG_VALUE_0", value),
                ("GIT_CONFIG_PARAMETERS", &parameters),
            ];
            let env = Environment::clean(given.map(|(name, value)| (name.into(), value.into())));
            let there: Vec<(&OsString, &OsString)> = env.iter().collect();
            assert_eq!(there, [(&"GIT_CONFIG_COUNT".into(), &"0".into())]);
        }
    }

    /// Git takes settings from variables, and a header or an address among them can hold a key.
    #[test]
    fn a_setting_of_git_with_a_key_in_it_stays_out_and_the_others_stay() {
        let given = [
            ("GIT_CONFIG_COUNT", "5"),
            ("GIT_CONFIG_KEY_0", "user.name"),
            ("GIT_CONFIG_VALUE_0", "x"),
            ("GIT_CONFIG_KEY_1", "http.https://github.com/.extraheader"),
            ("GIT_CONFIG_VALUE_1", "AUTHORIZATION: basic c2VjcmV0"),
            ("GIT_CONFIG_KEY_2", "url.https://me:secret@example.org/.insteadOf"),
            ("GIT_CONFIG_VALUE_2", "https://example.org/"),
            ("GIT_CONFIG_KEY_3", "http.proxy"),
            ("GIT_CONFIG_VALUE_3", "http://me:secret@proxy:3128"),
            ("GIT_CONFIG_KEY_4", "url.ssh://git@github.com/.insteadOf"),
            ("GIT_CONFIG_VALUE_4", "gh:"),
            ("GIT_CONFIG_PARAMETERS", "'http.extraheader=Authorization: basic c2VjcmV0'"),
        ];
        let env = Environment::clean(given.map(|(name, value)| (name.into(), value.into())));
        let there: Vec<(&str, &str)> = env.iter().map(|(name, value)| (name.to_str().unwrap(), value.to_str().unwrap())).collect();
        assert_eq!(
            there,
            [
                ("GIT_CONFIG_COUNT", "2"),
                ("GIT_CONFIG_KEY_0", "user.name"),
                ("GIT_CONFIG_KEY_1", "url.ssh://git@github.com/.insteadOf"),
                ("GIT_CONFIG_VALUE_0", "x"),
                ("GIT_CONFIG_VALUE_1", "gh:"),
            ]
        );
        let harmless = [("GIT_CONFIG_PARAMETERS", "'core.pager=cat'")];
        let env = Environment::clean(harmless.map(|(name, value)| (name.into(), value.into())));
        assert_eq!(env.iter().count(), 1);
    }

    fn cleaned(given: &[(&str, &str)]) -> Vec<String> {
        let env = Environment::clean(given.iter().map(|(name, value)| (name.into(), value.into())));
        env.iter().map(|(name, value)| format!("{}={}", name.to_string_lossy(), value.to_string_lossy())).collect()
    }

    /// Git reads a count such as ` 1` too, so a count that is not looked through takes all numbered settings with it.
    #[test]
    fn a_count_of_git_that_is_no_plain_number_leaves_no_numbered_setting() {
        for count in [" 1", "+1", "1 ", "one", "", "-1", "99999999999999999999999"] {
            let given = [("GIT_CONFIG_COUNT", count), ("GIT_CONFIG_KEY_0", "a.b"), ("GIT_CONFIG_VALUE_0", "c")];
            assert_eq!(cleaned(&given), Vec::<String>::new(), "{count:?}");
        }
    }

    #[test]
    fn a_setting_of_git_above_the_count_never_stays() {
        let pairs = [("GIT_CONFIG_KEY_0", "a.b"), ("GIT_CONFIG_VALUE_0", "c"), ("GIT_CONFIG_KEY_1", "d.e"), ("GIT_CONFIG_VALUE_1", "f")];
        assert_eq!(cleaned(&pairs), Vec::<String>::new());
        let given: Vec<_> = pairs.into_iter().chain([("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_VALUE_07", "g")]).collect();
        assert_eq!(cleaned(&given), ["GIT_CONFIG_COUNT=1", "GIT_CONFIG_KEY_0=a.b", "GIT_CONFIG_VALUE_0=c"]);
    }

    #[test]
    fn a_login_program_of_git_stays_only_as_a_plain_name() {
        let logins = ["credential.helper", "credential.https://example.org.helper", "Credential.Helper", "core.askPass", "core.sshcommand"];
        let shell = ["!f() { echo password=x; }; f", "!pass", "cache --timeout=60", "sshpass -px ssh", "a;b", "$HOME/x", "a\nb"];
        for (key, value) in logins.iter().flat_map(|key| shell.iter().map(move |value| (*key, *value))) {
            let numbered = [("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", key), ("GIT_CONFIG_VALUE_0", value)];
            assert_eq!(cleaned(&numbered), ["GIT_CONFIG_COUNT=0"], "{key}={value}");
            for parameters in [format!("'{key}'='{value}'"), format!("'core.pager=cat' '{key}={value}'")] {
                assert_eq!(cleaned(&[("GIT_CONFIG_PARAMETERS", &parameters)]), Vec::<String>::new(), "{parameters}");
            }
        }
        // As git writes a value with a quote in it: it cannot be looked through.
        let quoted = r"'credential.helper'='!echo '\''x'\'''";
        assert_eq!(cleaned(&[("GIT_CONFIG_PARAMETERS", quoted)]), Vec::<String>::new());
        for value in ["store", "osxkeychain", "", "/usr/lib/git-core/git-credential-libsecret", "~/bin/my_helper.sh"] {
            let numbered = [("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "credential.helper"), ("GIT_CONFIG_VALUE_0", value)];
            assert_eq!(cleaned(&numbered).len(), 3, "{value}");
            let parameters = format!("'credential.helper'='{value}' 'core.pager=less -R'");
            assert_eq!(cleaned(&[("GIT_CONFIG_PARAMETERS", &parameters)]).len(), 1, "{parameters}");
        }
        let harmless = [("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "core.pager"), ("GIT_CONFIG_VALUE_0", "less -R")];
        assert_eq!(cleaned(&harmless).len(), 3);
    }

    #[test]
    fn a_session_knows_its_role_and_its_git_starts_no_program() {
        let agent = json!({"id": "demo-ann", "repo": "demo", "agent": "ann", "can": "review", "target": "agents/pulsar/main"});
        let table: Table = agent.as_object().cloned().expect("a table");
        let own = [("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "a.b"), ("GIT_CONFIG_VALUE_0", "c")];
        let env = Environment::clean(own.map(|(name, value)| (name.into(), value.into()))).for_session(&Routine(table));
        let has = |name: &str| env.get(name).and_then(OsStr::to_str).unwrap_or("");
        assert_eq!((has("PULSAR_AGENT"), env.role(), has("PULSAR_TARGET")), ("ann", "review", "agents/pulsar/main"));
        assert_eq!((has("GIT_CONFIG_COUNT"), has("GIT_CONFIG_KEY_0"), has("GIT_CONFIG_KEY_1")), ("4", "a.b", "core.fsmonitor"));
        assert_eq!(Environment::clean([]).for_session(&Routine::default()).role(), "code");
    }
}
