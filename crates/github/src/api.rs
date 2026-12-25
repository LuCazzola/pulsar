//! GitHub's API over HTTPS, for a call that carries a token or a proof of the app. No fault names either.
use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use base::{Fault, Result, fail};
use serde::de::DeserializeOwned;
use serde_json::Value;
use ureq::config::RedirectAuthHeaders;
use ureq::http::{Method, Request, Response, StatusCode};
use ureq::tls::TlsConfig;
use ureq::{Agent, Body};

use crate::data;

const TIMEOUT: Duration = Duration::from_secs(30);
/// Of the log of one job, from its start.
const LOG_BYTES: u64 = 20_000_000;

/// Why a call has no answer that can be read.
pub(crate) enum Missed {
    /// GitHub said no, so nothing changed.
    Refused(Fault),
    /// The line was cut, or GitHub broke: a change may be done.
    Unknown(Fault),
}

impl From<Missed> for Fault {
    fn from(missed: Missed) -> Fault {
        match missed {
            Missed::Refused(fault) | Missed::Unknown(fault) => fault,
        }
    }
}

/// GitHub's own, or the one that `PULSAR_GITHUB_API` names for a test.
pub fn address() -> String {
    base::computer::variable("PULSAR_GITHUB_API").unwrap_or_else(|| "https://api.github.com".into())
}

/// How each call over HTTPS is secured.
pub(crate) fn tls() -> TlsConfig {
    #[expect(deprecated, reason = "it has no post-quantum keys yet, and the library that has them needs the owner's yes")]
    let ring = rustls::crypto::ring::default_provider();
    TlsConfig::builder().unversioned_rustls_crypto_provider(Arc::new(ring)).build()
}

pub struct Api {
    agent: Agent,
    address: String,
}

impl Api {
    pub fn here() -> Api {
        Api::at(&address())
    }

    pub fn at(address: &str) -> Api {
        let config = Agent::config_builder()
            .tls_config(tls())
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            // From HTTPS no redirect leads to a line that others can read, and the token stays with GitHub.
            .https_only(address.starts_with("https://"))
            .redirect_auth_headers(RedirectAuthHeaders::SameHost)
            .user_agent("pulsar")
            .build();
        Api { agent: config.into(), address: address.trim_end_matches('/').into() }
    }

    /// The answer to one call. `secret` is a token or a proof.
    pub(crate) fn call<T: DeserializeOwned>(&self, method: Method, path: &str, secret: &str, body: Option<&Value>) -> Result<T> {
        data::read(self.send(method, path, secret, body)?, path)
    }

    /// The same, and it tells a no from an answer that did not come.
    pub(crate) fn send(&self, method: Method, path: &str, secret: &str, body: Option<&Value>) -> Result<Value, Missed> {
        let (status, said) = self.answer(method.clone(), path, secret, body)?;
        if status.is_success() {
            return Ok(said);
        }
        let why = said["message"].as_str().map(|why| format!(": {}", base::text::cut(why, 160))).unwrap_or_default();
        let fault = Fault::new(format!("GitHub answered {} to {method} {path}{why}", status.as_u16()));
        Err(if status.is_server_error() { Missed::Unknown(fault) } else { Missed::Refused(fault) })
    }

    /// What GitHub said, also when it refused. Without a `secret` nobody asks.
    pub(crate) fn answer(&self, method: Method, path: &str, secret: &str, body: Option<&Value>) -> Result<(StatusCode, Value), Missed> {
        let mut answer = self.ask(&method, path, secret, body)?;
        let text = answer.body_mut().read_to_string().map_err(silent)?;
        Ok((answer.status(), serde_json::from_str(&text).unwrap_or_default()))
    }

    /// The text of a log, or the first part of a very long one. GitHub keeps it on another host, and the token does not go there.
    pub(crate) fn log(&self, path: &str, secret: &str) -> Result<String> {
        let mut answer = self.ask(&Method::GET, path, secret, None)?;
        if !answer.status().is_success() {
            return fail(format!("GitHub answered {} to GET {path}", answer.status().as_u16()));
        }
        let mut text = Vec::new();
        answer.body_mut().as_reader().take(LOG_BYTES).read_to_end(&mut text).map_err(|error| silent(error.into()))?;
        Ok(String::from_utf8_lossy(&text).into_owned())
    }

    fn ask(&self, method: &Method, path: &str, secret: &str, body: Option<&Value>) -> Result<Response<Body>, Missed> {
        let mut request = Request::builder()
            .method(method.clone())
            .uri(format!("{}{path}", self.address))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        if !secret.is_empty() {
            request = request.header("Authorization", format!("Bearer {secret}"));
        }
        let request = request
            .body(body.map(Value::to_string).unwrap_or_default())
            .map_err(|_| Missed::Refused(Fault::new(format!("{method} {path} is no call to GitHub"))))?; // the error could name a header
        self.agent.run(request).map_err(silent)
    }
}

fn silent(error: ureq::Error) -> Missed {
    Missed::Unknown(Fault::new(format!("GitHub could not be reached: {error}")))
}
