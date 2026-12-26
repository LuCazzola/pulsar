//! How strict the work is: three values that a constellation has, and that a milestone may set otherwise under
//! `## How to work`. This reads them, and what a task and a verdict say about them.
use std::collections::BTreeMap;

use crate::pattern;

/// One of the values. The first word of `values` is the usual one.
#[derive(Debug, PartialEq, Eq)]
pub struct Rule {
    /// In a constellation's file, and for `pulsar set`.
    pub key: &'static str,
    /// In a milestone's text and in a prompt.
    pub name: &'static str,
    pub values: [&'static str; 2],
}

pub const FINISH: Rule = Rule { key: "finish_line", name: "Finish line", values: ["closed", "open"] };
pub const SIZE: Rule = Rule { key: "task_size", name: "Task size", values: ["large", "small"] };
pub const SECURITY: Rule = Rule { key: "security", name: "Security", values: ["listed", "open"] };
pub const RULES: [Rule; 3] = [FINISH, SIZE, SECURITY];

/// What one place sets, by the key of each rule.
pub type Chosen = BTreeMap<String, String>;

impl Rule {
    /// The value that `word` names.
    pub fn value(&self, word: &str) -> Option<&'static str> {
        self.values.into_iter().find(|value| value.eq_ignore_ascii_case(word))
    }

    /// The right ones, for a refusal.
    pub fn right(&self) -> String {
        self.values.map(|value| format!("`{value}`")).join(" or ")
    }

    /// The value that holds, and who set it: the milestone, else the constellation, else pulsar.
    pub fn holds(&self, milestone: &Chosen, constellation: &Chosen) -> (&'static str, &'static str) {
        let of = |chosen: &Chosen| chosen.get(self.key).and_then(|word| self.value(word));
        of(milestone)
            .map(|value| (value, "the milestone"))
            .or_else(|| of(constellation).map(|value| (value, "the constellation")))
            .unwrap_or((self.values[0], "pulsar"))
    }
}

/// The lines of one `## <name>` section.
fn section<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    let mut inside = false;
    text.lines().filter(move |line| {
        if let Some(head) = line.strip_prefix("## ") {
            inside = head.trim().eq_ignore_ascii_case(name);
            return false;
        }
        inside
    })
}

/// A line without markup, with single spaces and in small letters, so that the same words compare.
fn bare(line: &str) -> String {
    let plain: String = line.chars().filter(|sign| !['*', '_', '`'].contains(sign)).collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// What a milestone's text sets: lines such as `- Finish line: closed. A reason can follow.` A value that is none of the
/// rule's is a fault, which names the right ones.
pub fn of_milestone(text: &str) -> Result<Chosen, String> {
    let mut chosen = Chosen::new();
    for line in section(text, "How to work") {
        let line = bare(line);
        let item = line.trim_start_matches(['-', ' ']);
        let Some((name, value)) = item.split_once(':') else { continue };
        let Some(rule) = RULES.iter().find(|rule| rule.name.eq_ignore_ascii_case(name.trim())) else { continue };
        let word = value.trim().split(|sign: char| !sign.is_ascii_alphanumeric()).next().unwrap_or("");
        let Some(value) = rule.value(word) else { return Err(format!("`{}:` is {}, not `{word}`", rule.name, rule.right())) };
        if chosen.insert(rule.key.into(), value.into()).is_some_and(|other| other != value) {
            return Err(format!("`{}:` is there twice with two values: keep one", rule.name));
        }
    }
    Ok(chosen)
}

/// What a milestone sets, and nothing when an app made it: only the person makes milestones. `kind` and `login`: of its
/// creator, "" when GitHub did not say.
pub fn set_by(kind: &str, login: &str, text: &str) -> Result<Chosen, String> {
    if kind == "Bot" || login.ends_with("[bot]") {
        return Ok(Chosen::new());
    }
    of_milestone(&text.replace("\r\n", "\n"))
}

/// The items of a list, each with the lines that go on below it.
fn items<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut open = false;
    for line in lines {
        if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            found.push(item.into());
            open = true;
        } else if open && line.starts_with(' ') && !line.trim().is_empty() {
            if let Some(last) = found.last_mut() {
                last.push(' ');
                last.push_str(line.trim());
            }
        } else {
            open = false;
        }
    }
    found
}

