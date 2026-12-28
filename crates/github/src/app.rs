//! The agents' GitHub App: its key, and a token for one session.
//!
//! A session acts as the app and never as the owner. Its token opens one repository, has the permissions of its role, and
//! GitHub ends it after an hour. Pulsar ends it earlier: when the [`Token`] is dropped.
use std::fmt;
use std::io::Write;
use std::path::PathBuf;

use base::{Computer, Fault, Result, fail, files, routines, tables};
use jiff::Timestamp;
use ring::rand::SystemRandom;
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use rustls::pki_types::PrivateKeyDer;
use rustls::pki_types::pem::PemObject;
use serde::Deserialize;
use serde_json::{Value, json};
use ureq::http::Method;

use crate::api::Api;
use crate::gh::quoted;

/// What a session is for. Each role reads code and writes none: its branch goes to GitHub through the runner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Code,
    Review,
    Plan,
    Research,
    Challenge,
    /// The one session that watches the others. What it wants done is a request to the runner.
    Supervise,
}

impl Role {
    pub const ALL: [Role; 6] = [Role::Code, Role::Review, Role::Plan, Role::Research, Role::Challenge, Role::Supervise];

    /// As in `can = "<name>"` of an agent's file.
    pub fn name(self) -> &'static str {
        match self {
            Role::Code => "code",
            Role::Review => "review",
            Role::Plan => "plan",
            Role::Research => "research",
            Role::Challenge => "challenge",
            Role::Supervise => "supervise",
        }
    }

    /// The one with this name. Another word is a fault, and never a usual role.
    pub fn named(name: &str) -> Result<Role> {
        let found = Role::ALL.into_iter().find(|role| role.name() == name);
        found.ok_or_else(|| Fault::new(format!("there is no role `{}`", base::text::plain_line(name))))
    }

    /// A pull request is read-only too: GitHub lets who may write one merge a base into its branch, and that writes code.
    /// With no write of a status, no review passes but through the runner.
    fn permissions(self) -> Value {
        let issues = if matches!(self, Role::Challenge | Role::Supervise) { "read" } else { "write" };
        json!({"contents": "read", "issues": issues, "pull_requests": "read", "statuses": "read", "checks": "read", "actions": "read"})
    }
}

/// What the app may do in its repository, and so the most that a token of it may. Workflow files and settings are not in it.
pub(crate) fn permissions() -> Value {
    json!({"contents": "write", "issues": "write", "pull_requests": "write", "statuses": "write", "checks": "read", "actions": "read"})
}

/// Where its client ID is, and its key.
pub fn files_of(computer: &Computer, repo: &str) -> [PathBuf; 2] {
    ["env", "pem"].map(|kind| computer.config.join(format!("{repo}.app.{kind}")))
}

/// Whether this computer has both.
pub fn is_here(computer: &Computer, repo: &str) -> bool {
    files_of(computer, repo).iter().all(|file| file.is_file())
}

/// The app of one repository, with its key. Nothing shows the key.
pub struct App {
    client: String,
    key: RsaKeyPair,
}

impl App {
    /// From the two files that `pulsar app` wrote.
    pub fn of(computer: &Computer, repo: &str) -> Result<App> {
        let [about, key] = files_of(computer, repo);
        let (Some(said), Some(pem)) = (files::text(&about)?, files::text(&key)?) else {
            return fail("the agents' app is not on this computer, and no agent runs without it: run `pulsar app`");
        };
        let named = said.lines().filter_map(|line| line.split_once('=')).find(|(name, _)| name.trim() == "CLIENT_ID");
        let client = named.map(|(_, value)| value.trim().trim_matches(['"', '\''])).filter(|value| !value.is_empty());
        let client = client.ok_or_else(|| Fault::at(&about, "has no line CLIENT_ID=<the app's client ID>"))?;
        let key = key_in(&pem).ok_or_else(|| Fault::at(&key, "holds no RSA key that can sign. `pulsar app` brings a new one"))?;
        Ok(App { client: client.into(), key })
    }

