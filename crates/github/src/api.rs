//! GitHub's API over HTTPS, for a call that carries a token or a proof of the app. No fault names either.
use std::sync::Arc;
use std::time::Duration;

use base::{Fault, Result, fail};
use serde::de::DeserializeOwned;
use serde_json::Value;
use ureq::Agent;
use ureq::config::RedirectAuthHeaders;
use ureq::http::{Method, Request};
use ureq::tls::TlsConfig;

use crate::data;

const TIMEOUT: Duration = Duration::from_secs(30);
/// Of the log of one job.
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

pub struct Api {
    agent: Agent,
    address: String,
}

impl Api {
    /// GitHub's own, or the one that `PULSAR_GITHUB_API` names for a test.
    pub fn here() -> Api {
        Api::at(&base::computer::variable("PULSAR_GITHUB_API").unwrap_or_else(|| "https://api.github.com".into()))
    }

    pub fn at(address: &str) -> Api {
        #[expect(deprecated, reason = "it has no post-quantum keys yet, and the library that has them needs the owner's yes")]
        let ring = rustls::crypto::ring::default_provider();
        let tls = TlsConfig::builder().unversioned_rustls_crypto_provider(Arc::new(ring)).build();
        let config = Agent::config_builder()
            .tls_config(tls)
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
        let (status, text) = self.text(&method, path, secret, body)?;
        let said: Value = serde_json::from_str(&text).unwrap_or_default();
        if (200..300).contains(&status) {
            return Ok(said);
        }
        let why = said["message"].as_str().map(|why| format!(": {}", base::text::cut(why, 160))).unwrap_or_default();
        let fault = Fault::new(format!("GitHub answered {status} to {method} {path}{why}"));
        Err(if status >= 500 { Missed::Unknown(fault) } else { Missed::Refused(fault) })
    }

    /// The text of a log. GitHub keeps it on another host, and the token does not go there.
    pub(crate) fn log(&self, path: &str, secret: &str) -> Result<String> {
        let (status, text) = self.text(&Method::GET, path, secret, None)?;
        if (200..300).contains(&status) { Ok(text) } else { fail(format!("GitHub answered {status} to GET {path}")) }
    }

    fn text(&self, method: &Method, path: &str, secret: &str, body: Option<&Value>) -> Result<(u16, String), Missed> {
        let request = Request::builder()
            .method(method.clone())
            .uri(format!("{}{path}", self.address))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("Authorization", format!("Bearer {secret}"))
            .body(body.map(Value::to_string).unwrap_or_default())
            .map_err(|_| Missed::Refused(Fault::new(format!("{method} {path} is no call to GitHub"))))?; // the error could name a header
        let silent = |error: ureq::Error| Missed::Unknown(Fault::new(format!("GitHub could not be reached: {error}")));
        let mut answer = self.agent.run(request).map_err(silent)?;
        let text = answer.body_mut().with_config().limit(LOG_BYTES).lossy_utf8(true).read_to_string().map_err(silent)?;
        Ok((answer.status().as_u16(), text))
    }
}
