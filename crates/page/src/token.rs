//! The token that signs a phone in. The person makes it on GitHub and pastes it here once. It opens the state repository for
//! reading and writing, and nothing else: whoever finds the phone reaches no other thing of the person. GitHub does not say
//! what a token may do, so [`GitHub::check`] tries it.
use std::sync::{Arc, LazyLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base::Fault;
use base::text::pattern;
use jiff::ToSpan;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use ureq::Agent;
use ureq::http::{HeaderMap, Request};
use ureq::tls::TlsConfig;

pub const DAYS: i64 = 90;
/// Public repositories that are tried one by one. Each costs one call.
const PUBLIC_MOST: usize = 500;
/// From this many on, the person hears that it takes a while.
const PUBLIC_MANY: usize = 50;
const TRIES: usize = 5;
/// The longest that one wait for GitHub's limit may take, in seconds.
const WAIT_MOST: u64 = 120;
/// How long to wait after a fault of GitHub's server, in seconds.
const WAIT_FAULT: u64 = 1;
const TIMEOUT: Duration = Duration::from_secs(30);
/// What GitHub answers to a read that the token may do.
const READ: &[u16] = &[200];
/// And to a write that cannot succeed: 422 says that only its content was wrong, so the token may write.
const WRITTEN: &[u16] = &[201, 422];
const NO_COMMIT: &str = "0000000000000000000000000000000000000000";

/// More permissions than Contents, each with a path that needs exactly that one (from GitHub's list of endpoints for
/// fine-grained tokens). A GET answers 200 with the permission, and 403 or 404 without it. See [`Answer::shows`].
/// Workflows and Environments have no call that tries them without a change: `docs/safety.md` says so.
const OF_THE_REPOSITORY: [(&str, &str); 10] = [
    ("Administration", "actions/permissions"),
    ("Actions", "actions/runs"),
    ("Secrets", "actions/secrets"),
    ("Variables", "actions/variables"),
    ("Issues or Pull requests", "labels"),
    ("Webhooks", "hooks"),
    ("Deployments", "deployments"),
    ("Codespaces", "codespaces"),
    ("Dependabot secrets", "dependabot/secrets"),
    ("Pages", "pages/builds"),
];
const OF_THE_ACCOUNT: [(&str, &str); 6] = [
    ("Email addresses", "user/emails"),
    ("Git SSH keys", "user/keys"),
    ("GPG keys", "user/gpg_keys"),
    ("SSH signing keys", "user/ssh_signing_keys"),
    ("Codespaces user secrets", "user/codespaces/secrets"),
    ("Block another user", "user/blocks"),
];

/// Where the person sees and deletes their tokens.
pub const TOKENS: &str = "https://github.com/settings/personal-access-tokens";

/// A token of the person. It has no `Debug` and no `Display`, so no message, fault or log can hold it by mistake.
pub struct Token(String);

/// A token that opens the state repository and nothing else that can be seen. Only [`GitHub::check`] makes one.
pub struct Phone {
    pub(crate) token: Token,
    pub(crate) ends: String,
}

impl Phone {
    /// The last day of the token, such as `2027-03-22`.
    pub fn ends(&self) -> &str {
        &self.ends
    }

    /// The words that go into the seal, for the page: the token, and its last day.
    pub(crate) fn words(&self) -> String {
        format!("{} {}", self.token.0, self.ends)
    }
}

/// Why there is no phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unfit {
    /// The token is not taken, with the reason and what to do. The person can make another one.
    Wrong(String),
    /// GitHub did not say what the token may do. That says nothing about the token.
    Unchecked(Fault),
}

type Result<T, E = Unfit> = std::result::Result<T, E>;

fn wrong<T>(why: impl Into<String>) -> Result<T> {
    Err(Unfit::Wrong(why.into()))
}

fn unchecked(why: impl Into<String>) -> Unfit {
    Unfit::Unchecked(Fault::new(why))
}