    /// What proves to GitHub for ten minutes that the app asks.
    pub(crate) fn proof(&self) -> Result<String> {
        let now = Timestamp::now().as_second();
        let part = |value: Value| base64url(value.to_string().as_bytes());
        // GitHub's clock can be a little behind.
        let claims = json!({"iat": now - 60, "exp": now + 540, "iss": self.client});
        let unsigned = format!("{}.{}", part(json!({"alg": "RS256", "typ": "JWT"})), part(claims));
        let mut signature = vec![0; self.key.public().modulus_len()];
        self.key
            .sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), unsigned.as_bytes(), &mut signature)
            .map_err(|_| Fault::new("the key of the agents' app did not sign"))?;
        Ok(format!("{unsigned}.{}", base64url(&signature)))
    }

    /// GitHub's number of the app, as the app itself says it.
    pub fn id(&self, api: &Api) -> Result<u64> {
        let (status, about) = api.answer(Method::GET, "/app", &self.proof()?, None).map_err(Fault::from)?;
        match about["id"].as_u64() {
            Some(id) if status.is_success() => Ok(id),
            _ => fail(format!("GitHub did not say the number of the agents' app: it answered {}", status.as_u16())),
        }
    }

    /// The login under which GitHub names what the app does, such as `pulsar-demo[bot]`.
    pub fn login(&self, computer: &Computer, repo: &str, api: &Api) -> Result<String> {
        // Python keeps GitHub's answer there, and asks again after another app came.
        let known = files::note(&computer.state.join("app").join(format!("{repo}.json")));
        let (client, login) = (tables::text(&known, "client"), tables::text(&known, "login"));
        if client == self.client && !login.is_empty() {
            return Ok(login.into());
        }
        Ok(format!("{}[bot]", self.about(api)?.slug))
    }

    /// Its number and its name, as GitHub has them now.
    pub fn about(&self, api: &Api) -> Result<About> {
        let about: About = api.call(Method::GET, "/app", &self.proof()?, None)?;
        if about.slug.is_empty() { fail("GitHub did not say the name of the agents' app") } else { Ok(about) }
    }

    /// The account under which GitHub shows what the app does. Any token can ask for it.
    pub fn bot(&self, computer: &Computer, repo: &str, token: &Token) -> Result<Bot> {
        #[derive(Deserialize)]
        struct User {
            id: u64,
        }
        let file = computer.state.join("app").join(format!("{repo}.json"));
        let known = files::note(&file);
        let [client, login, email] = ["client", "login", "email"].map(|key| tables::text(&known, key).to_string());
        if client == self.client && !login.is_empty() && !email.is_empty() {
            return Ok(Bot { login, email });
        }
        let About { id, slug } = self.about(&token.api)?;
        let login = format!("{slug}[bot]");
        let user: User = token.api.call(Method::GET, &format!("/users/{}", quoted(&login)), &token.secret, None)?;
        let email = format!("{}+{login}@users.noreply.github.com", user.id);
        let known = json!({"client": self.client, "id": id, "slug": slug, "login": login, "email": email});
        files::write_whole(&file, &known.to_string())?;
        Ok(Bot { login, email })
    }

    /// A token for one session of `role` in the repository at `url`, and in no other.
    pub fn token(&self, api: Api, url: &str, role: Role) -> Result<Token> {
        self.token_that_may(api, url, &role.permissions())
    }

    /// A token for one act of the runner in the repository at `url`: it writes code.
    pub fn runner_token(&self, api: Api, url: &str) -> Result<RunnerToken> {
        self.token_that_may(api, url, &permissions()).map(RunnerToken)
    }

    fn token_that_may(&self, api: Api, url: &str, permissions: &Value) -> Result<Token> {
        #[derive(Deserialize)]
        struct Installation {
            id: u64,
        }
        #[derive(Deserialize)]
        struct Made {
            token: String,
        }
        let Some((owner, name)) = routines::github_name(url) else {
            return fail(format!("the agents' app needs a repository on GitHub, and this one is at {url}"));
        };
        let proof = self.proof()?;
        let there: Installation = api.call(Method::GET, &format!("/repos/{owner}/{name}/installation"), &proof, None)?;
        let wanted = json!({"repositories": [name], "permissions": permissions});
        let path = format!("/app/installations/{}/access_tokens", there.id);
        let made: Made = api.call(Method::POST, &path, &proof, Some(&wanted))?;
        // It goes into a header and into the file of `gh`, so nothing else may come with it.
        if made.token.is_empty() || !made.token.bytes().all(|sign| sign.is_ascii_alphanumeric() || b"_-.".contains(&sign)) {
            return fail("GitHub's answer holds no token");
        }
        Ok(Token { secret: made.token, api })
    }
}

