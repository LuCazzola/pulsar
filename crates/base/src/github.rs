//! What GitHub answers, through the `gh` of the person.
use std::path::Path;
use std::process::Command;

use serde_json::Value;

use crate::programs::{ASK, Said, command, end_of};
use crate::{Fault, Result, fail};

/// `gh api` with these words after it. Without a folder, no repository leads it: the path says what is meant.
pub fn gh(folder: Option<&Path>, words: &[&str]) -> Command {
    command("gh", &[&["api"], words].concat(), folder)
}

/// What a `gh` that is built ended with. A call that failed is a fault, in its own words.
pub fn answered(said: Said) -> Result<Said> {
    if said.ok {
        return Ok(said);
    }
    fail(if said.err.is_empty() { said.text() } else { said.err })
}

/// The answer to one question. In `path`, `{owner}/{repo}` is the repository of the folder.
pub fn ask(folder: &Path, path: &str) -> Result<Value> {
    read(end_of(gh(Some(folder), &["-X", "GET", path]), Some(ASK)), path)
}

/// The account of the person's own `gh`, 0 when GitHub did not say.
pub fn me(folder: &Path) -> u64 {
    ask(folder, "user").ok().and_then(|user| user["id"].as_u64()).unwrap_or(0)
}

/// One page of a list, and what to add to `path` for the next one, None at the end. It is for the lists that GitHub pages by a
/// cursor: they take no notice of `page`, and would give the newest entries again.
pub fn page(folder: &Path, path: &str) -> Page {
    let mut said = end_of(gh(Some(folder), &["-X", "GET", "--include", path]), Some(ASK));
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

/// One page, and what leads to the next one: see [`page`].
type Page = Result<(Value, Option<String>)>;
/// Gives one page, and gets what the page before said of the next.
type Ask<'a> = Box<dyn Fn(Option<&str>) -> Page + 'a>;

/// The pages of a list that GitHub pages by a cursor. It asks for a page only when somebody takes it. It ends after
/// [`PAGES_MOST`] pages, and [`Pages::is_whole`] says whether that was the end.
pub struct Pages<'a> {
    ask: Ask<'a>,
    left: usize,
    next: Next,
}

enum Next {
    First,
    After(String),
    Nothing,
}

/// Of 100 entries each.
const PAGES_MOST: usize = 10;

/// GitHub's record of who changed a branch, the newest change first. `repository` can be `{owner}/{repo}`, and `only` is a filter
/// of GitHub such as `&activity_type=push`, or empty.
pub fn record<'a>(folder: &'a Path, repository: &str, branch: &str, only: &str) -> Pages<'a> {
    let path = format!("repos/{repository}/activity?ref=refs/heads/{}{only}&per_page=100", in_address(branch));
    Pages::of(move |after| page(folder, &after.map_or_else(|| path.clone(), |after| format!("{path}&{after}"))))
}

impl<'a> Pages<'a> {
    pub fn of(ask: impl Fn(Option<&str>) -> Page + 'a) -> Pages<'a> {
        Pages { ask: Box::new(ask), left: PAGES_MOST, next: Next::First }
    }

    /// Whether GitHub has nothing older than what was taken.
    pub fn is_whole(&self) -> bool {
        matches!(self.next, Next::Nothing)
    }
}

impl Iterator for Pages<'_> {
    type Item = Result<Vec<Value>>;

    fn next(&mut self) -> Option<Self::Item> {
        self.left = self.left.checked_sub(1)?;
        let after = match &self.next {
            Next::First => None,
            Next::After(cursor) => Some(cursor.as_str()),
            Next::Nothing => return None,
        };
        let page = (self.ask)(after).and_then(|(page, more)| match page {
            Value::Array(entries) => Ok((entries, more)),
            _ => fail("GitHub's answer is no list"),
        });
        match page {
            Ok((entries, more)) => {
                self.next = more.map_or(Next::Nothing, Next::After);
                Some(Ok(entries))
            }
            Err(fault) => {
                self.left = 0; // nothing after a page that is missing
                Some(Err(fault))
            }
        }
    }
}

/// A branch in the address of a question. With a sign such as `&` as it is, GitHub would answer about another branch.
pub fn in_address(branch: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte);
    branch.bytes().map(|byte| if plain(byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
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
    let mut call = gh(Some(folder), &["-X", "POST", path]);
    for (name, value) in fields {
        call.args(["-f", &format!("{name}={value}")]);
    }
    read(end_of(call, Some(ASK)), path)
}

/// What `gh api` said, as a value.
pub fn read(said: Said, path: &str) -> Result<Value> {
    serde_json::from_slice(&answered(said)?.out).map_err(|_| Fault::new(format!("GitHub's answer to {path} is no JSON")))
}

/// Every page of a list.
pub fn all(folder: &Path, path: &str) -> Result<Vec<Value>> {
    pages(path, |page| ask(folder, page), |answer| answer)
}

/// Every page of a list that lies under `key` of the answer. Without the key nothing is known, so that is no empty list.
pub fn all_under(folder: &Path, path: &str, key: &str) -> Result<Vec<Value>> {
    pages(path, |page| ask(folder, page), under(key))
}

/// The list that lies under `key` of an answer, and no list at all without the key.
pub fn under(key: &str) -> impl Fn(Value) -> Value {
    move |mut answer| answer.get_mut(key).map(Value::take).unwrap_or_default()
}

/// Every page of a list that GitHub pages by number. `ask` gets one of them, and `list` takes the list out of its answer.
pub fn pages(path: &str, ask: impl Fn(&str) -> Result<Value>, list: impl Fn(Value) -> Value) -> Result<Vec<Value>> {
    let (mut out, and) = (Vec::new(), if path.contains('?') { '&' } else { '?' });
    for page in 1.. {
        let Value::Array(found) = list(ask(&format!("{path}{and}per_page=100&page={page}"))?) else {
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
    use serde_json::json;

    use super::*;

    #[test]
    fn pages_are_read_by_their_cursors_and_to_a_limit() {
        // Each page has its own cursor in it, and names the next one.
        let answer = |after: Option<&str>| {
            let at: usize = after.map_or(0, |after| after.parse().expect("a cursor of this test"));
            Ok((json!([at]), (at < 20).then(|| (at + 1).to_string())))
        };
        let mut pages = Pages::of(answer);
        let found: Vec<Vec<Value>> = pages.by_ref().map(|page| page.expect("a page")).collect();
        assert_eq!((json!(found), pages.is_whole()), (json!((0..PAGES_MOST).map(|at| [at]).collect::<Vec<_>>()), false));

        let mut pages = Pages::of(|after| Ok((json!([]), after.is_none().then(|| "x".into()))));
        assert_eq!((pages.by_ref().count(), pages.is_whole()), (2, true));
    }

    #[test]
    fn pages_end_at_one_that_is_missing() {
        for bad in [json!({"message": "x"}), Value::Null] {
            let mut pages = Pages::of(|after| Ok((if after.is_none() { json!([1]) } else { bad.clone() }, Some("x".into()))));
            let good: Vec<bool> = pages.by_ref().map(|page| page.is_ok()).collect();
            assert_eq!((good, pages.is_whole()), (vec![true, false], false), "{bad}");
        }
    }

    #[test]
    fn a_branch_with_signs_is_asked_for_by_its_name() {
        assert_eq!(in_address("release/1.0_a-b"), "release/1.0_a-b");
        assert_eq!(in_address("a&ref=x#%é"), "a%26ref%3Dx%23%25%C3%A9");
    }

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
