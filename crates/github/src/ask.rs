//! A question to a person has a shape that software checks: one short question, its context, and answers that say what
//! follows from them. A person answers it from the control page alone.
use std::path::Path;
use std::sync::LazyLock;

use base::programs::{command, end_of};
use base::text::{ascii_json, cut, hex, last_line, pattern, plain_text};
use base::{Fault, Result, fail, files};
use guard::writing::{WORDS_MOST, count};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::asking::{self, SCRATCH};
use crate::blocks;
use crate::data::{Comment, Issue, Label};
use crate::labels::Labels;
use crate::records::signed;
use crate::writers::comments_of;
use crate::writing::{self, is_one_line};
use crate::{Asks, Gh, Policy, Session};

mod matter;
mod round;

pub use matter::{Matter, matter};

/// What the runner answers to `calls` when it sends a message of its own.
pub const MESSAGES: &str = "messages";
const TITLE_CHARS: usize = 160;
pub const OPTION_CHARS: usize = 80;
const EFFECT_CHARS: usize = 260;
const PARAGRAPH_CHARS: usize = 900;
pub const OPTIONS_MOST: usize = 4;
pub(crate) const PARAGRAPHS_MOST: usize = 4;
pub(crate) const CONTEXT_WORDS: std::ops::RangeInclusive<usize> = 40..=120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    YesNo,
    Choice,
    Text,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub text: String,
    /// What follows from it.
    pub effect: String,
}

/// A question as its block in the comment has it. The control page reads the same form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    kind: Kind,
    title: String,
    context: Vec<String>,
    options: Vec<Choice>,
    /// The recommended answer, counted from 0.
    best: Option<usize>,
    /// What `pulsar show` showed with the same task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    media: Option<String>,
}

/// What a session typed.
pub struct Draft {
    pub title: String,
    pub kind: Kind,
    /// Each answer, and the texts that say what follows from it: exactly one is right.
    pub options: Vec<(String, Vec<String>)>,
    /// Counted from 1.
    pub best: Option<usize>,
    pub context: String,
}

