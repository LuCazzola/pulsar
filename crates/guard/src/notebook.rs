//! The notebook of an open question: the comments of its issue, as far as a guard needs them. The experiment stands there
//! before its numbers do.
use serde_json::Value;

use crate::pattern;
use crate::trust::{Account, Policy, Standing};
use crate::writing::is_header;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Experiment,
    Try {
        failed: bool,
    },
    /// The points of the one who tried to break the result.
    Points,
    Answer,
    /// A word of somebody who may answer here: the tries before it do not count any more.
    Person,
}

/// Failed tries, before a person is asked. `max_tries` of an agent sets another number.
const MAX_TRIES: usize = 3;

/// The entries in these comments, oldest first. Only an agent's own comment is one.
pub fn entries(comments: &[Value], policy: &Policy) -> Vec<Entry> {
    comments.iter().filter_map(|comment| entry(comment, policy)).collect()
}

fn entry(comment: &Value, policy: &Policy) -> Option<Entry> {
    let body = comment["body"].as_str().unwrap_or("");
    match policy.standing(&Account::of(&comment["user"]))? {
        Standing::Agents => {
            let found = pattern!(r"(?m)^### (Experiment|Try|Points against the result|Answer)\b(.*)$").captures(body)?;
            Some(match &found[1] {
                "Experiment" => Entry::Experiment,
                "Try" => Entry::Try { failed: found[2].contains("failed") },
                "Answer" => Entry::Answer,
                _ => Entry::Points,
            })
        }
        // A script of azimuth that the owner ran writes under the owner's login.
        Standing::Owner if is_header(body.trim_start()) || pattern!(r"^\s*(\*\*Verified:\*\*|Blocked by #\d)").is_match(body) => None,
        _ => Some(Entry::Person),
    }
}

/// Why no helper starts on this question now, or None.
pub fn why_no_work(book: &[Entry], most: Option<usize>) -> Option<String> {
    let since = book.iter().rposition(|entry| *entry == Entry::Person).map_or(0, |at| at + 1);
    let failed = book[since..].iter().filter(|entry| **entry == Entry::Try { failed: true }).count();
    if failed >= most.filter(|most| *most > 0).unwrap_or(MAX_TRIES) {
        let tries = if failed == 1 { "try" } else { "tries" };
        return Some(format!(
            "{failed} failed {tries} on this question. Write what you learned, and ask the person what to do next: `pulsar ask <n>`"
        ));
    }
    (!book.contains(&Entry::Experiment)).then(|| {
        "write the experiment into the notebook first: `pulsar notebook <n> --plan <file>`. The file has the headings Question, Known, \
         Experiment, Compared with, Yes when, No when. A rule that changes after the numbers are known is a new experiment"
            .into()
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_question_has_its_plan_first_and_a_person_after_three_failures() {
        let policy = Policy::new(Account::of(&json!({"login": "own", "id": 1, "type": "User"})), "x[bot]", [], None);
        let by = |login: &str, id: u64, kind: &str, body: &str| json!({"user": {"login": login, "id": id, "type": kind}, "body": body});
        let agent = |body: &str| by("x[bot]", 7, "Bot", &format!("**researcher** · x · y\n\n{body}"));
        let mut comments = vec![by("eve", 3, "User", "### Experiment 1"), by("own", 1, "User", "**x** · y · z\n\n### Try: failed")];
        assert_eq!(entries(&comments, &policy), []);
        assert!(why_no_work(&[], None).is_some_and(|why| why.contains("--plan")));
        comments.push(agent("### Experiment 1\n\nx"));
        assert_eq!(why_no_work(&entries(&comments, &policy), None), None);
        comments.extend(["### Try: failed", "### Try: failed", "### Try", "### Try: failed"].map(agent));
        assert!(why_no_work(&entries(&comments, &policy), None).is_some_and(|why| why.starts_with("3 failed tries")));
        assert_eq!(why_no_work(&entries(&comments, &policy), Some(4)), None);
        comments.push(by("own", 1, "User", "Go on."));
        assert_eq!(why_no_work(&entries(&comments, &policy), None), None);
        comments.push(agent("### Points against the result\n\n- 5 runs"));
        assert_eq!(entries(&comments, &policy).last(), Some(&Entry::Points));
    }
}
