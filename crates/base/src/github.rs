//! What GitHub answers, through the `gh` of the person.
use std::path::Path;

use serde_json::Value;

use crate::programs::{ASK, Said, command, end_of};
use crate::{Fault, Result, fail};

/// The answer to one question. In `path`, `{owner}/{repo}` is the repository of the folder.
pub fn ask(folder: &Path, path: &str) -> Result<Value> {
    read(end_of(command("gh", &["api", "-X", "GET", path], Some(folder)), Some(ASK)), path)
}

/// One page of a list, and what to add to `path` for the next one, None at the end. It is for the lists that GitHub pages by a
/// cursor: they take no notice of `page`, and would give the newest entries again.
pub fn page(folder: &Path, path: &str) -> Result<(Value, Option<String>)> {
    let mut said = end_of(command("gh", &["api", "-X", "GET", "--include", path], Some(folder)), Some(ASK));
    let mut next = None;
    if said.ok {
        let strange = || Fault::new(format!("GitHub's answer to {path} does not say whether more follows"));
        let end = said.out.windows(4).position(|four| four == b"\r\n\r\n").ok_or_else(strange)?;
        let body = said.out.split_off(end + 4);
        next = cursor(&String::from_utf8_lossy(&said.out)).map_err(|()| strange())?;
        said.out = body;
    }
    Ok((read(said, path)?, next))
}

/// The cursor of the next page, as `after=...`, from the head of an answer. An error for a next page without a plain one.
fn cursor(head: &str) -> std::result::Result<Option<String>, ()> {
    let link = head.lines().filter_map(|line| line.split_once(": ")).find(|(name, _)| name.eq_ignore_ascii_case("link"));
    let Some(next) = link.and_then(|(_, links)| links.split(',').find(|link| link.contains("rel=\"next\""))) else { return Ok(None) };
    let address = next.trim().strip_prefix('<').and_then(|rest| rest.split_once('>')).ok_or(())?.0;
    let after = address.split(['?', '&']).find(|part| part.starts_with("after=")).ok_or(())?;
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~%=".contains(&byte);
    if after.bytes().all(plain) { Ok(Some(after.into())) } else { Err(()) }
}

/// Make something there from these fields, and give GitHub's answer.
pub fn make(folder: &Path, path: &str, fields: &[(&str, &str)]) -> Result<Value> {
    let mut gh = command("gh", &["api", "-X", "POST", path], Some(folder));
    for (name, value) in fields {
        gh.args(["-f", &format!("{name}={value}")]);
    }
    read(end_of(gh, Some(ASK)), path)
}

/// What `gh api` said, as a value.
pub fn read(said: Said, path: &str) -> Result<Value> {
    if !said.ok {
        return fail(if said.err.is_empty() { said.text() } else { said.err });
    }
    serde_json::from_slice(&said.out).map_err(|_| Fault::new(format!("GitHub's answer to {path} is no JSON")))
}

/// Every page of a list.
pub fn all(folder: &Path, path: &str) -> Result<Vec<Value>> {
    pages(folder, path, |answer| answer)
}

/// Every page of a list that lies under `key` of the answer. Without the key nothing is known, so that is no empty list.
pub fn all_under(folder: &Path, path: &str, key: &str) -> Result<Vec<Value>> {
    pages(folder, path, |mut answer| answer.get_mut(key).map(Value::take).unwrap_or_default())
}

fn pages(folder: &Path, path: &str, list: impl Fn(Value) -> Value) -> Result<Vec<Value>> {
    let (mut out, and) = (Vec::new(), if path.contains('?') { '&' } else { '?' });
    for page in 1.. {
        let Value::Array(found) = list(ask(folder, &format!("{path}{and}per_page=100&page={page}"))?) else {
            return fail(format!("GitHub's answer to {path} is no list"));
        };
        let last = found.len() < 100;
        out.extend(found);
        if last {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::cursor;

    #[test]
    fn the_next_page_is_the_one_that_github_names() {
        let at = |link: &str| cursor(&format!("HTTP/2.0 200 OK\nDate: x\r\n{link}\r\n"));
        assert_eq!(at("X: 1"), Ok(None));
        assert_eq!(at("Link: <https://x/a?per_page=2&after=Y3_-%3D>; rel=\"next\""), Ok(Some("after=Y3_-%3D".into())));
        let both = "link: <https://x/a?before=b&per_page=2>; rel=\"prev\", <https://x/a?after=c&per_page=2>; rel=\"next\"";
        assert_eq!(at(both), Ok(Some("after=c".into())));
        assert_eq!(at("Link: <https://x/a?before=b>; rel=\"prev\""), Ok(None));
        for strange in ["<https://x/a?page=2>", "https://x/a?after=c", "<https://x/a?after=c d>", "<https://x/a?after=c#x>"] {
            assert_eq!(at(&format!("Link: {strange}; rel=\"next\"")), Err(()), "{strange}");
        }
    }
}