impl Draft {
    /// The question, or all that is wrong with it.
    fn check(self) -> Result<Question> {
        static MARKUP: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\s*([-*+] |#|>|\||```|\d+[.)] )"));
        static EMPTY: LazyLock<Regex> = LazyLock::new(|| pattern(r"\n\s*\n"));
        let mut found = Vec::new();
        for (text, effects) in self.options.iter().filter(|(_, effects)| effects.len() > 1) {
            found.push(format!("\"{text}\" takes one text, what follows from it, and not {}. Put each text in quotes", effects.len()));
        }
        let parts: Vec<&str> = EMPTY.split(self.context.trim()).filter(|part| !part.trim().is_empty()).collect();
        let options = self
            .options
            .into_iter()
            .map(|(text, effects)| Choice { text: text.trim().into(), effect: plain_text(effects.first().map_or("", String::as_str)) });
        let question = Question {
            kind: self.kind,
            title: self.title.trim().into(),
            context: parts.iter().map(|part| plain_text(part)).collect(),
            options: options.collect(),
            best: self.best.map(|best| best.wrapping_sub(1)), // 0 becomes a number that no answer has
            media: None,
        };
        found.extend(question.faults());
        if parts.iter().flat_map(|part| part.lines()).any(|line| MARKUP.is_match(line)) {
            found.push("the context is paragraphs of plain text: no list, no heading, no table, no code block".into());
        }
        found.extend(count(&self.context).faults);
        if !found.is_empty() {
            let all: String = found.iter().map(|fault| format!("\n- {fault}")).collect();
            return fail(format!("nothing was asked. A person must be able to answer from the page alone, with one tap:{all}"));
        }
        let words = question.options.iter().flat_map(|option| [&option.text, &option.effect]).chain(&question.context);
        writing::calls_nobody(&words.chain([&question.title]).map(String::as_str).collect::<Vec<_>>().join(" "))?;
        Ok(question)
    }
}

impl Question {
    /// What is wrong with it, one line each.
    fn faults(&self) -> Vec<String> {
        let mut out = title_faults(&self.title);
        let words: usize = self.context.iter().map(|part| part.split_whitespace().count()).sum();
        if self.context.is_empty() {
            out.push("the context is missing: say what you try to do, what you found or tried, and what happens until the answer".into());
        } else if !CONTEXT_WORDS.contains(&words) || self.context.len() > PARAGRAPHS_MOST {
            let (least, most) = (CONTEXT_WORDS.start(), CONTEXT_WORDS.end());
            out.push(format!(
                "the context has {words} words in {} paragraphs: write {least} to {most} words, in 1 to {PARAGRAPHS_MOST} paragraphs",
                self.context.len()
            ));
        }
        if !self.context.iter().all(|part| is_one_line(part, PARAGRAPH_CHARS)) {
            out.push(format!("each paragraph of the context has {PARAGRAPH_CHARS} characters at most"));
        }
        let texts: Vec<&str> = self.options.iter().map(|option| option.text.as_str()).collect();
        match self.kind {
            Kind::Text if !texts.is_empty() => out.push("a text question has no options".into()),
            Kind::YesNo if texts != ["Yes", "No"] => out.push("a yes-no question has the two answers Yes and No".into()),
            Kind::Choice if !(2..=OPTIONS_MOST).contains(&texts.len()) => {
                out.push(format!("a choice has 2 to {OPTIONS_MOST} options, not {}", texts.len()));
            }
            _ => {}
        }
        for Choice { text, effect } in &self.options {
            if !is_one_line(text, OPTION_CHARS) {
                out.push(format!("each option is one line of {OPTION_CHARS} characters at most"));
            }
            if effect.is_empty() {
                out.push(format!("the option \"{text}\" has no effect: say what follows from it"));
            } else if !is_one_line(effect, EFFECT_CHARS) || writing::count_ends(effect) > 2 {
                out.push(format!("the effect of \"{text}\" is one or two sentences, {EFFECT_CHARS} characters at most"));
            }
        }
        let mut each: Vec<String> = texts.iter().map(|text| text.to_lowercase()).collect();
        each.sort();
        each.dedup();
        if each.len() != texts.len() {
            out.push("two options are the same".into());
        }
        if self.best.is_some_and(|best| best >= texts.len()) {
            out.push("the recommended answer is not one of the answers".into());
        }
        out
    }

    /// A question without a form, which a person answers in their own words. Its texts are cut to what a question may have.
    pub(crate) fn free(title: &str, context: Vec<String>) -> Question {
        let title = cut(&plain_text(title), TITLE_CHARS);
        Question { kind: Kind::Text, title, context, options: Vec::new(), best: None, media: None }
    }

    /// The question in this comment, None when it has none in the right form.
    pub(crate) fn of(comment: &Comment) -> Option<Question> {
        let mut question = blocks::read::<Question>(blocks::ASK, comment.text()).filter(|question| question.faults().is_empty())?;
        question.media.take_if(|media| media.is_empty());
        Some(question)
    }

    /// A hash of what it says. The page sends it with the answer, so an answer never goes to other words. Both programs make the same.
    pub fn sum(&self) -> String {
        let said = ascii_json(&(&self.title, &self.context, &self.options));
        let sum = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, said.as_bytes());
        hex(sum.as_ref())
    }

    /// As a person reads it on GitHub, and the block. It names the owner, so GitHub sends a notice, unless pulsar sends a
    /// message of its own. An assignment would make the issue the owner's work, which no agent takes.
    fn text(&self, owner: Option<&str>) -> String {
        let option = |(at, option): (usize, &Choice)| {
            let best = if self.best == Some(at) { " (recommended)" } else { "" };
            format!("{}. **{}**{best}: {}", at + 1, option.text, option.effect)
        };
        let mut parts = vec![format!("**{}**", self.title)];
        parts.extend(self.context.iter().cloned());
        if !self.options.is_empty() {
            parts.push(self.options.iter().enumerate().map(option).collect::<Vec<_>>().join("\n"));
        }
        let call = owner.map_or_else(String::new, |owner| format!("@{owner}: "));
        parts.push(format!("{call}Answer on the control page, or in a comment here."));
        parts.push(blocks::write(blocks::ASK, self));
        parts.join("\n\n")
    }
}

