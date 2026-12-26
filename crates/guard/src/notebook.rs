//! The notebook of an open question: the comments of its issue, as far as a guard needs them. The experiment stands there
//! before its numbers do.
use serde_json::Value;

use crate::pattern;
use crate::trust::{Account, Policy, Standing};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Experiment,
    Try {
        failed: bool,
    },
    /// The tries of a loop on one number.
    Loop,
    /// The points of the one who tried to break the result.
    Points,
    Answer,
    /// A word of somebody who may answer here: the tries before it do not count any more.
    Person,
}

/// Failed tries, before a person is asked. `max_tries` of an agent sets another number.
const MAX_TRIES: usize = 3;
/// The headings of a plan.
pub const PARTS: [&str; 6] = ["Question", "Known", "Experiment", "Compared with", "Yes when", "No when"];

impl Entry {
    /// The entry that a text is, by its heading.
    pub fn in_text(text: &str) -> Option<Entry> {
        let found = pattern!(r"(?m)^### (Experiment|Try|Loop tries|Points against the result|Answer)\b(.*)$").captures(text)?;
        Some(match &found[1] {
            "Experiment" => Entry::Experiment,
            "Try" => Entry::Try { failed: found[2].contains("failed") },
            "Answer" => Entry::Answer,
            "Loop tries" => Entry::Loop,
            _ => Entry::Points,
        })
    }

    /// The entry that a comment is, by its author first.
    pub fn of(who: &Account, text: &str, policy: &Policy) -> Option<Entry> {
        match policy.standing(who)? {
            Standing::Agents => Entry::in_text(text),
            _ => (!policy.is_record(who, text)).then_some(Entry::Person),
        }
    }
}

/// The entries in these comments, oldest first. Only an agent's own comment is one.
pub fn entries(comments: &[Value], policy: &Policy) -> Vec<Entry> {
    comments
        .iter()
        .filter_map(|comment| Entry::of(&Account::of(&comment["user"]), comment["body"].as_str().unwrap_or(""), policy))
        .collect()
}

/// How many tries failed since a person last said something, and how many more can.
pub fn tries(book: &[Entry], most: Option<usize>) -> (usize, usize) {
    let since = book.iter().rposition(|entry| *entry == Entry::Person).map_or(0, |at| at + 1);
    let failed = book[since..].iter().filter(|entry| **entry == Entry::Try { failed: true }).count();
    (failed, most.filter(|most| *most > 0).unwrap_or(MAX_TRIES).saturating_sub(failed))
}

/// Why no helper starts on this question now, or None.
pub fn why_no_work(book: &[Entry], most: Option<usize>) -> Option<String> {
    let (failed, left) = tries(book, most);
    if left == 0 {
        let tries = if failed == 1 { "try" } else { "tries" };
        return Some(format!(
            "{failed} failed {tries} on this question. Write what you learned, and ask the person what to do next: `pulsar ask <n>`"
        ));
    }
    (!book.contains(&Entry::Experiment)).then(how)
}

/// How the experiment of a question comes into its notebook.
pub fn how() -> String {
    format!(
        "write the experiment into the notebook first: `pulsar notebook <n> --plan <file>`. The file has the headings {}. A rule that \
         changes after the numbers are known is a new experiment",
        PARTS.join(", ")
    )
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
        comments.push(by("eve", 3, "User", "Go on."));
        assert_eq!(tries(&entries(&comments, &policy), None), (3, 0), "a stranger's word changes no count");
        comments.push(by("own", 1, "User", "Go on."));
        assert_eq!(why_no_work(&entries(&comments, &policy), None), None);
        comments.push(agent("### Loop tries\n\n| 1 | crashed |"));
        assert_eq!(entries(&comments, &policy).last(), Some(&Entry::Loop));
        assert_eq!(tries(&entries(&comments, &policy), None), (0, 3), "a try of a loop is no try of the question");
        comments.push(agent("### Points against the result\n\n- 5 runs"));
        assert_eq!(entries(&comments, &policy).last(), Some(&Entry::Points));
    }
}