impl Token {
    /// What the person pasted. It goes nowhere when it has another form.
    pub fn read(pasted: &str) -> Result<Token> {
        static FORM: LazyLock<Regex> = LazyLock::new(|| pattern(r"\Agithub_pat_[A-Za-z0-9_]{20,240}\z"));
        match pasted.trim() {
            "" => wrong("Nothing came."),
            token if FORM.is_match(token) => Ok(Token(token.into())),
            _ => wrong(
                "That is not a fine-grained token. It starts with github_pat_. A token of the old kind (ghp_) opens all your repositories.",
            ),
        }
    }
}

/// GitHub's API, and who hears why it takes long.
pub struct GitHub<'a> {
    agent: Agent,
    address: String,
    tell: &'a dyn Fn(&str),
}

struct Answer {
    status: u16,
    headers: HeaderMap,
    said: Value,
}

impl Answer {
    fn header(&self, name: &str) -> &str {
        self.headers.get(name).and_then(|value| value.to_str().ok()).unwrap_or("")
    }

    /// For how many seconds GitHub wants no call, None when this is its real answer. Its limit answers 403, as a missing
    /// permission does. Taken for that, a token that is too wide would pass.
    fn held_back(&self) -> Option<u64> {
        let spent = self.header("x-ratelimit-remaining") == "0";
        let says_limit = || self.said["message"].as_str().is_some_and(|text| text.to_lowercase().contains("rate limit"));
        let is_limit = self.status == 429 || self.status == 403 && (!self.header("retry-after").is_empty() || spent || says_limit());
        if !is_limit {
            return None;
        }
        let until = |end: u64| end.saturating_sub(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_secs()));
        let reset = || self.header("x-ratelimit-reset").parse().ok().filter(|_| spent).map(until);
        Some(self.header("retry-after").parse().ok().or_else(reset).unwrap_or(60).max(1))
    }

    /// Whether the token has the permission that this call to `path` needs. Only 403 and 404 say that it is missing. Each
    /// other answer that is not in `granted` leaves a doubt, and no token passes with one.
    fn shows(&self, granted: &[u16], path: &str) -> Result<bool> {
        match self.status {
            status if granted.contains(&status) => Ok(true),
            403 | 404 => Ok(false),
            status => {
                Err(unchecked(format!("GitHub did not say whether the token may use {path} (it answered {status}). Try again later")))
            }
        }
    }

    fn read<T: for<'de> Deserialize<'de>>(&self, what: &str) -> Result<T> {
        T::deserialize(&self.said).map_err(|_| unchecked(format!("GitHub's answer about {what} has another form than usual")))
    }
}

#[derive(Deserialize)]
struct Account {
    login: String,
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
    private: bool,
    owner: Account,
    #[serde(default)]
    archived: bool,
}