/// What is wrong with the question itself, one line each.
pub fn title_faults(title: &str) -> Vec<String> {
    // "Does this look right?" asks for no decision.
    static VAGUE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?i)^(does|do|is|are) (this|that|it|these|those|everything|all)( \w+)? (look |seem |sound )?(right|good|ok|okay|fine|correct|acceptable)( to you| now)?\?$",
        )
    });
    if !is_one_line(title, TITLE_CHARS) {
        return vec![format!("the question is one line of {TITLE_CHARS} characters at most")];
    }
    let (mut out, words) = (Vec::new(), title.split_whitespace().count());
    if !title.ends_with('?') || title.matches('?').count() != 1 {
        out.push("ask one question, and end it with one question mark".into());
    }
    if VAGUE.is_match(title) {
        out.push("the question names no decision: say what the person chooses".into());
    }
    if words > WORDS_MOST {
        out.push(format!("the question has {words} words, {WORDS_MOST} at most: the rest goes in the context"));
    }
    out
}

/// The question on an issue that no person answered yet. Only the agents' own comments ask: a block that a stranger wrote is
/// no question.
fn open_question(comments: &[Comment], policy: &Policy) -> Option<Question> {
    let mut open = None;
    for comment in comments {
        if policy.is_record(comment) {
            open = Question::of(comment).or(open); // a later record does not take a question away
        } else if policy.may_answer(comment.user.as_ref()) && !blocks::is_persons_question(comment, policy) {
            open = None;
        }
    }
    open
}

/// Whether the question has to call the owner itself. Only the runner's plain word that it sends a message takes the call
/// out: with no runner, or one that does not know the request, the notice stays.
fn calls_itself(session: &Session) -> bool {
    !asking::is_served(session.folder()) || session.ask("calls", json!({})).as_deref() != Ok(MESSAGES)
}

/// A question that waits for the person, as pulsar's own message names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    /// GitHub's id of the comment that asks.
    pub comment: String,
    pub url: String,
    pub title: String,
    /// The question called the owner itself, so no message says it again.
    pub called: bool,
}

/// The question on an issue that waits, from the agents' own comments alone.
pub fn waiting(comments: &[Comment], policy: &Policy) -> Option<Waiting> {
    let question = open_question(comments, policy)?;
    let asks = comments.iter().rev().find(|one| policy.is_record(one) && Question::of(one).as_ref() == Some(&question))?;
    let called = guard::writing::mention(asks.text().split(&blocks::write(blocks::ASK, &question)).next().unwrap_or("")).is_some();
    Some(Waiting { comment: asks.node_id.clone(), url: asks.html_url.clone(), title: question.title, called })
}

/// Ask on an issue, and leave the issue to the person. The same question again only moves the issue.
/// A question with a fault asks GitHub nothing: the policy comes after the check.
pub fn ask(gh: &Gh, session: &Session, policy: impl FnOnce() -> Result<Policy>, number: u64, draft: Draft) -> Result<()> {
    let mut question = draft.check()?;
    let not_asked = |fault: Fault| fault.after(format!("could not ask on #{number}"));
    let policy = policy().map_err(not_asked)?;
    let issue: Issue = gh.get(&format!("/issues/{number}")).map_err(not_asked)?;
    if !policy.trusts(issue.user.as_ref()) {
        return fail(format!("#{number} was opened by somebody who is not trusted: leave it to the human as it is"));
    }
    question.media = shown(&session.work(), number);
    if open_question(&comments_of(gh, number).map_err(not_asked)?, &policy).as_ref() != Some(&question) {
        post(gh, session, &policy, number, &question).map_err(not_asked)?;
    }
    left_to_the_person(gh, number)
}

