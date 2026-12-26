//! A file of a release, over HTTPS and with no token. Who asks holds its digest, and checks what came.
use std::io::Read;
use std::time::Duration;

use base::{Fault, Result, fail};
use ureq::Agent;

/// For the whole file, on a slow line.
const TIMEOUT: Duration = Duration::from_secs(600);
/// No program of pulsar is near it. More is not read.
const BYTES: u64 = 200_000_000;

/// The whole file at an address, or a fault. From an HTTPS address no redirect leads to a line that others can change.
pub fn file(address: &str) -> Result<Vec<u8>> {
    let config = Agent::config_builder()
        .tls_config(crate::api::tls())
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .https_only(address.starts_with("https://"))
        .user_agent("pulsar")
        .build();
    let mut answer = Agent::from(config).get(address).call().map_err(|error| Fault::new(format!("{address} did not come: {error}")))?;
    if !answer.status().is_success() {
        return fail(format!("{address} did not come: the answer is {}", answer.status().as_u16()));
    }
    let mut bytes = Vec::new();
    let read = answer.body_mut().as_reader().take(BYTES + 1).read_to_end(&mut bytes);
    read.map_err(|error| Fault::new(format!("{address} stopped in the middle: {error}")))?;
    if bytes.len() as u64 > BYTES {
        return fail(format!("{address} is larger than any program of pulsar"));
    }
    Ok(bytes)
}