/// Whether the words name the start of one of the lines: at least three words of it, or all of a shorter one.
fn starts_one(words: &str, lines: &[String]) -> bool {
    let words = bare(words.trim().trim_matches(['"', '\'', '.', '…']));
    let count = words.split(' ').filter(|word| !word.is_empty()).count();
    count > 0
        && lines.iter().map(|line| bare(line)).any(|line| {
            line.strip_prefix(&words).is_some_and(|rest| {
                let whole = rest.chars().next().is_none_or(|next| !next.is_alphanumeric());
                whole && (count >= 3 || rest.trim_matches(['.', ' ']).is_empty())
            })
        })
}

/// Whether the task has a line `Proves: <first words>` of a "Done when" line that the milestone's text has.
pub fn proves(body: &str, milestone: &str) -> bool {
    let done = items(section(milestone, "Done when"));
    body.lines()
        .filter_map(|line| pattern!(r"(?i)^[\s>-]*\*{0,2}Proves:\*{0,2}\s*(.+)$").captures(line))
        .any(|found| starts_one(&found[1], &done))
}

fn attack_heading() -> &'static regex::Regex {
    pattern!(r"(?i)^(#+ *|(?:[-*] +)?\*\*)Attack cases\b")
}

/// Whether the task has the heading or the bold words "Attack cases".
pub fn has_attacks(body: &str) -> bool {
    body.lines().any(|line| attack_heading().is_match(line))
}

/// The numbers of the list under "Attack cases": what the work must refuse. Sentences can stand in front of the list, up
/// to the next heading. Behind bold words in a list item, the next item ends the part too.
pub fn attack_numbers(body: &str) -> Vec<u64> {
    let mut lines = body.lines().skip_while(|line| !attack_heading().is_match(line));
    let under_a_heading = lines.next().is_some_and(|line| line.starts_with('#'));
    let mut found = Vec::new();
    for line in lines {
        let ends_the_part =
            line.starts_with('#') || line.starts_with("**") || !under_a_heading && (line.starts_with("- ") || line.starts_with("* "));
        let ends_the_list = !found.is_empty() && !line.trim().is_empty() && !line.starts_with(' ');
        if let Some(number) = pattern!(r"^\s*([0-9]{1,3})[.)]\s+\S").captures(line).and_then(|found| found[1].parse().ok()) {
            found.push(number);
        } else if ends_the_part || ends_the_list {
            break;
        }
    }
    found
}