/// Ask for one more review round on a task, in pulsar's own words. With too few rounds on GitHub it asks nothing, and
/// neither after an answer with no send-back since.
pub fn ask_for_a_round(gh: &Gh, session: &Session, policy: impl FnOnce() -> Result<Policy>, number: u64) -> Result<()> {
    let not_asked = |fault: Fault| fault.after(format!("could not ask on #{number}"));
    let policy = policy().map_err(not_asked)?;
    let written = match round::written(gh, &policy, number).map_err(not_asked)? {
        Ok(written) => written,
        Err(why) => return fail(format!("nothing was asked: {why}")),
    };
    let comments = comments_of(gh, number).map_err(not_asked)?;
    if written.is_answered(&policy, &comments) {
        let pull = written.pull;
        return fail(format!(
            "nothing was asked: the human answered this on #{number}, and #{pull} was not sent back since. Read the answer \
             with `pulsar issue {number}` and do what it says. For one more round, rework #{pull} now"
        ));
    }
    let asks = comments.iter().rev().find(|one| policy.is_record(one) && Question::of(one).is_some());
    let stands = match asks.filter(|_| open_question(&comments, &policy).is_some()) {
        Some(comment) => round::has_form(gh, &policy, number, comment).map_err(not_asked)?,
        None => false,
    };
    if !stands {
        post(gh, session, &policy, number, &written.question).map_err(not_asked)?;
    }
    left_to_the_person(gh, number)
}

fn post(gh: &Gh, session: &Session, policy: &Policy, number: u64, question: &Question) -> Result<()> {
    // The runner posts nothing here: only an issue gets a question, and a session may write there.
    let owner = calls_itself(session).then(|| policy.trust.owner().login.clone());
    let text = signed(session, &question.text(owner.as_deref()))?;
    gh.post(&format!("/issues/{number}/comments"), &json!({"body": text})).map(drop)
}

fn left_to_the_person(gh: &Gh, number: u64) -> Result<()> {
    to_human(gh, Path::new("."), number).map_err(|fault| {
        Fault::new(format!(
            "the question is on #{number}, but its state did not change: {}. Run the same command again",
            fault.first_line()
        ))
    })
}

/// Move an issue to the state for humans: azimuth's script, or the labels by hand.
fn to_human(gh: &Gh, checkout: &Path, number: u64) -> Result<()> {
    const STATE: &str = "ready-for-human";
    let script = ".skills/azimuth/tools/set_state.py";
    if checkout.join(script).is_file() {
        let said = end_of(command("python3", &[script, &number.to_string(), STATE], Some(checkout)), Some(base::programs::ASK));
        return if said.ok { Ok(()) } else { fail(last_line(if said.err.is_empty() { said.text() } else { said.err }.as_str())) };
    }
    let path = format!("/issues/{number}/labels");
    let now: Vec<Label> = gh.get(&path)?;
    let names: Vec<&str> = now.iter().map(|label| label.name.as_str()).collect();
    gh.put(&path, &json!({"labels": Labels::of(checkout)?.moved(&names, STATE)})).map(drop)
}

/// The id of what this session last showed with a task. The note then says that a question has it, so the runner keeps it as
/// long as the question can wait. The runner checks all of it again after the session.
fn shown(work: &Path, number: u64) -> Option<String> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\d{10,20}-([0-9a-f]{16})\.json$"));
    for file in files::with_ending(&work.join(SCRATCH).join("show"), "json").into_iter().rev() {
        let mut note = files::note(&file);
        let id = NAME.captures(&file.file_name()?.to_string_lossy()).map(|found| found[1].to_string());
        if let Some(id) = id.filter(|_| note.get("task").and_then(Value::as_u64) == Some(number)) {
            note.insert("asked".into(), true.into());
            return files::write_whole(&file, &Value::Object(note).to_string()).ok().map(|()| id);
        }
    }
    None
}