/// The app, as GitHub names it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct About {
    pub id: u64,
    pub slug: String,
}

/// The app as the author of what it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bot {
    /// Such as `pulsar-demo[bot]`.
    pub login: String,
    /// GitHub shows a commit with this address as one of the app.
    pub email: String,
}

/// GitHub gives a key in the older of the two forms, and other tools write the newer one.
pub(crate) fn key_in(pem: &str) -> Option<RsaKeyPair> {
    match PrivateKeyDer::from_pem_slice(pem.as_bytes()).ok()? {
        PrivateKeyDer::Pkcs1(key) => RsaKeyPair::from_der(key.secret_pkcs1_der()).ok(),
        PrivateKeyDer::Pkcs8(key) => RsaKeyPair::from_pkcs8(key.secret_pkcs8_der()).ok(),
        _ => None,
    }
}

/// A token of the app. It opens nothing any more when this value is dropped.
pub struct Token {
    secret: String,
    api: Api,
}

impl Token {
    /// The token itself, for the one file from which the session's `gh` reads it.
    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// Whether it may write at `path`. `body` names a commit that does not exist, so nothing changes: GitHub answers 422 to who
    /// may, and 403 or 404 to who may not. Each other answer is a fault.
    pub(crate) fn may_post(&self, path: &str, body: &Value) -> Result<bool> {
        let (status, _) = self.api.answer(Method::POST, path, &self.secret, Some(body))?;
        match status.as_u16() {
            200..300 | 422 => Ok(true),
            403 | 404 => Ok(false),
            other => fail(format!("GitHub answered {other} to POST {path}")),
        }
    }

    /// Whether it reads the repository `owner/name`. Only 403 and 404 are a no, and each other refusal is a fault.
    pub fn reads(&self, repository: &str) -> Result<bool> {
        let (status, _) = self.api.answer(Method::GET, &format!("/repos/{repository}"), &self.secret, None)?;
        match status.as_u16() {
            200 => Ok(true),
            403 | 404 => Ok(false),
            other => fail(format!("GitHub answered {other} to GET /repos/{repository}")),
        }
    }

    /// Its hour is over, so GitHub ended it already.
    pub(crate) fn over(mut self) {
        self.secret.clear();
    }
}

impl Drop for Token {
    fn drop(&mut self) {
        if self.secret.is_empty() {
            return;
        }
        if let Err(fault) = self.api.call::<Value>(Method::DELETE, "/installation/token", &self.secret, None) {
            let _ = writeln!(std::io::stderr(), "pulsar: a token of the agents' app goes on until its hour is over: {fault}");
        }
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        to.write_str("Token(hidden)")
    }
}

/// The runner's own token, which writes code. It is no [`Token`], so no session can get it.
#[derive(Debug)]
pub struct RunnerToken(Token);

impl RunnerToken {
    pub(crate) fn may_post(&self, path: &str, body: &Value) -> Result<bool> {
        self.0.may_post(path, body)
    }

    /// The token itself, for the one file from which the runner's git reads it.
    pub fn secret(&self) -> &str {
        self.0.secret()
    }

    pub(crate) fn api(&self) -> &Api {
        &self.0.api
    }
}

/// Base64 as a JWT has it: with `-` and `_`, and no `=` at the end.
pub(crate) fn base64url(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let held = three.iter().fold(0u32, |held, byte| held << 8 | u32::from(*byte)) << (8 * (3 - three.len()));
        out.extend((0..=three.len()).map(|at| char::from(SIGNS[(held >> (18 - 6 * at)) as usize & 63])));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_that_of_a_jwt() {
        for (bytes, text) in [("", ""), ("f", "Zg"), ("fo", "Zm8"), ("foo", "Zm9v"), ("foob", "Zm9vYg")] {
            assert_eq!(base64url(bytes.as_bytes()), text);
        }
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn no_role_writes_code_or_a_status() {
        for role in Role::ALL {
            assert_eq!(Role::named(role.name()), Ok(role));
            let may = role.permissions();
            let writes: Vec<&String> =
                may.as_object().expect("a table").iter().filter(|(_, right)| *right != "read").map(|(name, _)| name).collect();
            assert_eq!(writes, if matches!(role, Role::Challenge | Role::Supervise) { vec![] } else { vec!["issues"] }, "{role:?}");
        }
    }
}