/// Whether a verdict names what fails, in a line `Fails: <n>` (or `<n>, <m>`), `Fails: check <first words>` or
/// `Fails: the last release refused <what>`.
pub fn names_a_failure(verdict: &str, body: &str) -> bool {
    let numbers = attack_numbers(body);
    let checks = items(
        body.lines()
            .skip_while(|line| !pattern!(r"(?i)^(#+ *|\*\*)Acceptance checks\b").is_match(line))
            .skip(1)
            .take_while(|line| !line.starts_with('#')),
    );
    verdict.lines().filter_map(|line| pattern!(r"(?i)^[\s>-]*\*{0,2}Fails:\*{0,2}\s*(.+)$").captures(line)).any(|found| {
        let what = found[1].trim().trim_end_matches('.');
        // One number or a list of them, and then nothing, or other words after `.` or `:`.
        let listed = pattern!(r"(?i)^(\d+(?:(?:\s*,\s*and\s+|\s*,\s*|\s+and\s+)\d+)*)(?:\s*$|[.:]\s)").captures(what);
        if let Some(listed) = listed {
            let mut named = listed[1].split(|one: char| !one.is_ascii_digit()).filter(|one| !one.is_empty());
            return named.all(|one| one.parse().is_ok_and(|number| numbers.contains(&number)));
        }
        let lower = what.to_lowercase();
        if let Some(words) = lower.strip_prefix("check ") {
            return starts_one(words, &checks);
        }
        lower.strip_prefix("the last release refused ").is_some_and(|rest| !rest.trim().is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MILESTONE: &str = "Text.\n\n## Done when\n- `app export` writes a CSV\n  file with a head.\n- It is fast.\n\n## How to work\n\n- **Finish line:** open. It grows.\n- Task size: small\n";

    #[test]
    fn a_milestone_sets_values_and_a_wrong_one_names_the_right_ones() {
        let chosen = of_milestone(MILESTONE).expect("fine");
        assert_eq!(FINISH.holds(&chosen, &Chosen::new()), ("open", "the milestone"));
        assert_eq!(SECURITY.holds(&chosen, &Chosen::new()), ("listed", "pulsar"));
        let own = Chosen::from([("security".into(), "open".into())]);
        assert_eq!(SECURITY.holds(&chosen, &own), ("open", "the constellation"));
        assert_eq!(of_milestone("No such part.\n- Finish line: open"), Ok(Chosen::new()));
        let wrong = of_milestone("## How to work\n- Finish line: ajar").expect_err("no value");
        assert!(wrong.contains("`closed` or `open`"), "{wrong}");
    }

    #[test]
    fn a_line_proves_only_what_the_milestone_says() {
        for (body, fine) in [
            ("Proves: app export writes a CSV file", true),
            ("**Proves:** `app export` writes", true),
            ("- Proves: It is fast.", true),
            ("Proves: app export", false),
            ("Proves: app imports a CSV", false),
            ("Proves: It is", false),
            ("It proves app export writes a CSV", false),
        ] {
            assert_eq!(proves(body, MILESTONE), fine, "{body}");
        }
    }

    #[test]
    fn a_verdict_names_a_line_that_is_there() {
        let body = "## Acceptance checks\n\n- it opens the list\n- **Attack cases:**\n  1. no write\n  2. no read\n\n**Reach goal:** x";
        assert!(has_attacks(body));
        assert_eq!(attack_numbers(body), [1, 2]);
        for (verdict, fine) in [
            ("Bad.\nFails: 2", true),
            ("Fails: 3", false),
            ("Fails: check it opens the list", true),
            ("Fails: check it closes the list", false),
            ("Fails: the last release refused a `..` path", true),
            ("It fails on 2.", false),
        ] {
            assert_eq!(names_a_failure(verdict, body), fine, "{verdict}");
        }
        let three = "**Attack cases:**\n1. a\n2. b\n3. c";
        for what in ["1, 2", "1 and 3", "1, 2 and 3", "1, 2, and 3", "2. A read passes", "2: a read passes"] {
            assert!(names_a_failure(&format!("Fails: {what}"), three), "{what}");
        }
        for what in ["7", "1, 7", "1 and 7", "2 of 5 cases", "2.5", "1, 2 of them", "nothing"] {
            assert!(!names_a_failure(&format!("Fails: {what}"), three), "{what}");
        }
        let three = "**Attack cases:**\n1. a\n2. b\n3. c";
        for what in ["1, 2", "1 and 3", "1, 2 and 3", "1, 2, and 3", "2. A read passes", "2: a read passes"] {
            assert!(names_a_failure(&format!("Fails: {what}"), three), "{what}");
        }
        for what in ["7", "1, 7", "1 and 7", "2 of 5 cases", "2.5", "1, 2 of them", "nothing"] {
            assert!(!names_a_failure(&format!("Fails: {what}"), three), "{what}");
        }
        assert!(has_attacks("## Attack cases\n\nx") && !has_attacks("Attack cases are listed."));
        assert!(attack_numbers("## Attack cases\n\nA write is refused.\n").is_empty());
        let after_a_sentence = "## Attack cases\n\nEach of these is refused:\n\n1. a write\n2. a read\n\n## More\n\n3. other";
        assert_eq!(attack_numbers(after_a_sentence), [1, 2]);
        assert_eq!(attack_numbers("**Attack cases:**\nEach is refused:\n1. a write"), [1]);
        // A list of another part is none.
        for body in
            ["## Attack cases\n\nText.\n\n## Steps\n1. x", "- **Attack cases:** x\n- other\n1. x", "**Attack cases:**\n**Steps:**\n1. x"]
        {
            assert!(attack_numbers(body).is_empty(), "{body}");
        }
    }
}