/// GitHub's id of the comment on a task that holds the supervisor's advice with this id. The runner notes the id before it
/// posts, so the first comment with it is the runner's own.
pub fn advice_comment(github: &impl Asks, number: u64, id: &str) -> Result<Option<u64>> {
    #[derive(Deserialize)]
    struct One {
        id: u64,
        body: Option<String>,
    }
    let all: Vec<One> = github.all(&format!("/issues/{number}/comments"))?;
    let holds = |one: &One| {
        let block = blocks::read::<serde_json::Value>(blocks::ADVICE, one.body.as_deref().unwrap_or(""));
        block.is_some_and(|block| block["id"] == id)
    };
    Ok(all.into_iter().find(holds).map(|one| one.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data;
    use crate::trust::sample;

    fn draft() -> Draft {
        let context = "The export must read a new file type. The parser that is here cannot do it, and three tries with it failed.\n\n\
                       A package does it in one call. It has the same licence as this project. Until you answer, the task waits.";
        let options = [("Yes", "The task goes on."), ("No", "I write a parser.")].map(|(text, effect)| (text.into(), vec![effect.into()]));
        Draft { title: "May I add a package?".into(), kind: Kind::YesNo, options: options.into(), best: Some(1), context: context.into() }
    }

    #[test]
    fn a_question_without_a_decision_is_refused() {
        assert!(draft().check().is_ok());
        let wrong: [fn(&mut Draft); 20] = [
            |draft| draft.title = "Add a package".into(),
            |draft| draft.title = "Does this look right?".into(),
            |draft| draft.title = "May I? Or not?".into(),
            |draft| draft.title = "May @bob add a package?".into(),
            |draft| draft.best = Some(0),
            |draft| draft.best = Some(3),
            |draft| draft.context = "Short.".into(),
            |draft| draft.context.insert_str(0, "- "),
            |draft| draft.options[0].1.clear(),
            |draft| draft.options[0].1.push("More.".into()),
            |draft| draft.kind = Kind::Text,
            |draft| {
                draft.kind = Kind::Choice;
                draft.options[1].0 = "yes".into();
            },
            |draft| draft.title = format!("{}?", "word ".repeat(21)),
            |draft| draft.title = "May I add\na package?".into(),
            |draft| {
                draft.kind = Kind::Choice;
                draft.options.truncate(1);
            },
            |draft| {
                draft.kind = Kind::Choice;
                draft.options.extend(["a", "b", "c"].map(|text| (text.into(), vec!["It goes on.".into()])));
            },
            // A yes-no question with a choice of its own too.
            |draft| draft.options.push(("Later".into(), vec!["It waits.".into()])),
            |draft| draft.context = "One two three four five six. ".repeat(21),
            |draft| draft.context = draft.context.replace("this project", "@alice"),
            |draft| draft.context = format!("{}.", "word ".repeat(45)),
        ];
        for (at, change) in wrong.iter().enumerate() {
            let mut other = draft();
            change(&mut other);
            assert!(other.check().is_err(), "change {at}");
        }
    }

    #[test]
    fn only_the_runners_word_takes_the_call_out_and_a_message_skips_a_question_that_called() {
        let folder = tempfile::tempdir().expect("a folder");
        assert!(calls_itself(&crate::session::sample(folder.path())), "with no runner the notice stays");

        let policy = sample();
        let question = draft().check().expect("a question");
        let of = |login: &str, id: u64, text: String| -> Comment {
            let user = json!({"login": login, "id": id, "type": "Bot"});
            data::read(json!({"node_id": "C_1", "user": user, "body": text}), "a test").expect("a comment")
        };
        let agent = |owner| waiting(&[of("pulsar-x[bot]", 7, question.text(owner))], &policy).expect("it waits");
        assert!(agent(Some("own")).called && !agent(None).called);
        assert_eq!(agent(None).title, "May I add a package?");
        assert_eq!(waiting(&[of("eve", 3, question.text(None))], &policy), None, "a stranger's words are no question");
    }

    #[test]
    fn a_question_is_open_until_a_person_answers() {
        let policy = sample();
        let question = draft().check().expect("a question");
        let comment = |login: &str, id: u64, kind: &str, text: &str| -> Comment {
            data::read(json!({"node_id": "C", "user": {"login": login, "id": id, "type": kind}, "body": text}), "a test")
                .expect("a comment")
        };
        let asked = |login: &str, id: u64, kind: &str| comment(login, id, kind, &question.text(Some("own")));
        let agent = || asked("pulsar-x[bot]", 7, "Bot");
        let open = |all: &[Comment]| open_question(all, &policy) == Some(question.clone());
        assert!(open(&[agent()]) && open(&[agent(), comment("eve", 3, "User", "Yes")]));
        assert!(open(&[agent(), comment("pulsar-x[bot]", 7, "Bot", "**a** · b\n\n- **Done:** x")]));
        assert!(!open(&[agent(), comment("own", 1, "User", "Yes")]) && !open(&[asked("eve", 3, "User")]));
    }
}