fn same(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

/// What asks over HTTP. It follows no redirect: one would carry the token to another address.
pub(crate) fn agent(https_only: bool) -> Agent {
    #[expect(deprecated, reason = "it has no post-quantum keys yet, and the library that has them needs the owner's yes")]
    let ring = rustls::crypto::ring::default_provider();
    let tls = TlsConfig::builder().unversioned_rustls_crypto_provider(Arc::new(ring)).build();
    let config = Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .https_only(https_only)
        .max_redirects(0)
        .user_agent("pulsar")
        .build();
    config.into()
}

impl<'a> GitHub<'a> {
    /// `address` is `https://api.github.com`, or a stand-in for it.
    pub fn at(address: &str, tell: &'a dyn Fn(&str)) -> GitHub<'a> {
        let agent = agent(address.starts_with("https://"));
        GitHub { agent, address: address.trim_end_matches('/').into(), tell }
    }

    /// One call with the person's token. It waits for GitHub's limit, and asks again after a fault of GitHub's server.
    /// Neither is an answer about the token, so neither comes back as one.
    fn ask(&self, token: &Token, path: &str, data: Option<Value>) -> Result<Answer> {
        for last in (0..TRIES).map(|tried| tried + 1 == TRIES) {
            let answer = self.ask_once(token, path, data.as_ref())?;
            match answer.held_back() {
                None if answer.status < 500 => return Ok(answer),
                None if last => {
                    let status = answer.status;
                    return Err(unchecked(format!("GitHub has a fault of its own (it answered {status} for {path}). Try again later")));
                }
                None => std::thread::sleep(Duration::from_secs(WAIT_FAULT)),
                Some(wait) if wait > WAIT_MOST => break,
                Some(wait) => {
                    (self.tell)(&format!("GitHub asks for a pause of {wait} seconds."));
                    std::thread::sleep(Duration::from_secs(wait));
                }
            }
        }
        Err(unchecked("GitHub takes no more calls for now, so the token was not checked. Try again in an hour"))
    }

    fn ask_once(&self, token: &Token, path: &str, data: Option<&Value>) -> Result<Answer> {
        let request = Request::builder()
            .method(if data.is_some() { "POST" } else { "GET" })
            .uri(format!("{}/{path}", self.address))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("Authorization", format!("Bearer {}", token.0))
            .body(data.map(Value::to_string).unwrap_or_default())
            .map_err(|_| unchecked(format!("{path} is no path on GitHub")))?; // the error could name a header
        let silent = |error: ureq::Error| unchecked(format!("GitHub could not be asked: {error}"));
        let mut answer = self.agent.run(request).map_err(silent)?;
        let text = answer.body_mut().read_to_string().map_err(silent)?;
        let (status, headers) = (answer.status().as_u16(), answer.headers().clone());
        Ok(Answer { status, headers, said: serde_json::from_str(&text).unwrap_or_default() })
    }

    /// The repositories that GitHub lists for the token.
    fn listed(&self, token: &Token) -> Result<Vec<Repository>> {
        let mut found = Vec::new();
        for page in 1.. {
            let answer = self.ask(token, &format!("user/repos?per_page=100&page={page}"), None)?;
            if answer.status != 200 {
                return Err(unchecked(format!("GitHub did not say what the token opens (it answered {})", answer.status)));
            }
            let listed: Vec<Repository> = answer.read("the repositories of the token")?;
            let last = listed.len() < 100;
            found.extend(listed);
            if last {
                break;
            }
        }
        Ok(found)
    }

    /// Take a token that opens the repository `full`, as `owner/name`, for reading and writing, and nothing else.
    pub fn check(&self, token: Token, full: &str) -> Result<Phone> {
        let (login, name) = full.split_once('/').ok_or_else(|| unchecked(format!("`{full}` is no repository of GitHub")))?;
        let alone = format!("At \"Repository access\", choose \"Only select repositories\", then {name}");
        let ends = self.is_of(&token, login)?;

        let about = self.ask(&token, &format!("repos/{full}"), None)?;
        if about.status != 200 {
            return wrong(format!("This token does not open {full}. {alone}."));
        }
        if about.said["private"] != true {
            return wrong(format!("{full} is not private. Make it private on GitHub first."));
        }
        let reads = self.ask(&token, &format!("repos/{full}/git/ref/heads/main"), None)?.status;
        let blob = json!({"content": "", "encoding": "utf-8"});
        // An empty repository answers 409.
        if !matches!(reads, 200 | 409) || self.ask(&token, &format!("repos/{full}/git/blobs"), Some(blob))?.status != 201 {
            return wrong("This token cannot read and write the contents. At \"Permissions\", set Contents to \"Read and write\".");
        }

        let others: Vec<Repository> = self.listed(&token)?.into_iter().filter(|one| !same(&one.full_name, full)).collect();
        let private: Vec<&str> = others.iter().filter(|one| one.private).map(|one| one.full_name.as_str()).collect();
        if !private.is_empty() {
            let more = private.len().saturating_sub(3);
            let more = if more > 0 { format!(" and {more} more") } else { String::new() };
            let first = private[..private.len().min(3)].join(", ");
            return wrong(format!("This token is too wide. It also opens {first}{more}. {alone} alone."));
        }
        self.changes_none_of(&token, &others, login, name)?;
        let more = self.more_permissions(&token, full)?;
        if !more.is_empty() {
            return wrong(format!(
                "This token is too wide. It also has the permission {}. Give it Contents alone. GitHub adds Metadata by itself.",
                more.join(", ")
            ));
        }
        Ok(Phone { token, ends })
    }

    /// The last day of a token of this account.
    fn is_of(&self, token: &Token, login: &str) -> Result<String> {
        let me = self.ask(token, "user", None)?;
        match me.status {
            200 => {}
            401 => return wrong("GitHub does not know this token. Copy all of it, or make it again."),
            status => return wrong(format!("GitHub answered {status} for this token.")),
        }
        let Account { login: its } = me.read("the token")?;
        if !same(&its, login) {
            return wrong(format!("This token is of {its}, and this computer works for {login}. Make it with the login {login}."));
        }
        static DAY: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A20\d\d-\d\d-\d\d"));
        if let Some(day) = DAY.find(me.header("github-authentication-token-expiration")) {
            return Ok(day.as_str().into());
        }
        let today = jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::UTC).date();
        Ok(today.saturating_add(DAYS.days()).to_string())
    }

    /// GitHub lists each public repository to every token. A write that cannot succeed tells which ones the token may change.
    fn changes_none_of(&self, token: &Token, others: &[Repository], login: &str, name: &str) -> Result<()> {
        let mine: Vec<&Repository> = others.iter().filter(|one| same(&one.owner.login, login) && !one.archived).collect();
        if mine.len() > PUBLIC_MOST {
            return wrong(format!(
                "{login} has {} public repositories, and pulsar tries {PUBLIC_MOST} at most. So it cannot say that the token changes none \
                 of them, and it does not take the token. Use the page with a GitHub account that has fewer.",
                mine.len()
            ));
        }
        if mine.len() > PUBLIC_MANY {
            (self.tell)(&format!("Pulsar tries the token on your {} public repositories. This takes some minutes.", mine.len()));
        }
        for other in mine {
            let branch = json!({"ref": "refs/heads/pulsar-token-check", "sha": NO_COMMIT});
            let path = format!("repos/{}/git/refs", other.full_name);
            let answer = self.ask(token, &path, Some(branch))?;
            // An empty repository answers 409. GitHub does not document whether it looks at the permission before that.
            if answer.status == 409 {
                return Err(unchecked(format!(
                    "GitHub does not say whether the token can change {0}, because {0} is empty. Make a first commit there, or archive it. \
                     Then try again",
                    other.full_name
                )));
            }
            if answer.shows(WRITTEN, &path)? {
                return wrong(format!("This token is too wide. It can also change {}. Choose {name} alone.", other.full_name));
            }
        }
        Ok(())
    }

    /// The names of the permissions that the token has besides Contents.
    fn more_permissions(&self, token: &Token, full: &str) -> Result<Vec<&'static str>> {
        let mut found = Vec::new();
        let of_the_repository = OF_THE_REPOSITORY.map(|(name, path)| (name, format!("repos/{full}/{path}")));
        let of_the_account = OF_THE_ACCOUNT.map(|(name, path)| (name, path.to_string()));
        for (name, path) in of_the_repository.into_iter().chain(of_the_account) {
            if self.ask(token, &path, None)?.shows(READ, &path)? {
                found.push(name);
            }
        }
        let writes = [
            ("Commit statuses", format!("repos/{full}/statuses/{NO_COMMIT}"), json!({"state": "success"})),
            ("Gists", "gists".into(), json!({})),
        ];
        for (name, path, data) in writes {
            if self.ask(token, &path, Some(data))?.shows(WRITTEN, &path)? {
                found.push(name);
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
mod limit {
    use super::{Answer, HeaderMap, json};

    /// GitHub's limit can say so in its words alone, with no header. Taken for a missing permission, a wide token would pass.
    #[test]
    fn a_limit_that_only_the_words_name_is_no_missing_permission() {
        let said = |message: &str| Answer { status: 403, headers: HeaderMap::new(), said: json!({"message": message}) };
        assert_eq!(said("You have exceeded a secondary rate limit.").held_back(), Some(60));
        assert_eq!(said("Resource not accessible by personal access token").held_back(), None);
    }
}
