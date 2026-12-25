//! One question of an interview. The person is in the conversation, so it is shorter than a question on an issue, and it always
//! recommends an answer.
use base::text::cut;
use github::ask::{Choice, Kind, OPTION_CHARS, OPTIONS_MOST, title_faults};
use github::writing::{count_ends, is_one_line};
use guard::writing::WORDS_MOST;
use serde::{Deserialize, Serialize};

const WHY_CHARS: usize = 220;

/// As the coding agent writes it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asked {
    kind: Kind,
    title: String,
    #[serde(default)]
    why: Option<String>,
    #[serde(default)]
    options: Option<Vec<String>>,
    #[serde(default)]
    best: Option<usize>,
}

/// As the record and the page have it. [`Asked::check`] makes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    kind: Kind,
    title: String,
    why: String,
    /// The effect of each is empty: the person can ask.
    options: Vec<Choice>,
    /// The recommended answer, counted from 0.
    best: usize,
}

impl Asked {
    /// The question, or all that is wrong with it.
    pub fn check(self) -> Result<Question, Vec<String>> {
        let (title, why) = (self.title.trim(), self.why.as_deref().unwrap_or("").trim());
        let mut faults = title_faults(title);
        let is_short = is_one_line(why, WHY_CHARS) && why.split_whitespace().count() <= WORDS_MOST;
        if !why.is_empty() && (!is_short || count_ends(why) > 1 || why.contains('?')) {
            faults.push(format!("`why` is one sentence of {WORDS_MOST} words at most, and no second question"));
        }
        let given: Vec<String> = self.options.unwrap_or_default().iter().map(|option| option.trim().to_string()).collect();
        match self.kind {
            Kind::YesNo if !given.is_empty() => faults.push("a yes-no question has no options".into()),
            Kind::Text if given.len() > 1 => faults.push("a text question has one suggested answer at most".into()),
            Kind::Choice if !(2..=OPTIONS_MOST).contains(&given.len()) => {
                faults.push(format!("a choice has 2 to {OPTIONS_MOST} options, not {}", given.len()));
            }
            _ => {}
        }
        if let Some(long) = given.iter().find(|option| !is_one_line(option, OPTION_CHARS)) {
            faults.push(format!("each option is one line of {OPTION_CHARS} characters at most, not \"{}\"", cut(long, 60)));
        }
        let mut each: Vec<String> = given.iter().map(|option| option.to_lowercase()).collect();
        each.sort();
        each.dedup();
        if each.len() != given.len() {
            faults.push("two options are the same".into());
        }
        let options = if self.kind == Kind::YesNo { vec!["Yes".to_string(), "No".to_string()] } else { given };
        match self.best {
            Some(best) if best < options.len() && faults.is_empty() => {
                let options = options.into_iter().map(|text| Choice { text, effect: String::new() }).collect();
                return Ok(Question { kind: self.kind, title: title.into(), why: why.into(), options, best });
            }
            Some(best) if best < options.len() => {}
            _ => faults.push(
                "recommend an answer: `best` is its number, counted from 0. For `text`, `options` holds the one that you suggest".into(),
            ),
        }
        Err(faults)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn a_question_is_short_and_recommends_an_answer() {
        let faults = |more: Value| {
            let mut ask =
                json!({"kind": "choice", "title": "Who uses it first?", "why": "It decides the form.", "options": ["A", "B"], "best": 1});
            ask.as_object_mut().expect("a table").extend(more.as_object().expect("a table").clone());
            serde_json::from_value::<Asked>(ask)
                .map_or_else(|error| error.to_string(), |ask| ask.check().err().unwrap_or_default().join("; "))
        };
        for fine in [
            json!({}),
            json!({"why": ""}),
            json!({"why": null}),
            json!({"kind": "yes-no", "options": []}),
            json!({"kind": "text", "options": ["CSV"], "best": 0}),
        ] {
            assert_eq!(faults(fine.clone()), "", "{fine}");
        }
        for (wrong, named) in [
            (json!({"more": 1}), "unknown field"),
            (json!({"kind": "list"}), "unknown variant"),
            (json!({"title": "Who? And why?"}), "one question mark"),
            (json!({"why": "One. Two."}), "one sentence"),
            (json!({"options": ["A"]}), "2 to 4 options"),
            (json!({"options": ["A", "a"]}), "the same"),
            (json!({"options": ["A", "x".repeat(81)]}), "80 characters"),
            (json!({"best": null}), "recommend an answer"),
            (json!({"best": 2}), "recommend an answer"),
            (json!({"best": -1}), "invalid value"),
            (json!({"kind": "yes-no"}), "no options"),
            (json!({"kind": "text", "options": [], "best": 0}), "recommend an answer"),
        ] {
            assert!(faults(wrong.clone()).contains(named), "{wrong}: {}", faults(wrong.clone()));
        }
    }
}
